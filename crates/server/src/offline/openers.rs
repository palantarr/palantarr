//! What opens the items kept, kept with them: each plugin on this device
//! with a viewer for an item is asked which of its sets' files that
//! viewer needs (`POST /v1/viewers/{viewer}/needs`), and those are had from
//! the server followed ([`crate::file_sets`]) before the item counts as
//! kept. One that can't be had leaves the item kept, saying why it opens
//! only with the server in reach, and is tried again as what's kept is
//! looked after; so is all of it when a plugin comes, goes or changes.
//!
//! A file is there once, whatever number of items need it, counted once in
//! what's kept, and goes with the last of them.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};

use palantarr_sdk::{
    Manifest, NeededFile, ViewedFile, ViewedItem, ViewerNeeds,
    http::encode_component as enc,
    sync::{Locked as _, RwLocked as _},
};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    ItemKey, Offline, Record,
    keeping::{Begun, Stop, Terms},
};
use crate::{
    api::AppState,
    file_sets::followed::{have, let_go},
    registry::Plugin,
};

/// How long a plugin has to say what a viewer needs.
const ASKED: Duration = Duration::from_secs(15);

/// What opens a kept item here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Openers {
    pub needs: Vec<KeptNeed>,
    /// The plugins asked, as they were ([`marks`]).
    asked: String,
    /// Why one of them can't open it with the server out of reach.
    pub needs_server: Option<String>,
}

/// A file of a plugin's set, kept for the items it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeptNeed {
    plugin: String,
    file: NeededFile,
    sha256: String,
    size: u64,
}

impl KeptNeed {
    /// What makes it one file here.
    fn id(&self) -> (&str, &str, &str) {
        (&self.plugin, &self.file.set, &self.sha256)
    }
}

/// The plugins here with a viewer for one of `types`, and files it may need.
fn openers(s: &AppState, types: &[String]) -> Vec<Arc<Plugin>> {
    let opens = |m: &Manifest| !m.file_sets.is_empty() && m.viewers.iter().any(|v| v.opens_any(types));
    s.registry.live().into_iter().filter(|p| opens(&p.manifest)).collect()
}

/// `plugins` as they are now: another version of one, or of its files, isn't
/// the same.
fn marks(plugins: &[Arc<Plugin>]) -> String {
    let mark = |p: &Arc<Plugin>| {
        let files: Vec<_> = p.manifest.file_sets.iter().map(|s| (&s.name, &s.files)).collect();
        let files = Sha256::digest(serde_json::to_vec(&files).expect("files serialize"));
        format!("{}@{}:{}", p.manifest.id, p.manifest.version, hex::encode(files))
    };
    plugins.iter().map(mark).collect::<Vec<_>>().join(" ")
}

/// What the viewers of `p` need to open `record`'s item.
async fn needed(s: &AppState, p: &Plugin, record: &Record) -> Result<Vec<NeededFile>, String> {
    let types = &record.item.item.asset_types;
    let file = |f: &super::KeptFile| ViewedFile {
        filename: f.asset.filename.clone(),
        content_type: f.asset.content_type.clone(),
    };
    let item = ViewedItem { types: types.clone(), files: record.files.iter().map(file).collect() };
    let mut needed = vec![];
    for viewer in p.manifest.viewers.iter().filter(|v| v.opens_any(types)) {
        let url = format!("{}/v1/viewers/{}/needs", p.url, enc(&viewer.id));
        let asked = p.call(s.registry.http(), Method::POST, &url).timeout(ASKED).json(&item).send().await;
        // One that doesn't know the question has nothing to say.
        if asked.as_ref().is_ok_and(|r| r.status() == StatusCode::NOT_FOUND) {
            continue;
        }
        let said: ViewerNeeds = crate::body::plugin_answer(asked)
            .await
            .map_err(|e| format!("it didn't say what it needs to open this: {}", e.error))?;
        needed.extend(said.files.into_iter().filter(|f| !needed.contains(f)).collect::<Vec<_>>());
    }
    Ok(needed)
}

impl Offline {
    // --- Having them ---

    /// `record`, just fetched as `b` within `terms`, with what opens it here.
    pub(super) async fn with_openers(
        &self,
        s: &AppState,
        b: &Begun,
        record: Record,
        terms: &Terms,
    ) -> Result<Record, Stop> {
        let openers = self.gathered(s, &record, Some(b), terms).await?;
        Ok(Record { openers, ..record })
    }

    /// What opens `record`'s item, here once this answers. The caller holds
    /// [`Offline::gathering`] until it's in the record.
    async fn gathered(&self, s: &AppState, record: &Record, b: Option<&Begun>, terms: &Terms) -> Result<Openers, Stop> {
        let plugins = openers(s, &record.item.item.asset_types);
        let mut had = Openers { asked: marks(&plugins), ..Openers::default() };
        let mut wrong = vec![];
        for p in &plugins {
            match self.gathered_of(s, p, record, b, terms, &mut had.needs).await {
                Ok(()) => {}
                Err(Stop::Failed(why)) => {
                    tracing::warn!(plugin = %p.manifest.id, item = %record.item.item.id, %why, "a kept item can't be opened offline by a plugin here");
                    wrong.push(format!("{}: {why}", p.manifest.name));
                }
                Err(stop) => {
                    self.unneeded.locked().append(&mut had.needs);
                    return Err(stop);
                }
            }
        }
        had.needs_server = (!wrong.is_empty()).then(|| wrong.join("; "));
        Ok(had)
    }

