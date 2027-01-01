//! A copy of all that's a user's, made in storage of theirs: the archive
//! they'd download, put there as the files it's of, or whole. The file
//! that says what's in it goes last, so one cut short is never taken for a
//! copy; those that go do once the new one is there.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::body::Bytes;
use chrono::{DateTime, Utc};
use palantarr_api::own_storage::{CopyForm, CopyOptions, CopyStep, KeptCopy};
use palantarr_sdk::{
    FailureKind,
    disk::discard,
    sync::Locked as _,
    under_way::{CUT_OFF, to_its_end},
};
use palantarr_store::{Store, user_storage::UserStorage};
use tokio::{fs, io::AsyncWriteExt as _, sync::mpsc};

use super::{
    links::{Link, State, kept, text},
    names,
    remote::Remote,
};
use crate::{
    api::AppState,
    auth::User,
    body::CallFailed,
    my_data::{
        archive::{Archive, Entry},
        format::CONTENTS,
        parts::LeaveOut,
        send, take, upload,
    },
};

type Key = (String, String);

/// The copies being made now: one at a time to each storage.
#[derive(Clone, Default)]
pub struct Copies(Arc<Mutex<HashMap<Key, Now>>>);

#[derive(Default)]
struct Now {
    step: CopyStep,
    /// It was unlinked, or changed: it's to stop.
    stopped: bool,
}

/// A copy's turn, until it's dropped.
pub struct Making {
    copies: Copies,
    key: Key,
}

impl Copies {
    /// The turn of `owner`'s `id`: none, one is being made.
    pub fn begin(&self, owner: &str, id: &str) -> Option<Making> {
        let key = (owner.to_owned(), id.to_owned());
        let mut all = self.0.locked();
        if all.contains_key(&key) {
            return None;
        }
        let step = CopyStep { step: "Gathering your data".into(), ..Default::default() };
        all.insert(key.clone(), Now { step, stopped: false });
        Some(Making { copies: self.clone(), key })
    }

    pub fn now(&self, owner: &str, id: &str) -> Option<CopyStep> {
        self.0.locked().get(&(owner.to_owned(), id.to_owned())).map(|n| n.step.clone())
    }

    /// Has the one being made, if any, end where it is.
    pub fn stop(&self, owner: &str, id: &str) {
        if let Some(now) = self.0.locked().get_mut(&(owner.to_owned(), id.to_owned())) {
            now.stopped = true;
        }
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        self.copies.0.locked().remove(&self.key);
    }
}

/// Why no copy came of it.
pub enum NotCopied {
    /// It was unlinked or changed meanwhile: nothing to say.
    Stopped,
    Failed(CallFailed),
}

impl<E: Into<CallFailed>> From<E> for NotCopied {
    fn from(e: E) -> Self {
        NotCopied::Failed(e.into())
    }
}

impl Making {
    fn at(&self, step: impl Into<String>, done: u64, of: u64) -> Result<(), NotCopied> {
        let mut all = self.copies.0.locked();
        let Some(now) = all.get_mut(&self.key).filter(|n| !n.stopped) else { return Err(NotCopied::Stopped) };
        now.step = CopyStep { step: step.into(), done, of };
        Ok(())
    }
}

fn storage_failed(e: &palantarr_store::StoreError) -> CallFailed {
    tracing::error!(error = %e, "own storage: storage");
    "this server's storage failed: see its log".to_owned().into()
}

fn disk_failed(e: &std::io::Error) -> CallFailed {
    upload::disk_failed(e, "the copy couldn't be gathered on this server: see its log").into()
}

/// Makes a copy of `user`'s in `one`, unless the last there has everything,
/// and keeps how it went: `false`, it failed.
pub async fn copy(s: &AppState, user: &User, one: &UserStorage, making: Making) -> bool {
    let mut state: State = kept(&one.state);
    // Failed until it's made: one the server is stopped in the middle of
    // is said to have been, and is tried again.
    let mut cut_off = state.clone();
    cut_off.failing(CUT_OFF.into(), false, Utc::now());
    keep_state(s, one, &cut_off).await;
    let went = to_its_end(copied(s, user, one, &making, &mut state)).await;
    let went = went.unwrap_or_else(|why| Err(NotCopied::from(why)));
    let ok = match went {
        Ok(()) => {
            state.failed = None;
            true
        }
        Err(NotCopied::Stopped) => return true,
        Err(NotCopied::Failed(e)) => {
            tracing::warn!(user = %user.id, plugin = %one.plugin, error = %e, "own storage: no copy was made");
            state.failing(e.error, e.why.kind == FailureKind::Refused, Utc::now());
            false
        }
    };
    keep_state(s, one, &state).await;
    crate::telemetry::audit(&user.id, "my_data.copy", "storage", &one.id, if ok { "ok" } else { "failed" });
    ok
}

