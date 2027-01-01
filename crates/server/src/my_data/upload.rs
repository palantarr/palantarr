//! The archives being brought back: one a user, sent in parts (a proxy may
//! take no more at once) and kept until it's read. The file is named here,
//! by whose it is; nothing in the archive, or said of it, names one.

use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use palantarr_store::{
    Store,
    user_files::{Refused, digest_of},
};
use tokio::{
    fs,
    io::{AsyncSeekExt as _, AsyncWriteExt as _},
    sync::OwnedMutexGuard,
};

/// The largest archive: every file a user may keep, and their documents.
pub const SIZE_MAX: u64 = 6 << 30;
/// The most a part is.
pub const PART_MAX: usize = 1 << 20;
/// How long one that's not finished, or not read, is kept.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// The archives there are, and who is sending or bringing one back now: one
/// thing at a time each.
#[derive(Clone)]
pub struct Archives {
    turns: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Where they are for a server whose data is in memory: its own.
    apart: PathBuf,
}

impl Default for Archives {
    fn default() -> Self {
        static SERVERS: AtomicU64 = AtomicU64::new(0);
        let (process, n) = (std::process::id(), SERVERS.fetch_add(1, Ordering::Relaxed));
        let apart = std::env::temp_dir().join(format!("palantarr-my-data-{process}-{n}"));
        Archives { turns: Default::default(), apart }
    }
}

/// Why a part isn't taken.
#[derive(Debug)]
pub enum NotTaken {
    /// It doesn't go on from the `got` that are there.
    Elsewhere {
        got: u64,
    },
    TooLarge,
    Failed(io::Error),
}

/// Fails when the disk hasn't room for `bytes` more, and what's kept free.
pub fn room_for(store: &Store, bytes: u64) -> io::Result<()> {
    match store.disk_leaves(bytes) {
        true => Ok(()),
        false => Err(io::ErrorKind::StorageFull.into()),
    }
}

/// `e` to the user: a full disk as it is, anything else logged, and `said`.
pub fn disk_failed(e: &io::Error, said: &str) -> String {
    if e.kind() == io::ErrorKind::StorageFull {
        return Refused::DiskFull.to_string();
    }
    tracing::error!(error = %e, "my data: {said}");
    said.to_owned()
}

impl From<io::Error> for NotTaken {
    fn from(e: io::Error) -> Self {
        NotTaken::Failed(e)
    }
}

impl Archives {
    /// `user`'s turn: none, it's taken already.
    pub fn turn(&self, user: &str) -> Option<OwnedMutexGuard<()>> {
        let mut all = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, one| Arc::strong_count(one) > 1);
        all.entry(user.to_owned()).or_default().clone().try_lock_owned().ok()
    }

    /// The folder they're in: beside the data.
    fn folder(&self, store: &Store) -> PathBuf {
        let beside = store.path().and_then(|p| p.parent()).map(|dir| dir.join("my-data"));
        beside.unwrap_or_else(|| self.apart.clone())
    }

    /// `user`'s archive, there or not.
    pub fn path(&self, store: &Store, user: &str) -> PathBuf {
        self.folder(store).join(format!("{}.zip", digest_of(user.as_bytes())))
    }

    /// Where one made here for `user` goes, in place of any they sent: only
    /// in their turn.
    pub async fn made_for(&self, store: &Store, user: &str) -> io::Result<PathBuf> {
        self.ready(store).await?;
        Ok(self.path(store, user))
    }

    /// Where one of `user`'s is gathered to be copied to their storage `id`.
    pub async fn beside(&self, store: &Store, user: &str, id: &str) -> io::Result<PathBuf> {
        self.ready(store).await?;
        Ok(self.folder(store).join(format!("{}.copy.zip", digest_of(format!("{user}/{id}").as_bytes()))))
    }

    /// Makes the folder, without those nobody went on with.
    async fn ready(&self, store: &Store) -> io::Result<()> {
        fs::create_dir_all(self.folder(store)).await?;
        sweep(self.folder(store)).await;
        Ok(())
    }

    /// Adds `part` to `user`'s archive of `size` bytes at `at`; at the start,
    /// one there is begun again. How much is there now.
    pub async fn add(&self, store: &Store, user: &str, (at, size): (u64, u64), part: &[u8]) -> Result<u64, NotTaken> {
        let to = at.saturating_add(part.len() as u64);
        if size > SIZE_MAX || to > size {
            return Err(NotTaken::TooLarge);
        }
        if at == 0 {
            self.ready(store).await?;
        }
        room_for(store, size - at)?;
        let path = self.path(store, user);
        let mut file = match fs::OpenOptions::new().write(true).create(at == 0).truncate(at == 0).open(&path).await {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(NotTaken::Elsewhere { got: 0 }),
            opened => opened?,
        };
        let got = file.metadata().await?.len();
        if got != at {
            return Err(NotTaken::Elsewhere { got });
        }
        file.seek(io::SeekFrom::Start(at)).await?;
        file.write_all(part).await?;
        file.flush().await?;
        Ok(to)
    }

    /// Removes `user`'s archive.
    pub async fn remove(&self, store: &Store, user: &str) {
        removed(self.path(store, user)).await;
    }
}

async fn removed(path: PathBuf) {
    if let Err(e) = fs::remove_file(&path).await
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "my data: an archive brought back couldn't be removed");
    }
}

/// Removes those nobody went on with.
async fn sweep(folder: PathBuf) {
    let Ok(mut all) = fs::read_dir(&folder).await else { return };
    while let Ok(Some(one)) = all.next_entry().await {
        match one.metadata().await.and_then(|m| m.modified()) {
            // One written after now, by its clock, is new.
            Ok(at) if at.elapsed().is_ok_and(|age| age > KEPT) => removed(one.path()).await,
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "my data: how old an archive brought back is can't be read: it stays"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_archive_is_its_users_and_goes_on_only_from_where_it_is() {
        let (all, store) = (Archives::default(), Store::in_memory().await.unwrap());
        assert_eq!(all.add(&store, "ada", (0, 6), b"abc").await.unwrap(), 3);
        assert_eq!(all.add(&store, "bo/../ada", (0, 2), b"xy").await.unwrap(), 2);
        assert!(matches!(all.add(&store, "ada", (2, 6), b"d").await, Err(NotTaken::Elsewhere { got: 3 })));
        assert!(matches!(all.add(&store, "ada", (3, 6), b"defg").await, Err(NotTaken::TooLarge)));
        assert!(matches!(all.add(&store, "ada", (0, SIZE_MAX + 1), b"").await, Err(NotTaken::TooLarge)));
        assert_eq!(all.add(&store, "ada", (3, 6), b"def").await.unwrap(), 6);
        assert_eq!(fs::read(all.path(&store, "ada")).await.unwrap(), b"abcdef");
        assert_eq!(all.add(&store, "ada", (0, 1), b"z").await.unwrap(), 1, "begun again");
        for user in ["ada", "bo/../ada"] {
            all.remove(&store, user).await;
            assert!(!all.path(&store, user).exists());
        }
    }

    #[tokio::test]
    async fn one_thing_is_done_at_a_time_for_a_user() {
        let all = Archives::default();
        let ada = all.turn("ada").unwrap();
        assert!(all.turn("ada").is_none() && all.turn("bo").is_some());
        drop(ada);
        assert!(all.turn("ada").is_some());
    }
}
