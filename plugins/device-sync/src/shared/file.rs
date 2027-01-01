//! One shared file brought in step: sent, placed, kept twice or taken away.
//! Each act leaves both sides whole wherever it's cut short, and what's
//! written over or taken away is in the recycle folder first.

use std::{fs, path::Path, time::Instant};

use palantarr_file_ops::{
    folder::{Opened, RECYCLED},
    look::{self, Stamp},
    steps::{Step, Why},
};
use palantarr_sdk::{
    CONFLICT_INFIX, StoredDoc, UserFile, UserFileRefused,
    disk::discard,
    runtime::{Expect, PluginError, PluginStore},
};

use super::entry::{Entry, FILES, Offer, Seen, Stored, Waiting};
use crate::{
    config::Shared,
    digest::{PART, part_at},
    folder::WriteAt,
    programs,
};

/// What a file being fetched is called in the recycle folder, before its
/// digest.
pub const STAGED: &str = "staged-";
const PROGRAM: &str = "it's a program: programs aren't copied between devices";
const JUST_NOW: &str = "a program wrote to it just now: looked at again shortly";

/// Why a file goes no further now.
#[derive(Debug)]
pub enum Halt {
    /// Looked at again soon, by itself.
    Soon(String),
    Wait(Waiting),
    /// The server or the plugin's storage: nothing else will do either.
    Failed(PluginError),
}

impl<E: Into<PluginError>> From<E> for Halt {
    fn from(e: E) -> Halt {
        Halt::Failed(e.into())
    }
}

fn wait(why: impl Into<String>) -> Halt {
    Halt::Wait(Waiting::only(why))
}

/// What a folder's files are worked on with.
pub struct Tools<'a> {
    pub store: &'a PluginStore,
    pub shared: &'a Shared,
    pub folder: &'a Opened,
    /// This device's id.
    pub device: &'a str,
    pub until: Instant,
    pub write: WriteAt,
}

