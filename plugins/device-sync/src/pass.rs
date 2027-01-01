//! A pass over the folders: what's kept against what's placed, decided by
//! [`steps`](crate::steps) and done a file at a time, for as long as a
//! call lasts.
//!
//! A title goes one way: what's kept is placed, and nothing on the disk is
//! stored. So a file changed on the disk is left as it is, where a file of
//! the user's own would be stored.

use std::{
    collections::BTreeMap,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use palantarr_file_ops::{
    folder::Opened,
    look::Stamp,
    steps::{Folder, Sides, Step, Why},
};
use palantarr_sdk::{
    MediaAsset, OfflineItem,
    one_user::For,
    runtime::{Expect, Host, PluginError},
};
use serde::{Deserialize, Serialize};

use crate::{
    config::{Shared, Target},
    file::{ANOTHER, CHANGED, File, Stop, Tools, Wanted},
    folder::{MARKER, WriteAt, answers, path_for, takes},
    record::{Held, Record, Records},
    shared::Sharing,
};

/// The plugin's own documents: how the last pass went.
pub(crate) const STATE: &str = "state";
const LAST: &str = "last";
/// Until when, in seconds, the pass being made is the only one.
const TURN: &str = "turn";
/// Longer than any call lasts.
const TURN_SECS: u64 = 90;

/// How the last pass went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// Why nothing was done at all.
    pub error: Option<String>,
    /// Why a folder wasn't kept in step, by the folder.
    pub folders: BTreeMap<String, String>,
    /// Kept files that have no place, each with its title and why.
    pub unplaced: Vec<(String, String)>,
    /// Why a shared folder wasn't kept in step, by its name.
    #[serde(default)]
    pub shared: BTreeMap<String, String>,
    /// Whether there's more to do that needs no one.
    pub more: bool,
}

/// Takes the folders for `me`, or says whose they are: no one's after the
/// first who asked, as another's kept titles would take theirs away.
pub async fn take_for(host: &Host, me: &For) -> Result<(), PluginError> {
    host.take_for(me).await?.map_err(|whose| {
        PluginError::Forbidden(format!(
            "this device's folders are kept in step for {}: only one user's titles are",
            whose.name
        ))
    })
}

/// What a pass is made with.
pub struct Pass<'a> {
    pub host: &'a Host,
    pub user: &'a str,
    pub until: Instant,
    pub write: WriteAt,
    /// The folders of the user's own files.
    pub shared: &'a [Shared],
    /// How long one must have been still, in seconds ([`shared::SETTLE`]).
    pub settle: u64,
}

/// What's kept for one folder: each file by its path in it (none while its
/// files can't be read: it's left as it is), and those not placed, by name
/// and why.
#[derive(Default)]
struct Kept {
    files: BTreeMap<String, Option<Wanted>>,
    unplaced: Vec<(String, String)>,
}

/// How the last pass went, as it was recorded.
pub async fn last(host: &Host) -> Result<Last, PluginError> {
    Ok(host.store().get::<Last>(STATE, LAST).await?.map(|d| d.value).unwrap_or_default())
}