async fn keep_state(s: &AppState, one: &UserStorage, state: &State) {
    if let Err(e) = s.store.set_storage_state(&one.owner, &one.id, &text(state)).await {
        storage_failed(&e);
    }
}

async fn copied(
    s: &AppState,
    user: &User,
    one: &UserStorage,
    making: &Making,
    state: &mut State,
) -> Result<(), NotCopied> {
    let link = Link::open(s.sealer.as_ref(), one)?;
    // Read first: what changes while it's gathered is for the next.
    let mark = s.store.changed_mark(&user.id).await.map_err(|e| storage_failed(&e))?;
    let options = kept::<CopyOptions>(&one.options);
    let gathered = Gathered::of(s, user, &one.id, &LeaveOut::of(options.leave_out.clone())).await?;
    making.at("Signing in to your storage", 0, 0)?;
    let remote = Remote::open(s, &one.plugin, &link.to).await?;
    let to = To { remote: &remote, making, id: &one.id, options };
    let went = to.keep(&gathered, state).await;
    renew(s, one, &link, remote).await;
    went?;
    // What it's to hold may have changed since it was all there.
    making.at("Finishing", 0, 0)?;
    state.mark = mark;
    state.checked_at = Some(Utc::now());
    Ok(())
}

/// Closes `remote`, keeping what its storage renewed of `link`.
pub async fn renew(s: &AppState, one: &UserStorage, link: &Link, remote: Remote) {
    let changed = remote.close().await.changed;
    if let (Some(link), Some(sealer)) = (link.renewed(changed), &s.sealer) {
        let sealed = link.seal(sealer, &one.owner, &one.id);
        if let Err(e) = s.store.relink_storage(&one.owner, &one.id, &one.link, &sealed).await {
            storage_failed(&e);
        }
    }
}

/// The archive, on this server's disk until it's dropped.
struct Gathered {
    path: PathBuf,
    archive: Archive,
    entries: Vec<Entry>,
}

impl Drop for Gathered {
    fn drop(&mut self) {
        // Where a file that's open can't go, the next sweep takes it.
        discard(&self.path);
    }
}

impl Gathered {
    async fn of(s: &AppState, user: &User, id: &str, leave_out: &LeaveOut) -> Result<Gathered, CallFailed> {
        let taken = take::take(s, user, leave_out).await.map_err(|e| storage_failed(&e))?;
        let path = s.archives.beside(&s.store, &user.id, id).await.map_err(|e| disk_failed(&e))?;
        let (tx, rx) = mpsc::channel(4);
        tokio::spawn(send::send(s.clone(), user.clone(), taken, tx));
        if let Err(e) = written(&s.store, &path, rx).await {
            discard(&path);
            return Err(disk_failed(&e));
        }
        let archive = Archive::open(&path).await?;
        let entries = archive.entries().await?;
        Ok(Gathered { path, archive, entries })
    }

    /// What's in it, but for what says when it was made.
    fn fingerprint(&self, form: CopyForm) -> String {
        let told = self.entries.iter().filter(|e| e.name != CONTENTS);
        let all: Vec<String> = told.map(|e| format!("{:08x} {} {}\n", e.crc, e.size, e.name)).collect();
        palantarr_store::user_files::digest_of(format!("{form:?}\n{}", all.concat()).as_bytes())
    }
}

async fn written(store: &Store, path: &Path, mut rx: mpsc::Receiver<send::Piece>) -> std::io::Result<()> {
    let mut file = fs::File::create(path).await?;
    while let Some(piece) = rx.recv().await {
        let piece = piece?;
        upload::room_for(store, piece.len() as u64)?;
        file.write_all(&piece).await?;
    }
    file.flush().await
}

/// Where a copy goes.
struct To<'a> {
    remote: &'a Remote,
    making: &'a Making,
    id: &'a str,
    options: CopyOptions,
}