impl Tools<'_> {
    /// Does `step` for the file `seen` is of, `disk` there now: what's
    /// agreed is changed only once it's done.
    pub async fn act(
        &self,
        step: &Step,
        seen: &mut Seen,
        disk: Option<&UserFile>,
        stored: &Stored,
    ) -> Result<(), Halt> {
        let path = seen.path.clone();
        let here = disk.map(|d| d.sha256.clone());
        match step {
            Step::Agree => seen.agreed = here,
            Step::Store { .. } => {
                let Some(file) = disk else { return Ok(()) };
                self.store_file(&path, file, stored).await?;
                seen.agreed = here;
            }
            Step::Place { over: Some(mine) } if stored.has_copy(mine) => return Err(both(disk, stored)),
            Step::Place { over } => {
                let Some(file) = stored.file() else { return Ok(()) };
                self.place(&path, file, over.as_deref()).await?;
                (seen.agreed, seen.look) = (Some(file.sha256.clone()), self.placed(&path, file));
            }
            Step::KeepBoth => {
                let Some(file) = disk else { return Ok(()) };
                if !stored.has_copy(&file.sha256) {
                    self.keep_copy(&path, file, stored).await?;
                }
                // Stored now, though not as the one every device has.
                seen.agreed = here;
                return Err(both(disk, stored));
            }
            Step::Ask(Why::GoneThere) if here.is_some() && stored.deleted() == here.as_deref() => {
                self.recycle(&path, here.as_deref().unwrap_or_default())?;
                (seen.agreed, seen.look) = (None, None);
            }
            Step::Ask(why) => return Err(Halt::Wait(asked(why, disk, stored))),
            // Two of a file, neither this disk's: the user may still choose.
            Step::Nothing if !stored.copies.is_empty() => return Err(both(disk, stored)),
            Step::Nothing => {}
            // Only what the user chose.
            Step::RemoveHere { .. } | Step::RemoveStored { .. } => {}
        }
        Ok(())
    }

    /// Stores the disk's `file`, and says it's the one every device has.
    pub async fn store_file(&self, path: &str, file: &UserFile, stored: &Stored) -> Result<(), Halt> {
        self.send(path, file).await?;
        let entry = Entry::new(&self.shared.name, path, Some(file.clone()));
        self.put(&entry.key(), &entry, stored.expect()).await
    }

    /// Stores the disk's `file` as a copy beside the one every device has.
    async fn keep_copy(&self, path: &str, file: &UserFile, stored: &Stored) -> Result<(), Halt> {
        self.send(path, file).await?;
        let entry = Entry::new(&self.shared.name, path, Some(file.clone()));
        let key = format!("{}{CONFLICT_INFIX}{}", entry.key(), self.device);
        let expect = stored.copies.iter().find(|c| c.key == key).map_or(Expect::Absent, |c| Expect::Version(c.version));
        self.put(&key, &entry, expect).await
    }

    /// Writes a document over what was read of it.
    pub async fn put(&self, key: &str, entry: &Entry, expect: Expect) -> Result<(), Halt> {
        match self.store.put(FILES, key, entry, expect).await? {
            Ok(_) => Ok(()),
            Err(_) => Err(Halt::Soon("it changed elsewhere just now: looked at again shortly".into())),
        }
    }

    /// Takes away the copy `doc`, unless it changed since it was read.
    pub async fn drop_copy(&self, doc: &StoredDoc<Entry>) -> Result<(), Halt> {
        // Changed: it's another copy now, looked at next time.
        let _ = self.store.delete(FILES, &doc.key, Expect::Version(doc.version)).await?;
        Ok(())
    }

    /// Takes away the copies that say nothing more than the main one; the
    /// file itself is looked at next time.
    pub async fn drop_twins(&self, stored: &Stored) -> Result<(), Halt> {
        for doc in stored.twins() {
            self.drop_copy(doc).await?;
        }
        Err(Halt::Soon("a copy of it was the same: looked at again shortly".into()))
    }

    /// Sends the bytes of the disk's `file`, from wherever they got to.
    async fn send(&self, path: &str, file: &UserFile) -> Result<(), Halt> {
        if programs::named(path) {
            return Err(wait(PROGRAM));
        }
        let from = self.folder.at(path).map_err(wait)?;
        let mut state = self.store.file_state(file).await?;
        while !state.held {
            let part = part_at(&from, state.got).map_err(|e| Halt::Soon(format!("it can't be read: {e}")))?;
            if state.got == 0 && programs::begins(&part) {
                return Err(wait(PROGRAM));
            }
            let before = state.got;
            state = match self.store.put_file_part(file, before, &part).await? {
                Ok(state) => state,
                Err(UserFileRefused::Differs) => return Err(Halt::Soon(JUST_NOW.into())),
                Err(refused) => return Err(wait(refused.to_string())),
            };
            if !state.held && state.got <= before {
                return Err(Halt::Soon(JUST_NOW.into()));
            }
        }
        Ok(())
    }

    /// Puts the stored `file` at `path`, in place of the bytes `over`: if
    /// anything else is there by then, it stays.
    pub async fn place(&self, path: &str, file: &UserFile, over: Option<&str>) -> Result<(), Halt> {
        if programs::named(path) {
            return Err(wait(PROGRAM));
        }
        let to = self.folder.at(path).map_err(wait)?;
        if over.is_none() && fs::symlink_metadata(&to).is_ok() {
            return Err(wait("something else is in its place on this device"));
        }
        let staged = self.fetched(file).await?;
        let recycled = over.map(|over| self.recycle(path, over)).transpose()?;
        self.folder.put(&staged, path, false).map_err(|e| {
            // The old one goes back where it was, unless another's there.
            if let Some(old) = &recycled {
                let _ = palantarr_file_ops::atomic_move(old, &to);
            }
            Halt::Soon(format!("it can't be put in place: {e}"))
        })
    }

    /// What's known of `file`, just put at `path`.
    pub fn placed(&self, path: &str, file: &UserFile) -> Option<look::Look> {
        let stamp = Stamp::at(&self.folder.at(path).ok()?).ok()?;
        (stamp.size() == file.size).then(|| look::Look::placed(stamp, &file.sha256))
    }

    /// Moves the disk's file, of the bytes `was`, to the recycle folder.
    pub fn recycle(&self, path: &str, was: &str) -> Result<std::path::PathBuf, Halt> {
        let is_it = |p: &Path| match look::read(p) {
            Ok(now) if now.sha256 == was => Ok(()),
            Ok(_) => Err(JUST_NOW.to_owned()),
            Err(e) => Err(format!("it can't be read: {e}")),
        };
        self.folder.recycle(path, is_it).map_err(Halt::Soon)
    }

    /// Keeps the stored `file` of `path` in the recycle folder, for the user
    /// chose another.
    pub async fn aside(&self, path: &str, file: &UserFile) -> Result<(), Halt> {
        let to = format!("{RECYCLED}/{}/{path}", &file.sha256[..8]);
        if self.folder.at(&to).is_ok_and(|p| look::read(&p).is_ok_and(|there| there == *file)) {
            return Ok(());
        }
        let staged = self.fetched(file).await?;
        self.folder.put(&staged, &to, false).map_err(|e| wait(format!("it can't be kept in {RECYCLED}: {e}")))
    }

    /// Fetches `file` into the recycle folder, whole and read back; where.
    async fn fetched(&self, file: &UserFile) -> Result<String, Halt> {
        let staged = format!("{RECYCLED}/{STAGED}{}", file.sha256);
        let to = self.folder.at(&staged).map_err(wait)?;
        let written = |r: std::io::Result<()>| {
            r.map_err(|e| {
                // What was written would keep the disk full.
                discard(&to);
                wait(format!("it can't be written on this device: {e}"))
            })
        };
        written(to.parent().map_or(Ok(()), fs::create_dir_all))?;
        written((self.write)(&to, 0, &[]))?;
        let mut got = 0;
        while got < file.size {
            let part = self.store.file_part(&file.sha256, got, PART.min(file.size - got)).await?;
            let part = part.filter(|p| !p.is_empty());
            let part = part.ok_or_else(|| wait("its bytes haven't reached this device yet"))?;
            if got == 0 && programs::begins(&part) {
                return Err(wait(PROGRAM));
            }
            written((self.write)(&to, got, &part))?;
            got += part.len() as u64;
        }
        if look::read(&to).is_ok_and(|is| is == *file) {
            return Ok(staged);
        }
        discard(&to);
        Err(Halt::Soon("what was written isn't what was stored: fetched again".into()))
    }
}