impl Pass<'_> {
    /// Brings `targets`' folders towards what's kept, and records how it
    /// went: the last pass's word while another is being made.
    pub async fn run(&self, targets: &[Target]) -> Result<Last, PluginError> {
        if !self.turn_taken().await? {
            return last(self.host).await;
        }
        let done = self.recorded(targets).await;
        let _ = self.host.store().delete(STATE, TURN, Expect::Any).await?;
        done
    }

    /// Whether this pass is the only one. A call that was cut short never
    /// says it ended: its turn is over once no call could still be running.
    async fn turn_taken(&self) -> Result<bool, PluginError> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let turn = self.host.store().get::<u64>(STATE, TURN).await?;
        if turn.as_ref().is_some_and(|t| t.value > now && t.value <= now + TURN_SECS) {
            return Ok(false);
        }
        let expect = turn.map_or(Expect::Absent, |t| Expect::Version(t.version));
        Ok(self.host.store().put(STATE, TURN, &(now + TURN_SECS), expect).await?.is_ok())
    }

    async fn recorded(&self, targets: &[Target]) -> Result<Last, PluginError> {
        // Neither waits on the other: what's kept can't be read by one who
        // may not download, whose own files are theirs all the same.
        let shared = self.over_shared(targets).await;
        let titles =
            if targets.is_empty() && !self.shared.is_empty() { Ok(Last::default()) } else { self.over(targets).await };
        let mut last = match &titles {
            Ok(last) => last.clone(),
            Err(e) => Last { error: Some(e.to_string()), ..Last::default() },
        };
        let done = match shared {
            Ok(went) => {
                (last.shared, last.more) = (went.refused, last.more || went.more);
                titles.map(|_| last.clone())
            }
            Err(e) => {
                last.error.get_or_insert_with(|| e.to_string());
                Err(e)
            }
        };
        let _ = self.host.store().put(STATE, LAST, &last, Expect::Any).await?;
        done
    }

    /// Brings the shared folders in step.
    async fn over_shared(&self, targets: &[Target]) -> Result<crate::shared::Went, PluginError> {
        if self.shared.is_empty() {
            return Ok(crate::shared::Went::default());
        }
        let device = self.host.own_id().await?;
        self.sharing(&device).run(self.shared, targets).await
    }

    fn sharing<'s>(&'s self, device: &'s str) -> Sharing<'s> {
        let Pass { host, user, until, write, settle, .. } = *self;
        Sharing { host, user, device, until, write, settle }
    }

    /// Keeps what the user chose of a shared file that waits.
    pub async fn choose(&self, name: &str, path: &str, keep: &str) -> Result<(), PluginError> {
        let one = self.shared_named(name)?;
        self.in_turn(async || self.sharing(&self.host.own_id().await?).choose(one, path, keep).await).await
    }

    /// Begins the shared folder `name` again, as if new on this device.
    pub async fn restart(&self, name: &str) -> Result<(), PluginError> {
        let one = self.shared_named(name)?;
        self.in_turn(async || self.sharing("").restart(one).await).await
    }

    fn shared_named(&self, name: &str) -> Result<&Shared, PluginError> {
        let named = self.shared.iter().find(|s| s.name == name);
        named.ok_or_else(|| PluginError::BadRequest(format!("no shared folder is called {name}")))
    }

    /// Does what the user asked while no pass is being made.
    async fn in_turn(&self, asked: impl AsyncFnOnce() -> Result<(), PluginError>) -> Result<(), PluginError> {
        if !self.turn_taken().await? {
            return Err(PluginError::BadRequest("the folders are being synced: retry once that ends".into()));
        }
        let done = asked().await;
        let _ = self.host.store().delete(STATE, TURN, Expect::Any).await?;
        done
    }

    async fn over(&self, targets: &[Target]) -> Result<Last, PluginError> {
        let kept = self.host.kept_offline(Some(self.user), None).await?;
        if !kept.keeping {
            // Never read as nothing kept any more.
            return Err(PluginError::BadRequest("this server keeps nothing offline: it follows no server".into()));
        }
        let id = self.host.own_id().await?;
        let records = Records::new(self.host.clone());
        let mut held: BTreeMap<String, Vec<Held>> = BTreeMap::new();
        for h in records.all::<Record>().await? {
            held.entry(h.record.folder.clone()).or_default().push(h);
        }
        let mut last = Last::default();
        let mut folders: Vec<&str> = targets.iter().map(|t| t.folder.as_str()).collect();
        folders.sort_unstable();
        folders.dedup();
        for folder in folders {
            let opened = answers(folder).await.and_then(|()| Opened::claim(folder, MARKER, &id));
            let opened = match opened {
                Ok(opened) => opened,
                Err(why) => {
                    palantarr_sdk::log::warn!(folder = folder, why = why; "a folder isn't kept in step");
                    last.folders.insert(folder.to_owned(), why);
                    continue;
                }
            };
            let of = held.remove(folder).unwrap_or_default();
            let kept = kept_for(&targets.iter().filter(|t| t.folder == folder).collect::<Vec<_>>(), &kept.items);
            last.unplaced.extend(kept.unplaced.iter().cloned());
            last.more |= self.step(&records, folder, &opened, kept, of).await?;
        }
        Ok(last)
    }

    /// Brings one folder towards `kept`; whether time ran out.
    async fn step(
        &self,
        records: &Records,
        folder: &str,
        opened: &Opened,
        kept: Kept,
        held: Vec<Held>,
    ) -> Result<bool, PluginError> {
        let tools = Tools { host: self.host, user: self.user, records, until: self.until, write: self.write };
        let mut held: BTreeMap<String, Held> = held.into_iter().map(|h| (h.record.path.clone(), h)).collect();
        let found = looked(opened, &kept, &held);
        let mut steps: Vec<(&str, Step)> = found.steps().into_iter().collect();
        // What's taken away makes room for what's placed.
        steps.sort_by_key(|(_, s)| !matches!(s, Step::Ask(Why::GoneThere)));
        for (path, step) in steps {
            let wanted = kept.files.get(path).and_then(Option::as_ref);
            let mut one = match (held.remove(path), wanted) {
                (Some(one), _) => one,
                (None, Some(w)) => Held::new(new_record(folder, path, w)),
                (None, None) => continue,
            };
            let is_kept = kept.files.contains_key(path);
            if one.record.waits.as_ref().is_some_and(|w| w.held) && matches!(step, Step::Place { .. }) {
                continue;
            }
            let was = one.record.clone();
            let mut file = File { tools: &tools, folder: opened, held: &mut one };
            let done = match (&step, wanted) {
                (Step::Place { .. }, Some(w)) => file.place(w).await,
                (Step::Ask(Why::GoneThere), _) => file.remove().await,
                (_, _) if !is_kept => Err(Stop::Changed(None)),
                (step, _) => Err(why(step, &file.held.record).map_or(Stop::Settled, Stop::Wait)),
            };
            match done {
                Ok(()) => {}
                Err(Stop::Time) => return Ok(true),
                Err(Stop::Failed(e)) => return Err(e),
                Err(Stop::Changed(_)) if !is_kept => {
                    // No longer kept, and gone, never placed, or no longer
                    // what was placed: what's there is the user's own now.
                    file.drop_work();
                    records.forget(file.held).await?;
                }
                Err(stop) => {
                    let waits = stop.waits();
                    if let Stop::Changed(stamp) = stop {
                        file.drop_work();
                        file.held.record.changed = stamp;
                    }
                    file.held.record.waits = waits;
                    if file.held.record != was {
                        records.write(file.held).await?;
                    }
                }
            }
        }
        Ok(false)
    }

    /// Tries again what waits, for the user: a file held is no longer, one
    /// found changed is read again, and one taken out of its folder is
    /// placed as new.
    pub async fn retry(&self, targets: &[Target]) -> Result<(), PluginError> {
        self.in_turn(async || self.again(targets).await).await
    }

    async fn again(&self, targets: &[Target]) -> Result<(), PluginError> {
        let id = self.host.own_id().await?;
        let records = Records::new(self.host.clone());
        for mut held in records.all::<Record>().await? {
            let r = &mut held.record;
            if r.waits.is_none() || !targets.iter().any(|t| t.folder == r.folder) {
                continue;
            }
            let opened = answers(&r.folder).await.and_then(|()| Opened::claim(&r.folder, MARKER, &id));
            let Ok(opened) = opened else { continue };
            if opened.at(&r.path).is_ok_and(|p| Stamp::at(&p).is_err()) {
                r.placed = None;
            }
            (r.waits, r.changed) = (None, None);
            records.write(&mut held).await?;
        }
        Ok(())
    }
}

