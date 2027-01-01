//! Folders of the user's own files, the same on each of their devices: what
//! a program changes on one is on the others.
//!
//! What to do is decided by [`steps`](crate::steps), from the digests of
//! what's on this disk ([`look`]), what was last agreed here and what's
//! stored ([`entry`]). The device's server carries what's stored to the one
//! it follows, and back. Nothing is ever deleted for being missing: neither
//! a file nor its document.

pub mod entry;
pub mod file;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::{Duration, Instant},
};

use entry::{Entry, Offer, Seen, Stored, Waiting};
use file::{Halt, STAGED, Tools};
use palantarr_file_ops::{
    folder::{Opened, RECYCLED, is_ours},
    listed_under,
    look::{self, Found, Stamp},
    steps::{Folder, Sides, Step},
};
use palantarr_sdk::{
    UserFile,
    runtime::{Host, PluginError, PluginStore},
};

use crate::{
    config::{Shared, Target},
    folder::{MARKER, WriteAt, answers},
    record::{Held, Records},
};

/// How long, in seconds, a file must have been still before it's read.
pub const SETTLE: u64 = 5;
/// The folders below a shared one that are looked in, and the files taken.
const DEPTH: usize = 16;
const FILES_MAX: usize = 5000;
/// Stands for a file that's there and can't be told yet.
const UNTOLD: &str = "?";

/// Files shared, being brought in step.
pub struct Sharing<'a> {
    pub host: &'a Host,
    pub user: &'a str,
    pub device: &'a str,
    pub until: Instant,
    pub write: WriteAt,
    /// [`SETTLE`], but for tests.
    pub settle: u64,
}

/// How a pass over the shared folders went.
#[derive(Debug, Default)]
pub struct Went {
    /// Why a folder wasn't looked at, by its name.
    pub refused: BTreeMap<String, String>,
    pub more: bool,
}

/// One folder, opened, and what's known of its files.
struct Known {
    opened: Opened,
    seen: BTreeMap<String, Held<Seen>>,
    stored: BTreeMap<String, Stored>,
}