impl To<'_> {
    async fn keep(&self, all: &Gathered, state: &mut State) -> Result<(), NotCopied> {
        self.making.at("Looking at the copies there", 0, 0)?;
        let there = self.there().await?;
        let fingerprint = all.fingerprint(self.options.form);
        let last = there.whole.iter().find(|c| c.ours && Some(&c.name) == state.copy.as_ref());
        let mut whole = there.whole.clone();
        if last.is_none() || fingerprint != state.fingerprint {
            let name = names::name(later_than(there.last), self.id, self.options.form);
            let (files, bytes) = match self.options.form {
                CopyForm::Files => self.put_files(all, &name).await?,
                CopyForm::Zip => self.put_zip(all, &name).await?,
            };
            state.copied_at = Some(Utc::now());
            (state.copy, state.fingerprint) = (Some(name.clone()), fingerprint);
            (state.files, state.bytes) = (files, bytes);
            let made = names::read(&name).map(|(c, _)| KeptCopy { ours: true, ..c });
            whole.splice(0..0, made);
        }
        self.making.at("Removing copies past those you keep", 0, 0)?;
        for name in names::past(&whole, self.options.keep).iter().chain(&there.begun) {
            self.remote.remove(name).await?;
        }
        Ok(())
    }

    async fn there(&self) -> Result<names::There, CallFailed> {
        let files = self.remote.files(None, Some(2)).await?;
        Ok(names::there(files.iter().map(|f| f.path.as_str()), self.id))
    }

    /// The archive's files, in a folder: then whether they're all there,
    /// as a storage may keep two names as one, and only then the last.
    async fn put_files(&self, all: &Gathered, name: &str) -> Result<(u64, u64), NotCopied> {
        let of: u64 = all.entries.iter().map(|e| e.size).sum();
        let mut done = 0;
        let (last, files): (Vec<&Entry>, Vec<&Entry>) = all.entries.iter().partition(|e| e.name == CONTENTS);
        for e in &files {
            self.put(all, e, &format!("{name}/{}", e.name), (&mut done, of)).await?;
        }
        self.making.at("Checking that everything is there", done, of)?;
        let there = self.remote.files(Some(name), None).await?;
        let there: BTreeMap<&str, u64> = there.iter().map(|f| (f.path.as_str(), f.size)).collect();
        let missing = |e: &&&Entry| there.get(format!("{name}/{}", e.name).as_str()) != Some(&e.size);
        if let Some(e) = files.iter().find(missing) {
            return Err(format!(
                "your storage didn't keep {} as it was sent: a copy as one zip may do where separate files don't",
                e.name
            )
            .into());
        }
        for e in last {
            self.put(all, e, &format!("{name}/{}", e.name), (&mut done, of)).await?;
        }
        Ok((all.entries.len() as u64, of))
    }

    async fn put(&self, all: &Gathered, e: &Entry, path: &str, (done, of): (&mut u64, u64)) -> Result<(), NotCopied> {
        self.making.at(format!("Copying {}", e.name), *done, of)?;
        self.passed(path, e.size, all.archive.parts(&e.name, e.size), |sent| {
            self.making.at(format!("Copying {}", e.name), *done + sent, of)
        })
        .await?;
        *done += e.size;
        Ok(())
    }

    async fn put_zip(&self, all: &Gathered, name: &str) -> Result<(u64, u64), NotCopied> {
        let size = fs::metadata(&all.path).await.map_err(|e| disk_failed(&e))?.len();
        let parts = parts_of(all.path.clone());
        self.passed(name, size, parts, |sent| self.making.at("Copying your data", sent, size)).await?;
        let there = self.remote.files(None, Some(1)).await?;
        if !there.iter().any(|f| f.path == name && f.size == size) {
            // Never taken for a whole one.
            self.remote.remove(name).await?;
            return Err("your storage didn't keep the copy as it was sent".to_owned().into());
        }
        Ok((all.entries.len() as u64, size))
    }

    /// Puts `parts`, telling `at` how much has gone.
    async fn passed(
        &self,
        path: &str,
        size: u64,
        mut parts: mpsc::Receiver<Result<Vec<u8>, String>>,
        at: impl Fn(u64) -> Result<(), NotCopied>,
    ) -> Result<(), NotCopied> {
        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(1);
        let pass = async {
            let mut sent = 0;
            while let Some(part) = parts.recv().await {
                let part = part?;
                sent += part.len() as u64;
                at(sent)?;
                if tx.send(Ok(part.into())).await.is_err() {
                    break;
                }
            }
            drop(tx);
            Ok::<(), NotCopied>(())
        };
        // What stops it here ends the call with it: a file cut short.
        let put = async { self.remote.put(path, size, rx).await.map_err(NotCopied::from) };
        tokio::try_join!(pass, put).map(drop)
    }
}

/// Now, or just after `last`: two copies are never of one name.
fn later_than(last: Option<DateTime<Utc>>) -> DateTime<Utc> {
    let now = Utc::now();
    last.filter(|last| last.timestamp() >= now.timestamp()).map_or(now, |last| last + chrono::TimeDelta::seconds(1))
}

fn parts_of(path: PathBuf) -> mpsc::Receiver<Result<Vec<u8>, String>> {
    let (tx, rx) = mpsc::channel(2);
    tokio::task::spawn_blocking(move || {
        use std::io::Read as _;
        let read = || -> std::io::Result<()> {
            let mut file = std::fs::File::open(path)?;
            loop {
                let mut part = Vec::with_capacity(1 << 20);
                (&mut file).take(1 << 20).read_to_end(&mut part)?;
                if part.is_empty() || tx.blocking_send(Ok(part)).is_err() {
                    return Ok(());
                }
            }
        };
        if let Err(e) = read() {
            let _ = tx.blocking_send(Err(e.to_string()));
        }
    });
    rx
}