/// Why a file waits by `step`, in words.
fn why(step: &Step, record: &Record) -> Option<String> {
    Some(match step {
        Step::Ask(Why::GoneHere) => "it was taken out of the folder: retry puts it back".into(),
        Step::Ask(Why::SameButForCase(other)) => format!("{other} is there, and some disks can't tell the two apart"),
        Step::Ask(Why::BadName) => "a folder is where this file goes, or a file where its folder does".into(),
        Step::KeepBoth | Step::Store { .. } if record.placed.is_none() => ANOTHER.into(),
        Step::KeepBoth | Step::Store { .. } => CHANGED.into(),
        _ => return None,
    })
}

/// The kept files the `targets` of one folder want, by where each goes: a
/// title's by the first that takes it. Of two that would be one file, the
/// first is placed.
fn kept_for(targets: &[&Target], items: &[OfflineItem]) -> Kept {
    let mut kept = Kept::default();
    for item in items {
        for file in &item.files {
            let mut left = |why: String| kept.unplaced.push((format!("{}: {}", item.title, file.filename), why));
            let path = match layout_for(targets, item) {
                Ok(None) => continue,
                Ok(Some(layout)) => path_for(layout, item, file),
                Err(why) => Err(why),
            };
            match path {
                Err(why) => left(why),
                Ok(path) if kept.files.contains_key(&path) => {
                    left(format!("another kept file goes to {path}: a layout with {{id}} tells them apart"));
                }
                Ok(path) if !item.ready => {
                    left("its files can't be read now: what's placed is left as it is".into());
                    kept.files.insert(path, None);
                }
                Ok(path) if file.size_bytes.is_none() => {
                    left("its size isn't known, so a copy couldn't be told whole".into());
                    kept.files.insert(path, None);
                }
                Ok(path) => {
                    kept.files.insert(path, Some(wanted(item, file)));
                }
            }
        }
    }
    kept
}

