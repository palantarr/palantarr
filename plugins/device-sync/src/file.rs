//! One file placed, replaced or taken away, a part at a time: each part is
//! recorded once it's done, so a call cut short anywhere is gone on with
//! by the next.
//!
//! A file in place is read whole, and found to be the one placed, before
//! it's replaced or taken away; the new one is written beside it, read
//! back, and only then renamed.

use std::{fs, io, time::Instant};

use palantarr_file_ops::{folder::Opened, look::Stamp};
use palantarr_sdk::{
    OfflineItem,
    runtime::{Host, HostError, PluginError},
};

use crate::{
    digest::{self, PART},
    folder::WriteAt,
    programs,
    record::{Held, Placed, Records, Step, Waits, Work},
};

/// Why a file goes no further now.
#[derive(Debug)]
pub enum Stop {
    /// This call's time is up: the next goes on.
    Time,
    /// It can't, or mustn't, for now: tried again by itself.
    Wait(String),
    /// Until the user retries it.
    Hold(String),
    /// What's in place isn't what was placed.
    Changed(Option<Stamp>),
    /// There's nothing to do, nor to wait for.
    Settled,
    /// The server or the plugin's storage: nothing else will do either.
    Failed(PluginError),
}

impl From<PluginError> for Stop {
    fn from(e: PluginError) -> Stop {
        Stop::Failed(e)
    }
}

/// A file as it's to be: which item's, and which bytes.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub item: OfflineItem,
    pub asset_id: String,
    /// Which bytes these are: another when they change.
    pub version: String,
    pub size: u64,
}

/// What files are worked on with.
pub struct Tools<'a> {
    pub host: &'a Host,
    /// Whom for.
    pub user: &'a str,
    pub records: &'a Records,
    pub until: Instant,
    pub write: WriteAt,
}

/// What the file in place is found to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    /// What was last placed there.
    Placed,
    /// The new one, renamed by a call that ended before it was recorded.
    New,
}

/// A file being worked on.
pub struct File<'a> {
    pub tools: &'a Tools<'a>,
    pub folder: &'a Opened,
    pub held: &'a mut Held,
}