/// It changed on two devices: this disk's stays until the user chooses.
fn both(disk: Option<&UserFile>, stored: &Stored) -> Halt {
    let mut offers = vec![];
    let mine = disk.map(|d| d.sha256.as_str());
    if let Some(d) = disk {
        offers.push(offer("this", "This device's", d, None));
    }
    let main = stored.main.iter().map(|m| (m, "stored"));
    for (doc, keep) in main.chain(stored.copies.iter().map(|c| (c, ""))) {
        let Some(file) = &doc.value.file else { continue };
        if Some(file.sha256.as_str()) != mine && !offers.iter().any(|o: &Offer| o.keep == file.sha256) {
            let keep = if keep.is_empty() { &file.sha256 } else { keep };
            offers.push(offer(keep, "Another device's", file, Some(doc)));
        }
    }
    Halt::Wait(Waiting {
        why: "it changed on two devices: both are kept, and this device's is in place".into(),
        offers,
    })
}

fn offer(keep: &str, said: &str, file: &UserFile, doc: Option<&StoredDoc<Entry>>) -> Offer {
    let stored_at = doc.map(|d| d.updated_at.to_rfc3339());
    Offer { keep: keep.into(), said: said.into(), size: Some(file.size), stored_at }
}

fn asked(why: &Why, disk: Option<&UserFile>, stored: &Stored) -> Waiting {
    let bare = |keep: &str, said: &str| Offer { keep: keep.into(), said: said.into(), ..Offer::default() };
    let (why, offers) = match why {
        Why::GoneHere => (
            "it's gone from this device: it's still on the others".into(),
            vec![bare("stored", "Put it back"), bare("this", "Delete everywhere")],
        ),
        Why::GoneThere => (
            match stored.deleted() {
                Some(_) => "another version of it was deleted everywhere: this device's is left".into(),
                None => "it's no longer stored: this device's is left".into(),
            },
            vec![bare("this", "Keep it"), bare("stored", "Delete it here")],
        ),
        Why::SameButForCase(other) => {
            (format!("{other} is there, and some disks can't tell the two apart: both are kept"), vec![])
        }
        Why::BadName => ("its name isn't one this device can hold: it's kept, and not placed here".into(), vec![]),
    };
    debug_assert!(disk.is_none() || !offers.is_empty(), "a file there can be kept");
    Waiting { why, offers }
}