impl Sharing<'_> {
    /// Brings each of `shared` in step, once more after a while for what was
    /// only just written, if there's time. Those overlapping one of `titles`'
    /// folders, or each other, aren't.
    pub async fn run(&self, shared: &[Shared], titles: &[Target]) -> Result<Went, PluginError> {
        let went = self.once(shared, titles).await?;
        let again = Duration::from_secs(self.settle);
        if !went.more || Instant::now() + again >= self.until {
            return Ok(went);
        }
        palantarr_sdk::runtime::sleep(again).await;
        self.once(shared, titles).await
    }

    async fn once(&self, shared: &[Shared], titles: &[Target]) -> Result<Went, PluginError> {
        let (records, store) = (Records::new(self.host.clone()), self.host.store_of(self.user));
        let mut stored = entry::stored(&store).await?;
        let mut seen: BTreeMap<(String, String), Vec<Held<Seen>>> = BTreeMap::new();
        for held in records.all::<Seen>().await? {
            seen.entry((held.record.folder.clone(), held.record.name.clone())).or_default().push(held);
        }
        let mut went = Went::default();
        for one in shared {
            let seen = seen.remove(&(one.folder.clone(), one.name.clone())).unwrap_or_default();
            let opened = match overlap(one, shared, titles) {
                Some(why) => Err(why),
                None => self.opened(one, &seen).await,
            };
            let opened = match opened {
                Ok(opened) => opened,
                Err(why) => {
                    palantarr_sdk::log::warn!(folder = one.folder, why = why; "a shared folder isn't in step");
                    went.refused.insert(one.name.clone(), why);
                    continue;
                }
            };
            let theirs = stored.extract_if(.., |(name, _), _| *name == one.name).map(|((_, path), s)| (path, s));
            let known = Known {
                opened,
                stored: theirs.collect(),
                seen: seen.into_iter().map(|h| (h.record.path.clone(), h)).collect(),
            };
            match self.folder(one, known, &records, &store).await? {
                Ok(more) => went.more |= more,
                Err(why) => {
                    went.refused.insert(one.name.clone(), why);
                }
            }
        }
        Ok(went)
    }

    /// Opens the folder of `one`, unless it was in step here and says it
    /// isn't: a disk that isn't mounted looks like an empty folder.
    async fn opened(&self, one: &Shared, seen: &[Held<Seen>]) -> Result<Opened, String> {
        answers(&one.folder).await?;
        if seen.iter().any(|h| h.record.agreed.is_some()) && !Opened::is_claimed(&one.folder, MARKER) {
            return Err(
                "its files were in this folder, and it's empty now, or another: nothing is taken for deleted. \
                 Bring the folder back, or start it again to have every file copied here"
                    .into(),
            );
        }
        Opened::claim(&one.folder, MARKER, self.device)
    }

    /// Brings one folder in step: whether there's more to do, or why it
    /// can't be.
    async fn folder(
        &self,
        one: &Shared,
        known: Known,
        records: &Records,
        store: &PluginStore,
    ) -> Result<Result<bool, String>, PluginError> {
        let Known { opened, mut seen, mut stored } = known;
        swept(&opened);
        let disk = match self.looked(&opened, &mut seen, &stored) {
            Ok(disk) => disk,
            Err(why) => return Ok(Err(why)),
        };
        let folder = Folder { files: sides(&disk, &seen, &stored) };
        let tools = self.tools(one, &opened, store);
        let mut more = false;
        for (path, step) in folder.steps() {
            let mut held = seen.remove(path).unwrap_or_else(|| Held::new(one.unseen(path)));
            let (was, stored) = (held.record.clone(), stored.remove(path).unwrap_or_default());
            let found = &disk[path].0;
            held.record.look.clone_from(&disk[path].1);
            let done = match found {
                _ if Instant::now() >= self.until => {
                    more = true;
                    Ok(())
                }
                Found::Moving => Err(Halt::Soon(look::WRITING.into())),
                _ if stored.has_twin() => tools.drop_twins(&stored).await,
                Found::Not(why) => Err(Halt::Wait(Waiting::only(why.clone()))),
                Found::Gone => tools.act(&step, &mut held.record, None, &stored).await,
                Found::Is(file) => tools.act(&step, &mut held.record, Some(file), &stored).await,
            };
            held.record.waits = match done {
                Ok(()) => None,
                Err(Halt::Wait(waits)) => Some(waits),
                Err(Halt::Soon(why)) => {
                    more = true;
                    Some(Waiting::only(why))
                }
                Err(Halt::Failed(e)) => return Err(e),
            };
            let nothing = held.record.agreed.is_none() && *found == Found::Gone && held.record.waits.is_none();
            if nothing && step != (Step::Place { over: None }) {
                records.forget(&held).await?;
            } else if held.record != was {
                records.write(&mut held).await?;
            }
        }
        Ok(Ok(more))
    }

    /// Looks at each file there is, on the disk, stored, or known.
    fn looked(
        &self,
        opened: &Opened,
        seen: &mut BTreeMap<String, Held<Seen>>,
        stored: &BTreeMap<String, Stored>,
    ) -> Result<BTreeMap<String, (Found, Option<look::Look>)>, String> {
        let there = Listed::of(opened)?;
        let mut disk = BTreeMap::new();
        for path in there.names.iter().chain(stored.keys()).chain(seen.keys()) {
            if !disk.contains_key(path) {
                let mut look = seen.get(path).and_then(|h| h.record.look.clone());
                let found = there.look(opened, path, &mut look, self.settle);
                disk.insert(path.clone(), (found, look));
            }
        }
        Ok(disk)
    }

    fn tools<'t>(&'t self, shared: &'t Shared, folder: &'t Opened, store: &'t PluginStore) -> Tools<'t> {
        Tools { store, shared, folder, device: self.device, until: self.until, write: self.write }
    }

    /// Does as the user chose for `path` of `one`: keeps `keep`, as offered
    /// ([`Offer::keep`]). What isn't kept is in this device's recycle folder
    /// before it's written over.
    pub async fn choose(&self, one: &Shared, path: &str, keep: &str) -> Result<(), PluginError> {
        let refused = |why: String| PluginError::BadRequest(why);
        let (records, store) = (Records::new(self.host.clone()), self.host.store_of(self.user));
        let all: Vec<Held<Seen>> = records.all().await?;
        let of = |h: &Held<Seen>| h.record.folder == one.folder && h.record.name == one.name;
        let known: Vec<Held<Seen>> = all.into_iter().filter(of).collect();
        let opened = self.opened(one, &known).await.map_err(refused)?;
        let mut held = known.into_iter().find(|h| h.record.path == path).ok_or_else(|| refused(NO_CHOICE.into()))?;
        if !held.record.waits.iter().flat_map(|w| &w.offers).any(|o: &Offer| o.keep == keep) {
            return Err(refused(NO_CHOICE.into()));
        }
        let at = (one.name.clone(), path.to_owned());
        let stored = entry::stored(&store).await?.remove(&at).unwrap_or_default();
        let there = Listed::of(&opened).map_err(refused)?;
        let disk = match there.look(&opened, path, &mut held.record.look, 0) {
            Found::Gone => None,
            Found::Is(file) => Some(file),
            Found::Moving => return Err(refused(look::WRITING.into())),
            Found::Not(why) => return Err(refused(why)),
        };
        let tools = self.tools(one, &opened, &store);
        let done = kept(&tools, &mut held.record, keep, disk.as_ref(), &stored).await;
        match done {
            Ok(()) => {
                held.record.waits = None;
                records.write(&mut held).await
            }
            Err(Halt::Soon(why) | Halt::Wait(Waiting { why, .. })) => Err(refused(why)),
            Err(Halt::Failed(e)) => Err(e),
        }
    }

    /// Begins the folder of `one` again, as if it had never been in step
    /// here: what's stored is copied into it, and nothing in it replaced.
    pub async fn restart(&self, one: &Shared) -> Result<(), PluginError> {
        let records = Records::new(self.host.clone());
        for held in records.all::<Seen>().await? {
            if held.record.folder == one.folder && held.record.name == one.name {
                records.forget(&held).await?;
            }
        }
        Ok(())
    }
}