/// The layout of the first of `targets` that takes `item`, if one does.
fn layout_for<'t>(targets: &[&'t Target], item: &OfflineItem) -> Result<Option<&'t str>, String> {
    for target in targets.iter().filter(|t| t.media_type == item.media_type) {
        if takes(target.only.as_deref(), item)? {
            return Ok(Some(&target.layout));
        }
    }
    Ok(None)
}

/// The files of `items` that `target` has no place for, by name, and why.
pub fn unplaced(target: &Target, items: &[OfflineItem]) -> Vec<(String, String)> {
    kept_for(&[target], items).unplaced
}

fn wanted(item: &OfflineItem, file: &MediaAsset) -> Wanted {
    // Not said, it's this copy's own.
    let version = file.version.clone().unwrap_or_else(|| item.kept_at.to_rfc3339());
    Wanted {
        item: OfflineItem { files: vec![], ..item.clone() },
        asset_id: file.id.clone(),
        version: format!("{}/{}@{version}", item.item_id, file.id),
        size: file.size_bytes.unwrap_or_default(),
    }
}

fn new_record(folder: &str, path: &str, w: &Wanted) -> Record {
    Record {
        folder: folder.to_owned(),
        path: path.to_owned(),
        plugin: w.item.plugin.clone(),
        media_type: w.item.media_type.clone(),
        item_id: w.item.item_id.clone(),
        asset_id: w.asset_id.clone(),
        title: w.item.title.clone(),
        ..Record::default()
    }
}

/// The folder as the decision table reads it. The disk's file is taken for
/// what was placed until it's been read and found not to be: before it's
/// replaced or taken away, it always is ([`File`]).
fn looked(opened: &Opened, kept: &Kept, held: &BTreeMap<String, Held>) -> Folder {
    let mut files = BTreeMap::new();
    for path in kept.files.keys().chain(held.keys()) {
        let record = held.get(path).map(|h| &h.record);
        let agreed = record.and_then(|r| r.placed.as_ref()).map(|p| p.version.clone());
        let stored = match kept.files.get(path) {
            Some(Some(w)) => Some(w.version.clone()),
            // Kept, and can't be read now: as it was.
            Some(None) => agreed.clone(),
            None => None,
        };
        let there = opened.at(path).ok().and_then(|p| Stamp::at(&p).ok());
        let known = record.and_then(|r| r.changed.as_ref());
        // One being put in place now is there or not, and is found out by it.
        let begun = record.is_some_and(|r| r.placed.is_none() && r.work.is_some());
        let disk = match (there, &agreed) {
            (None, _) => None,
            (Some(_), None) if begun => None,
            (Some(now), _) if known == Some(&now) => Some("changed".to_owned()),
            (Some(_), Some(placed)) => Some(placed.clone()),
            (Some(_), None) => Some("another".to_owned()),
        };
        files.insert(path.clone(), Sides { disk, agreed, stored });
    }
    Folder { files }
}