impl File<'_> {
    /// Puts `wanted` in place, in place of what was last put there.
    pub async fn place(&mut self, wanted: &Wanted) -> Result<(), Stop> {
        self.held.record.waits = None;
        if self.held.record.work.as_ref().is_some_and(|w| w.version.as_ref() != Some(&wanted.version)) {
            self.drop_work();
        }
        let replaces = self.held.record.placed.is_some() && self.taken();
        let first = if replaces { Step::Comparing } else { Step::Fetching };
        loop {
            self.in_time()?;
            let fresh = || Work::new(Some(wanted.version.clone()), wanted.size, first);
            match self.held.record.work.get_or_insert_with(fresh).step {
                Step::Comparing => match self.compare()? {
                    None => {}
                    Some(Is::New) => return self.finished(wanted).await,
                    Some(Is::Placed) if self.work().fetched.is_none() => self.work().onto(Step::Fetching),
                    Some(Is::Placed) if self.staged_is_there() => self.work().onto(Step::Placing),
                    Some(Is::Placed) => return Err(self.again("what was fetched is gone: fetched again")),
                },
                Step::Fetching => self.fetch(wanted).await?,
                Step::Checking => self.check()?,
                Step::Placing => {
                    if self.put()? {
                        return self.finished(wanted).await;
                    }
                }
            }
            self.tools.records.write(self.held).await?;
        }
    }

    /// Takes away the file last put there.
    pub async fn remove(&mut self) -> Result<(), Stop> {
        self.held.record.waits = None;
        if self.held.record.work.as_ref().is_some_and(|w| w.version.is_some()) {
            self.drop_work();
        }
        let size = self.held.record.placed.as_ref().map_or(0, |p| p.size);
        if self.held.record.placed.is_some() {
            self.held.record.work.get_or_insert_with(|| Work::new(None, size, Step::Comparing));
            while self.compare()?.is_none() {
                self.in_time()?;
                self.tools.records.write(self.held).await?;
            }
            self.unchanged()?;
            self.folder.delete(&self.held.record.path).map_err(Stop::Hold)?;
        }
        Ok(self.tools.records.forget(self.held).await?)
    }

    /// Leaves off what's begun, and what it had written.
    pub fn drop_work(&mut self) {
        let staged = self.held.record.work.take().and_then(|w| w.staged);
        if let Some(path) = staged.and_then(|s| self.folder.at(&s).ok())
            && let Err(e) = fs::remove_file(&path)
            && e.kind() != io::ErrorKind::NotFound
        {
            palantarr_sdk::log::warn!(file = path.display(), error = e; "a part of a file not removed");
        }
    }

    fn work(&mut self) -> &mut Work {
        self.held.record.work.as_mut().expect("begun before any step of it")
    }

    fn in_time(&self) -> Result<(), Stop> {
        if Instant::now() < self.tools.until { Ok(()) } else { Err(Stop::Time) }
    }

    /// Leaves off what's begun, for the next call to begin again.
    fn again(&mut self, why: &str) -> Stop {
        self.drop_work();
        Stop::Wait(why.into())
    }

    /// Whether anything is where the file goes.
    fn taken(&self) -> bool {
        self.folder.at(&self.held.record.path).is_ok_and(|p| fs::symlink_metadata(p).is_ok())
    }

    fn staged_is_there(&self) -> bool {
        let staged = self.held.record.work.as_ref().and_then(|w| w.staged.as_deref());
        staged.and_then(|s| self.folder.at(s).ok()).is_some_and(|p| p.is_file())
    }

    /// Reads a part of the file in place; once it's all read, which it is,
    /// or [`Stop::Changed`].
    fn compare(&mut self) -> Result<Option<Is>, Stop> {
        let path = self.folder.at(&self.held.record.path).map_err(Stop::Wait)?;
        let now = match Stamp::at(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(self.again("it was taken out of the folder just now"));
            }
            now => now.map_err(|e| Stop::Wait(format!("the file there can't be read: {e}")))?,
        };
        let placed = self.held.record.placed.as_ref().map(|p| p.digest.clone());
        let work = self.work();
        if work.seen.as_ref().is_some_and(|seen| *seen != now) {
            // Written while it was being read: from the start.
            work.onto(Step::Comparing);
        }
        work.seen = Some(now.clone());
        let part =
            digest::part_at(&path, work.done).map_err(|e| Stop::Wait(format!("the file there can't be read: {e}")))?;
        if !part.is_empty() {
            work.read(&part);
            return Ok(None);
        }
        match Some(&work.digest) {
            is if is == work.fetched.as_ref() => Ok(Some(Is::New)),
            is if is == placed.as_ref() => Ok(Some(Is::Placed)),
            _ => Err(Stop::Changed(Some(now))),
        }
    }

    /// Whether the file in place is as it was when it was compared.
    fn unchanged(&mut self) -> Result<(), Stop> {
        let path = self.folder.at(&self.held.record.path).map_err(Stop::Wait)?;
        let now = Stamp::at(&path).ok();
        let work = self.work();
        if work.seen == now {
            return Ok(());
        }
        work.onto(Step::Comparing);
        Err(Stop::Wait("it was written to just now: compared again next time".into()))
    }

    /// Fetches the next part and writes it to the staged file.
    async fn fetch(&mut self, wanted: &Wanted) -> Result<(), Stop> {
        let staged = self.staged().await?;
        let path = self.folder.at(&staged).map_err(Stop::Wait)?;
        // Some of it gone, or never written: from the start.
        if fs::metadata(&path).map_or(0, |m| m.len()) < self.work().done {
            self.work().onto(Step::Fetching);
        }
        let (from, size) = (self.work().done, wanted.size);
        let Tools { host, user, .. } = self.tools;
        let part = host.kept_file(Some(user), &wanted.item, &wanted.asset_id, from, PART.min(size - from));
        let part = part.await.map_err(|e| match e {
            HostError::PermissionDenied { .. } => Stop::Failed(e.into()),
            e => Stop::Wait(format!("the kept file can't be read: {e}")),
        })?;
        if part.is_empty() && from < size {
            return Err(Stop::Wait("the kept file ends before its size".into()));
        }
        if from == 0 && programs::begins(&part) {
            self.drop_work();
            return Err(Stop::Hold("it's a program, whatever it's called: programs aren't placed".into()));
        }
        if let Err(e) = (self.tools.write)(&path, from, &part) {
            // What was written would keep the disk full.
            self.drop_work();
            let why = match e.kind() {
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                    format!("the disk is full: it needs {}", palantarr_sdk::byte_size(size))
                }
                _ => format!("it can't be written: {e}"),
            };
            return Err(Stop::Hold(why));
        }
        let work = self.work();
        work.read(&part);
        if work.done == size {
            work.fetched = Some(work.digest.clone());
            work.onto(Step::Checking);
        }
        Ok(())
    }

    /// The staged file's path in the folder, recorded before there's one.
    async fn staged(&mut self) -> Result<String, Stop> {
        if let Some(staged) = self.work().staged.clone() {
            return Ok(staged);
        }
        let path = self.held.record.path.clone();
        let place = self.folder.at(&path).map_err(Stop::Wait)?;
        // Named shortly: the file's own name may be as long as names go.
        let staged = palantarr_file_ops::staging_for(&place.with_file_name("title"))
            .map_err(|e| Stop::Hold(format!("it can't be written: {e}")))?;
        let name = staged.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let staged = path.rsplit_once('/').map_or_else(|| name.to_owned(), |(dir, _)| format!("{dir}/{name}"));
        self.work().staged = Some(staged.clone());
        self.tools.records.write(self.held).await?;
        Ok(staged)
    }

    /// Reads back a part of what was written; once it's all read, it's
    /// what was fetched, or it's fetched again.
    fn check(&mut self) -> Result<(), Stop> {
        let staged = self.work().staged.clone().unwrap_or_default();
        let read = self.folder.at(&staged).map(|p| digest::part_at(&p, self.work().done));
        let work = self.work();
        match read {
            Ok(Ok(part)) if !part.is_empty() => work.read(&part),
            Ok(Ok(_)) if work.fetched.as_ref() == Some(&work.digest) => work.onto(Step::Placing),
            _ => {
                return Err(self.again("what was written isn't what was fetched: fetched again"));
            }
        }
        Ok(())
    }

    /// Puts the staged file in place: false when it was done before, or
    /// not known to be, and the file in place is to be compared.
    fn put(&mut self) -> Result<bool, Stop> {
        let path = self.held.record.path.clone();
        let staged = self.work().staged.clone().unwrap_or_default();
        let replacing = self.held.record.placed.is_some();
        match (self.staged_is_there(), self.taken()) {
            (true, true) if !replacing => return Err(self.again(ANOTHER)),
            (true, true) => self.unchanged()?,
            (true, false) => {}
            // Renamed by a call that ended before it was recorded.
            (false, true) => {
                self.work().seen = None;
                self.work().onto(Step::Comparing);
                return Ok(false);
            }
            (false, false) => {
                return Err(self.again("what was fetched is gone: fetched again"));
            }
        }
        self.folder.put(&staged, &path, replacing).map_err(|e| Stop::Hold(format!("it can't be put in place: {e}")))?;
        Ok(true)
    }

    async fn finished(&mut self, wanted: &Wanted) -> Result<(), Stop> {
        let digest = self.work().fetched.clone().unwrap_or_default();
        self.drop_work();
        let record = &mut self.held.record;
        record.placed = Some(Placed { version: wanted.version.clone(), digest, size: wanted.size });
        (record.waits, record.changed) = (None, None);
        (record.asset_id, record.title) = (wanted.asset_id.clone(), wanted.item.title.clone());
        (record.plugin, record.item_id) = (wanted.item.plugin.clone(), wanted.item.item_id.clone());
        record.media_type = wanted.item.media_type.clone();
        Ok(self.tools.records.write(self.held).await?)
    }
}

impl Stop {
    /// What it leaves on the record: none when it's only out of time.
    pub fn waits(&self) -> Option<Waits> {
        match self {
            Stop::Time | Stop::Settled | Stop::Failed(_) => None,
            Stop::Wait(why) => Some(Waits { why: why.clone(), held: false }),
            Stop::Hold(why) => Some(Waits { why: why.clone(), held: true }),
            Stop::Changed(_) => Some(Waits { why: CHANGED.into(), held: false }),
        }
    }
}

pub const ANOTHER: &str = "another file is there already: it's left as it is";
pub const CHANGED: &str = "it was changed on this device since it was placed: it's left as it is";