const NO_CHOICE: &str = "there's nothing to choose for this file any more: sync, and look again";

/// Makes `keep` the one every device has, and this disk's. Each other
/// version is put aside before the last of it goes.
async fn kept(
    tools: &Tools<'_>,
    seen: &mut Seen,
    keep: &str,
    disk: Option<&UserFile>,
    stored: &Stored,
) -> Result<(), Halt> {
    let copy = stored.copies.iter().find_map(|c| c.value.file.as_ref().filter(|f| f.sha256 == keep));
    let chosen = match keep {
        "this" => disk,
        "stored" => stored.file(),
        _ => copy,
    };
    if chosen.is_none() && !matches!(keep, "this" | "stored") {
        return Err(Halt::Soon(NO_CHOICE.into()));
    }
    let others = stored.file().into_iter().chain(stored.copies.iter().filter_map(|c| c.value.file.as_ref()));
    for file in others.filter(|f| Some(*f) != chosen && Some(*f) != disk) {
        tools.aside(&seen.path, file).await?;
    }
    match (keep, chosen) {
        ("this", Some(file)) => {
            if stored.file() != Some(file) {
                tools.store_file(&seen.path, file, stored).await?;
            }
            seen.agreed = Some(file.sha256.clone());
        }
        // Gone from here: deleted everywhere.
        ("this", None) => {
            let deleted = stored.digest();
            let entry = Entry { deleted, ..Entry::new(&tools.shared.name, &seen.path, None) };
            tools.put(&entry.key(), &entry, stored.expect()).await?;
            seen.agreed = None;
        }
        // Gone from where it's stored: from here too.
        ("stored", None) => {
            if let Some(file) = disk {
                tools.recycle(&seen.path, &file.sha256)?;
            }
            (seen.agreed, seen.look) = (None, None);
        }
        (_, Some(file)) => {
            if stored.file() != Some(file) {
                let entry = Entry::new(&tools.shared.name, &seen.path, Some(file.clone()));
                tools.put(&entry.key(), &entry, stored.expect()).await?;
            }
            // Before the copies go: this disk's may be one of them.
            if disk != Some(file) {
                tools.place(&seen.path, file, disk.map(|d| d.sha256.as_str())).await?;
                seen.look = tools.placed(&seen.path, file);
            }
            seen.agreed = Some(file.sha256.clone());
        }
        (_, None) => {}
    }
    for doc in &stored.copies {
        tools.drop_copy(doc).await?;
    }
    Ok(())
}

/// How many files in the folder of `one` aren't stored as they are on the
/// disk now, by what's `seen` of them: changed or new since they were last
/// looked at, or still being written. Only looked for, nothing read. One
/// that waits for another reason isn't counted: its reason says it.
pub fn unsent(one: &Shared, seen: &[&Seen]) -> usize {
    let opened = Opened::unclaimed(&one.folder);
    let known: BTreeMap<&str, &Seen> = seen.iter().map(|s| (s.path.as_str(), *s)).collect();
    let to_send = |path: &&String| {
        let Some(seen) = known.get(path.as_str()) else { return true };
        let stamp = opened.at(path).ok().and_then(|p| Stamp::at(&p).ok());
        let digest = stamp.and_then(|stamp| seen.look.as_ref()?.known(&stamp));
        match &seen.waits {
            Some(waits) if waits.why == look::WRITING => true,
            Some(waits) => !waits.offers.is_empty() && digest.is_none(),
            None => digest.is_none() || digest != seen.agreed.as_deref(),
        }
    };
    Listed::of(&opened).map_or(0, |there| there.names.iter().filter(to_send).count())
}