    async fn gathered_of(
        &self,
        s: &AppState,
        p: &Plugin,
        record: &Record,
        b: Option<&Begun>,
        terms: &Terms,
        had: &mut Vec<KeptNeed>,
    ) -> Result<(), Stop> {
        let m = &p.manifest;
        for file in needed(s, p, record).await? {
            if terms.automatic && !self.network_lets().await {
                return Err(Stop::Failed("waiting for a network that isn't metered".into()));
            }
            let size = m.file_set(&file.set).and_then(|s| s.file(&file.path)).map_or(0, |f| f.size);
            let taken = record.size() + had.iter().map(|n| n.size).sum::<u64>() + size;
            if terms.room.is_some_and(|room| taken > room) {
                return Err(Stop::Full(taken));
            }
            let before = b.and_then(|b| self.going(b)).map(|k| k.progress).unwrap_or_default();
            let step = format!("Getting what opens it: {}, {}", m.name, file.path);
            let got = |got: u64| {
                let Some(b) = b else { return };
                self.said(b, |k| {
                    k.progress.step.clone_from(&step);
                    k.progress.done_bytes = before.done_bytes + got;
                    k.progress.total_bytes = before.total_bytes.map(|total| total + size);
                });
            };
            got(0);
            let (sha256, size) = have(s, m, &file, |state| got(state.got)).await?;
            got(size);
            had.push(KeptNeed { plugin: m.id.clone(), file, sha256, size });
            if b.is_some_and(|b| self.going(b).is_none()) {
                return Err(Stop::Removed);
            }
        }
        Ok(())
    }

    /// Has what opens each item kept, where that isn't so yet or the
    /// plugins here aren't those that were asked.
    pub(super) async fn have_openers(&self, s: &AppState) {
        let kept: Vec<(ItemKey, Record)> = self.kept.reading().iter().map(|(k, r)| (k.clone(), r.clone())).collect();
        // What failed for one item isn't asked for again for each other.
        let mut failed: HashSet<String> = HashSet::new();
        for (key, record) in kept {
            let was = &record.openers;
            if !self.openers_due(s, &record) || was.needs_server.as_ref().is_some_and(|why| failed.contains(why)) {
                continue;
            }
            let had = was.needs.iter().map(|n| n.size).sum::<u64>();
            let room = record.rule.is_some().then(|| self.room().saturating_add(record.size() + had));
            let _gathering = self.gathering.read().await;
            let now = match self.gathered(s, &record, None, &Terms { room, automatic: true }).await {
                Ok(now) => now,
                Err(stop) => Openers { needs_server: Some(stop.to_string()), ..was.clone() },
            };
            failed.extend(now.needs_server.clone());
            if now == *was {
                continue;
            }
            // Kept again meanwhile, that copy has its own.
            let (dir, mut spare) = (record.dir.clone(), now.needs.clone());
            let amended = self.amend(&key, |r| {
                if r.dir == dir {
                    spare = std::mem::replace(&mut r.openers, now).needs;
                }
            });
            if let Err(error) = amended.await {
                tracing::warn!(?key, %error, "what opens a kept item couldn't be noted");
            }
            self.unneeded.locked().append(&mut spare);
        }
    }

    /// Whether what opens `record`'s item is to be asked for (again): not
    /// while a plugin that opens it is only out for now.
    fn openers_due(&self, s: &AppState, record: &Record) -> bool {
        let was = &record.openers;
        let out = |id: &str| s.registry.find(id).is_none() && s.registry.recalled(id).is_some();
        if was.needs.iter().any(|n| out(&n.plugin)) {
            return false;
        }
        let here = |n: &KeptNeed| s.file_sets.has(&n.plugin, &n.file.set, &n.sha256, n.size);
        was.needs_server.is_some()
            || !was.needs.iter().all(here)
            || was.asked != marks(&openers(s, &record.item.item.asset_types))
    }

    /// Has the files of the plugin of `m`, about to take the place of the
    /// one here, that what's kept needs: until then the one here opens it.
    pub(crate) async fn before_another(&self, s: &AppState, m: &Manifest) -> Result<(), String> {
        let mut needed: Vec<NeededFile> = vec![];
        for record in self.kept.reading().values() {
            let theirs = record.openers.needs.iter().filter(|n| n.plugin == m.id).map(|n| &n.file);
            let declared = theirs.filter(|f| m.file_set(&f.set).is_some_and(|s| s.file(&f.path).is_some()));
            needed.extend(declared.cloned());
        }
        needed.sort();
        needed.dedup();
        for file in needed {
            have(s, m, &file, |_| {}).await.map_err(|e| format!("what opens your kept items ({}): {e}", file.path))?;
        }
        Ok(())
    }

    // --- Letting them go ---

    /// Lets go the files the items removed or kept anew needed, that no
    /// item kept does now. While some are being had for one it waits: that
    /// keeping calls this once it's through.
    pub(super) async fn let_unneeded_go(&self, s: &AppState) {
        let Ok(_alone) = self.gathering.try_write() else { return };
        let unneeded = std::mem::take(&mut *self.unneeded.locked());
        for n in unneeded {
            let needed = self.kept.reading().values().any(|r| r.openers.needs.iter().any(|o| o.id() == n.id()));
            if !needed {
                let_go(s, &n.plugin, &n.file.set, &n.sha256).await;
            }
        }
    }

    // --- What they take ---

    /// What the files that open what's kept take, each once.
    pub(super) fn openers_size(&self) -> u64 {
        let kept = self.kept.reading();
        let needs = kept.values().flat_map(|r| &r.openers.needs);
        needs.map(|n| (n.id(), n.size)).collect::<BTreeMap<_, _>>().values().sum()
    }
}