/// Each file as the decision table reads it.
fn sides(
    disk: &BTreeMap<String, (Found, Option<look::Look>)>,
    seen: &BTreeMap<String, Held<Seen>>,
    stored: &BTreeMap<String, Stored>,
) -> BTreeMap<String, Sides> {
    let of = |(path, (found, _)): (&String, &(Found, Option<look::Look>))| {
        let disk = match found {
            Found::Gone => None,
            Found::Is(file) => Some(file.sha256.clone()),
            Found::Moving | Found::Not(_) => Some(UNTOLD.to_owned()),
        };
        let agreed = seen.get(path).and_then(|h| h.record.agreed.clone());
        (path.clone(), Sides { disk, agreed, stored: stored.get(path).and_then(Stored::digest) })
    };
    disk.iter().map(of).collect()
}

/// The files in a folder.
struct Listed {
    /// Their paths, `/` between their parts, but those this keeps for
    /// itself. A link is passed over.
    names: BTreeSet<String>,
    /// The same, as a disk that ignores case has them.
    folded: BTreeSet<String>,
}

impl Listed {
    fn of(opened: &Opened) -> Result<Listed, String> {
        let all = listed_under(opened.root(), DEPTH);
        if let Some((_, e)) = all.unreadable.iter().find(|(dir, _)| dir == opened.root()) {
            return Err(format!("it can't be read: {e}"));
        }
        let named = |file: &std::path::PathBuf| {
            let parts: Option<Vec<&str>> =
                file.strip_prefix(opened.root()).ok()?.components().map(|c| c.as_os_str().to_str()).collect();
            Some(parts?.join("/"))
        };
        let names: BTreeSet<String> = all.files.iter().filter_map(named).filter(|p| !is_ours(p)).collect();
        if names.len() > FILES_MAX {
            return Err(format!("it holds {} files: {FILES_MAX} are shared at most", names.len()));
        }
        Ok(Listed { folded: names.iter().map(|p| p.to_lowercase()).collect(), names })
    }

    /// Looks at the file of the name `path`, and no other the disk takes
    /// for it.
    fn look(&self, opened: &Opened, path: &str, look: &mut Option<look::Look>, settle: u64) -> Found {
        if self.names.contains(path) {
            return look::at(opened, path, look, settle);
        }
        *look = None;
        if self.folded.contains(&path.to_lowercase()) {
            return Found::Gone;
        }
        if is_ours(path) {
            return Found::Not("its name is one this keeps for itself".into());
        }
        match opened.at(path) {
            // Its name is judged when it's to be placed.
            Err(_) => Found::Gone,
            Ok(p) if fs::symlink_metadata(&p).is_ok() => {
                Found::Not("a folder, or a link, is in its place on this device: it's left".into())
            }
            Ok(p) if unreadable(opened, &p) => Found::Not("the folder it's in can't be read".into()),
            Ok(_) => Found::Gone,
        }
    }
}

/// Whether `path`, which isn't there, is in a folder that can't be read:
/// it may be there after all.
fn unreadable(opened: &Opened, path: &Path) -> bool {
    let dirs = path.ancestors().skip(1).take_while(|d| d.starts_with(opened.root()));
    dirs.filter(|d| d.exists()).any(|d| fs::read_dir(d).is_err())
}

/// Removes what a call cut short had fetched.
fn swept(opened: &Opened) {
    for e in fs::read_dir(opened.root().join(RECYCLED)).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(STAGED) {
            palantarr_sdk::disk::discard(&e.path());
        }
    }
}

/// Why `one` isn't looked at: another folder is in it, or it in another.
fn overlap(one: &Shared, shared: &[Shared], titles: &[Target]) -> Option<String> {
    let real = |f: &str| {
        let path = palantarr_sdk::local_path(f);
        // told: compared as it's written; one that can't be read says so as it's synced.
        palantarr_file_ops::fs::canonicalize(&path).unwrap_or(path)
    };
    let mine = real(&one.folder);
    let within = |other: &str| {
        let other = real(other);
        mine.starts_with(&other) || other.starts_with(&mine)
    };
    if shared.iter().filter(|s| s.name == one.name).count() > 1 {
        return Some("two folders have this name: each needs its own".into());
    }
    let others = shared.iter().filter(|s| *s != one).map(|s| &s.folder).chain(titles.iter().map(|t| &t.folder));
    let other = others.into_iter().find(|f| within(f))?;
    Some(format!("it's in the same place as {other}: a shared folder is only that"))
}
