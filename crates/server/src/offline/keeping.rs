//! Keeping an item offline: read from the server's listing, its files
//! fetched as ones to keep (`keep_offline` there, and its policies), its
//! art beside them, into a folder of their own beside any copy kept
//! before. The item's record names the copy it's in, so writing it anew is
//! the one step that makes the new copy the kept one: until then the old
//! one is, whole, whatever stops in between, and a file of it still open
//! in a viewer holds nothing up.
//!
//! Each thing is kept once: where an asset is listed with what's inside it
//! (an archive's entries, `MediaAsset::inside`), those are kept and it
//! isn't. One whose parts name no such asset, not all of it being listed,
//! is kept beside them. A viewer that reads them plays offline as it does online, and
//! nothing here has to open an archive of whatever format.
//!
//! Where the user has titles kept converted, one the server converts as it
//! plays, and lists the parts of, is kept so in place of its file: its parts
//! one after another in one file, and where each is in the record.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::Utc;
use palantarr_api::{ItemAssetsView, KeepProgress, MergedProgress, ServerCopy};
use palantarr_sdk::{
    AssetParts, FromPlugin, IMAGE_MAX_BYTES, IMAGE_TYPES, Item, LibraryPage, MediaAsset, ProgressItem,
    sync::{Locked as _, RwLocked as _},
    under_way::UnderWay,
};
use tokio::io::AsyncWriteExt as _;

use super::{
    ART, ItemKey, Keeping, KeptArt, KeptFile, KeptPart, KeptPlace, Offline, Record, enc, removed, role_name,
    rules::{KeptBy, same},
    swept, write_record, write_whole,
};
use crate::{
    api::AppState,
    downloads::{dedupe_filename, next_chunk, sanitize_filename},
    follow::Follow,
};

/// The most the server's answer about an item or its files may hold.
const ANSWER_MAX: usize = 16 << 20;
/// Why a keeping nobody asked for just now stops part way.
const METERED_NOW: &str = "stopped: the network is a metered one now";
/// How often it's looked whether a kept item being played is closed.
const CLOSED_EVERY: Duration = Duration::from_secs(1);

/// What a keeping is held to.
#[derive(Default)]
pub(super) struct Terms {
    /// The most it may take, files and art; none, whatever it takes.
    pub room: Option<u64>,
    /// Nobody asked for it now: it stops where the network is one the
    /// user's rules leave alone.
    pub automatic: bool,
}

/// A keeping begun: the item, and the folder its copy goes in. One removed
/// and kept again is another keeping, and this one stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Begun {
    pub key: ItemKey,
    pub dir: String,
}

/// A file to keep: `asset`, and where that's one converted as it plays, the
/// one it's converted `from`.
#[derive(Debug)]
pub(super) struct Wanted {
    pub asset: MediaAsset,
    from: Option<MediaAsset>,
}

/// Told `true` as fetching starts and `false` once none is left.
pub type OnFetching = Arc<dyn Fn(bool) + Send + Sync>;

/// How many items are being fetched, and who's told.
#[derive(Default)]
pub(super) struct Fetching {
    now: usize,
    /// While what's kept is looked after: one title after another, with no
    /// end said between them, since Android lets an app out of sight stay
    /// busy but not become it.
    passing: bool,
    said: bool,
    pub told: Option<OnFetching>,
}

impl Fetching {
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        change(self);
        let fetching = self.now > 0 || (self.said && self.passing);
        if fetching != self.said {
            self.said = fetching;
            if let Some(told) = &self.told {
                told(fetching);
            }
        }
    }
}

/// A change to [`Fetching`], undone when it's dropped, however what it's
/// for ends.
pub(super) struct Until<'a>(&'a Mutex<Fetching>, fn(&mut Fetching));

impl Drop for Until<'_> {
    fn drop(&mut self) {
        self.0.locked().change(self.1);
    }
}

/// Why a keeping stopped.
#[derive(Debug, PartialEq)]
pub(super) enum Stop {
    /// It takes more than its room: this much at least.
    Full(u64),
    /// Removed while it was kept.
    Removed,
    Failed(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Stop::Failed(why)
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::Full(_) => f.write_str("it takes more than your limit leaves"),
            Stop::Removed => f.write_str("removed while it was kept"),
            Stop::Failed(why) => f.write_str(why),
        }
    }
}

impl Offline {
    /// Where `user` had got to in `key` as it was kept, if they had: none,
    /// it isn't kept.
    pub(crate) fn place_as_kept(&self, key: &ItemKey, user: &str) -> Option<Option<ProgressItem>> {
        let kept = self.kept.reading();
        let place = kept.get(key)?.place.as_ref();
        Some(place.filter(|p| p.user == user).map(|p| p.item.clone()))
    }

    /// Where `user` had got to in each item kept, as it was kept.
    pub(crate) fn places_as_kept(&self, user: &str) -> Vec<FromPlugin<ProgressItem>> {
        let kept = self.kept.reading();
        let theirs = |r: &Record| r.place.as_ref().filter(|p| p.user == user).map(|p| p.item.clone());
        kept.iter().filter_map(|(k, r)| Some(FromPlugin { plugin: k.plugin.clone(), item: theirs(r)? })).collect()
    }

    /// While what's kept is looked after (see [`Fetching::passing`]).
    pub(super) fn while_passing(&self) -> Until<'_> {
        self.while_fetching(|n| n.passing = true, |n| n.passing = false)
    }

    fn while_fetching(&self, from: fn(&mut Fetching), until: fn(&mut Fetching)) -> Until<'_> {
        self.fetching.locked().change(from);
        Until(&self.fetching, until)
    }

    /// Starts keeping `key` from `f`'s server by the user's hand, unless
    /// it's under way already (then it's theirs from now, not a rule's):
    /// how it goes is in [`Offline::list`].
    pub(crate) fn keep(self: &Arc<Self>, s: &AppState, f: &Follow, key: &ItemKey) {
        let begun = self.begin(key, None);
        let (me, s, f) = (self.clone(), s.clone(), f.clone());
        tokio::spawn(async move {
            me.note_unfinished().await;
            if let Some(begun) = begun {
                let _ = me.keep_now(&s, &f, &begun, &Terms::default()).await; // told: beside the item
            }
        });
    }

    /// Notes that `key` is being kept, for `rule` or by hand: none when
    /// it's under way already.
    pub(super) fn begin(&self, key: &ItemKey, rule: Option<KeptBy>) -> Option<Begun> {
        let mut keeping = self.keeping.locked();
        if let Some(k) = keeping.get_mut(key).filter(|k| k.progress.error.is_none()) {
            if rule.is_none() {
                k.rule = None;
            }
            return None;
        }
        let dir = Utc::now().timestamp_micros().to_string();
        let progress = KeepProgress { step: "Reading the item".into(), ..KeepProgress::default() };
        keeping.insert(key.clone(), Keeping { title: key.item_id.clone(), dir: dir.clone(), progress, rule });
        Some(Begun { key: key.clone(), dir })
    }

    /// Keeps the item `b` began, in place of any copy kept before; stopped,
    /// that one stays.
    pub(super) async fn keep_now(&self, s: &AppState, f: &Follow, b: &Begun, terms: &Terms) -> Result<(), Stop> {
        let under_way = UnderWay::new(|why| self.said(b, |k| k.progress.error = Some(why)));
        let done = self.kept_now(s, f, b, terms).await;
        match &done {
            Ok(()) | Err(Stop::Removed) => under_way.over(),
            Err(stop) => {
                tracing::warn!(?b, error = %stop, "an item couldn't be kept offline");
                under_way.failed(stop.to_string());
            }
        }
        self.note_unfinished().await;
        done
    }

    async fn kept_now(&self, s: &AppState, f: &Follow, b: &Begun, terms: &Terms) -> Result<(), Stop> {
        let folder = b.key.folder(&self.kept_dir())?;
        let done = {
            let _gathering = self.gathering.read().await;
            let fetched = {
                let _one = self.while_fetching(|n| n.now += 1, |n| n.now -= 1);
                match self.fetch(f, b, folder.join(&b.dir), terms).await {
                    Ok(record) => self.with_openers(s, b, record, terms).await,
                    Err(stop) => Err(stop),
                }
            };
            match fetched {
                Ok(record) => self.commit(b, &folder, record).await,
                Err(stop) => Err(stop),
            }
        };
        self.let_unneeded_go(s).await;
        if done.is_ok() {
            return done;
        }
        if let Err(e) = removed(&folder.join(&b.dir)).await {
            tracing::warn!(?b, error = %e, "what was fetched of an item that couldn't be kept is left until the next start");
        }
        // told: with a copy before it, the item's folder isn't empty, and stays.
        let _ = tokio::fs::remove_dir(&folder).await;
        done
    }

    /// Makes `record` the copy of its item that's kept, once it's whole in
    /// `folder` and the one before isn't being played.
    async fn commit(&self, b: &Begun, folder: &Path, record: Record) -> Result<(), Stop> {
        let key = &b.key;
        while self.in_play(key) && self.going(b).is_some() {
            self.said(b, |k| k.progress.step = "Fetched: waiting until the copy here is closed".into());
            tokio::time::sleep(CLOSED_EVERY).await;
        }
        let _one = self.writing.lock().await;
        let Some(Keeping { rule, .. }) = self.going(b) else {
            self.unneeded.locked().extend(record.openers.needs);
            return Err(Stop::Removed);
        };
        let opened_at = self.kept.reading().get(key).and_then(|r| r.opened_at);
        let record = Record { rule, opened_at, ..record };
        write_record(folder, &record).await?;
        tracing::info!(?key, size = record.size(), "an item kept offline");
        let before = self.kept.writing().insert(key.clone(), record);
        self.unneeded.locked().extend(before.into_iter().flat_map(|r| r.openers.needs));
        self.keeping.locked().remove(key);
        // The copy before it: a file of it still open elsewhere may hold it.
        if let Err(e) = swept(folder, &b.dir) {
            tracing::warn!(?key, error = %e, "the copy kept before is left until the next start");
        }
        self.art_held_again();
        Ok(())
    }

    /// Changes how keeping `b` goes, if it's still under way.
    pub(super) fn said(&self, b: &Begun, change: impl FnOnce(&mut Keeping)) {
        if let Some(k) = self.keeping.locked().get_mut(&b.key).filter(|k| k.dir == b.dir) {
            change(k);
        }
    }

    /// How `b` stands, if it's still under way: not removed meanwhile.
    pub(super) fn going(&self, b: &Begun) -> Option<Keeping> {
        self.keeping.locked().get(&b.key).filter(|k| k.dir == b.dir).cloned()
    }

    /// The item of `b`, its files and its art fetched into `at`.
    async fn fetch(&self, f: &Follow, b: &Begun, at: PathBuf, terms: &Terms) -> Result<Record, Stop> {
        let key = &b.key;
        let item = read_item(f, key).await?;
        self.said(b, |k| {
            k.title.clone_from(&item.item.title);
            k.progress.step = "Listing its files".into();
        });
        self.note_unfinished().await;
        let listed = self.files_to_keep(f, key).await?;
        if listed.is_empty() {
            return Err(Stop::Failed(format!("{} lists no files for it", f.server)));
        }
        self.said(b, |k| k.progress.total_bytes = listed.iter().map(|w| w.asset.size_bytes).sum());
        tokio::fs::create_dir_all(&at).await.map_err(|e| format!("{}: {e}", at.display()))?;
        let mut names: HashMap<String, usize> = [(ART.to_owned(), 1)].into();
        let mut files = vec![];
        for Wanted { asset, from } in listed {
            if terms.automatic && !self.network_lets().await {
                return Err(Stop::Failed(METERED_NOW.into()));
            }
            let file = dedupe_filename(sanitize_filename(&asset.filename, "file.bin"), &mut names);
            self.said(b, |k| k.progress.step = format!("Fetching {file}"));
            let to = at.join(&file);
            let (size, parts) = match &from {
                None => (self.fetch_file(f, b, &asset, &to, terms).await?, vec![]),
                Some(_) => self.fetch_parts(f, b, &asset, &to, terms).await?,
            };
            // Kept here, it isn't one to keep from here.
            files.push(KeptFile { asset: MediaAsset { keepable: false, ..asset }, file, size, from, parts });
        }
        self.said(b, |k| k.progress.step = "Fetching its art".into());
        let art = fetch_art(f, &item.item, &at.join(ART)).await;
        let place = place_there(f, key).await;
        let record = Record { files, art, place, dir: b.dir.clone(), ..Record::of(item) };
        match terms.room {
            Some(room) if record.size() > room => Err(Stop::Full(record.size())),
            _ => Ok(record),
        }
    }

    /// One file, `asset`, to `to`, said as it comes: its size.
    async fn fetch_file(
        &self,
        f: &Follow,
        b: &Begun,
        asset: &MediaAsset,
        to: &Path,
        terms: &Terms,
    ) -> Result<u64, Stop> {
        let r = f.get_file(&file_path(&b.key, asset)).await?;
        let failed = |e: std::io::Error| format!("write {}: {e}", to.display());
        let mut out = tokio::fs::File::create(to).await.map_err(failed)?;
        let size = self.take(f, b, r, &mut out, terms).await?;
        // On the disk before the record says so: the copy before it goes then.
        out.sync_all().await.map_err(failed)?;
        Ok(size)
    }

    /// Every part of `asset`, converted as it plays, to `to` one after
    /// another: their size, and where each is.
    async fn fetch_parts(
        &self,
        f: &Follow,
        b: &Begun,
        asset: &MediaAsset,
        to: &Path,
        terms: &Terms,
    ) -> Result<(u64, Vec<KeptPart>), Stop> {
        let part_at = |part: &str| format!("{}?part={}", file_path(&b.key, asset), enc(part));
        let listed: AssetParts = f.get_json(&part_at(AssetParts::NAME), ANSWER_MAX).await?;
        if listed.parts.is_empty() {
            return Err(Stop::Failed(format!("{} lists no parts of it, converted", f.server)));
        }
        let failed = |e: std::io::Error| format!("write {}: {e}", to.display());
        let mut out = tokio::fs::File::create(to).await.map_err(failed)?;
        let (mut at, mut parts) = (0, vec![]);
        for (n, name) in listed.parts.iter().enumerate() {
            if terms.automatic && !self.network_lets().await {
                return Err(Stop::Failed(METERED_NOW.into()));
            }
            let step = format!("Fetching {}: part {} of {}", asset.filename, n + 1, listed.parts.len());
            self.said(b, |k| k.progress.step = step);
            let r = f.get_file(&part_at(&format!("{}/{name}", listed.under))).await?;
            let content_type = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
            let content_type = content_type.unwrap_or("application/octet-stream").to_owned();
            let size = self.take(f, b, r, &mut out, terms).await?;
            parts.push(KeptPart { name: name.clone(), at, size, content_type });
            at += size;
        }
        out.sync_all().await.map_err(failed)?;
        Ok((at, parts))
    }

    /// The bytes of `r` to `out`, said as they come: how many.
    async fn take(
        &self,
        f: &Follow,
        b: &Begun,
        mut r: reqwest::Response,
        out: &mut tokio::fs::File,
        terms: &Terms,
    ) -> Result<u64, Stop> {
        let mut size = 0u64;
        while let Some(chunk) = next_chunk(&mut r).await.map_err(|e| format!("{}: {e}", f.server))? {
            out.write_all(&chunk).await.map_err(|e| format!("write: {e}"))?;
            size += chunk.len() as u64;
            let mut done = None;
            self.said(b, |k| {
                k.progress.done_bytes += chunk.len() as u64;
                done = Some(k.progress.done_bytes);
            });
            let done = done.ok_or(Stop::Removed)?;
            if terms.room.is_some_and(|room| done > room) {
                return Err(Stop::Full(done));
            }
        }
        Ok(size)
    }

    /// `key`'s files to keep, as the server lists them now, each once
    /// ([`each_once`]), without the kinds the user leaves out ([`left_in`])
    /// and converted or not as they have it ([`as_kept`]).
    pub(super) async fn files_to_keep(&self, f: &Follow, key: &ItemKey) -> Result<Vec<Wanted>, String> {
        let listed: ItemAssetsView = f.get_json(&files_path(key), ANSWER_MAX).await?;
        let rules = self.rules();
        Ok(as_kept(left_in(each_once(listed.assets), &rules.leave_out), rules.converted))
    }
}

/// Where the server serves `asset` of `key` for a device to keep.
fn file_path(key: &ItemKey, asset: &MediaAsset) -> String {
    format!("{}/{}", files_path(key), enc(&asset.id))
}

/// Where the server lists `key`'s files for a device to keep, and serves each.
fn files_path(key: &ItemKey) -> String {
    format!("/api/v1/downloads/{}/{}/{}/keep", enc(&key.plugin), enc(&key.media_type), enc(&key.item_id))
}

/// `assets` without the files of a kind among `out`, unless that leaves no
/// file: then all of them.
fn left_in(assets: Vec<MediaAsset>, out: &[String]) -> Vec<MediaAsset> {
    let stays = |a: &MediaAsset| !a.kind.as_ref().is_some_and(|kind| out.iter().any(|o| same(o, kind)));
    if !assets.iter().any(|a| a.converts.is_none() && stays(a)) {
        return assets;
    }
    assets.into_iter().filter(stays).collect()
}

/// `assets` as they're to be kept: `converted`, each one the server converts
/// so in place of its file; else the files.
fn as_kept(assets: Vec<MediaAsset>, converted: bool) -> Vec<Wanted> {
    let (live, files): (Vec<_>, Vec<_>) = assets.into_iter().partition(|a| a.converts.is_some());
    let of = |file: &MediaAsset| {
        live.iter().find(|l| converted && l.keepable && l.converts.as_ref() == Some(&file.id)).cloned()
    };
    let wanted = files.into_iter().map(|file| match of(&file) {
        Some(asset) => Wanted { asset, from: Some(file) },
        None => Wanted { asset: file, from: None },
    });
    wanted.collect()
}

/// `assets` without those the others are inside: what's in them is there
/// as those others.
fn each_once(assets: Vec<MediaAsset>) -> Vec<MediaAsset> {
    let holding: HashSet<String> = assets.iter().filter_map(|a| a.inside.clone()).collect();
    assets.into_iter().filter(|a| !holding.contains(&a.id)).collect()
}

/// The files `kept`, against what the server lists `now`: changed when a
/// file came or went, or one's version is another (its size, where a
/// version isn't known); the same only when every one's version is. One
/// converted goes by the file it's converted from.
pub(super) fn against(kept: &[KeptFile], now: &[Wanted]) -> ServerCopy {
    if now.is_empty() {
        return ServerCopy::Unknown;
    }
    if kept.len() != now.len() {
        return ServerCopy::Changed;
    }
    let mut all = ServerCopy::Same;
    for k in kept {
        let Some(a) = now.iter().find(|a| a.asset.id == k.asset.id) else { return ServerCopy::Changed };
        let (was, is) = (k.from.as_ref().unwrap_or(&k.asset), a.from.as_ref().unwrap_or(&a.asset));
        match (&was.version, &is.version) {
            (Some(had), Some(has)) if had != has => return ServerCopy::Changed,
            (Some(_), Some(_)) => {}
            _ if differ(was.size_bytes, is.size_bytes) => return ServerCopy::Changed,
            _ => all = ServerCopy::Unknown,
        }
    }
    all
}

/// Whether both sizes are known, and not the same.
fn differ(a: Option<u64>, b: Option<u64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

/// `key` as the server lists it.
/// Where the user signed in there got to in the item; one that can't be
/// read is said, and keeps nothing from being kept.
async fn place_there(f: &Follow, key: &ItemKey) -> Option<KeptPlace> {
    let user = f.screens().user()?;
    let there = f.get_json_if_let::<MergedProgress>(&key.place(), ANSWER_MAX).await;
    let there = there.inspect_err(|e| tracing::warn!(?key, error = %e, "where its user got to isn't kept with it"));
    let first = there.ok()??.items.into_iter().next()?;
    Some(KeptPlace { user, item: first.item })
}

async fn read_item(f: &Follow, key: &ItemKey) -> Result<FromPlugin<Item>, String> {
    let asked = enc(&format!("{}:{}:{}", key.plugin, key.media_type, key.item_id));
    let page: LibraryPage = f.get_json(&format!("/api/v1/library/page?limit=1&key={asked}"), ANSWER_MAX).await?;
    let row = page.rows.into_iter().next().ok_or_else(|| format!("{} doesn't list {}", f.server, key.item_id))?;
    Ok(row.item)
}

/// `item`'s image and each artwork role into `dir`, each picture once:
/// by what it was. One that can't be fetched is said and left out (a
/// placeholder offline); one inline (`data:`) needs no fetching.
async fn fetch_art(f: &Follow, item: &Item, dir: &Path) -> BTreeMap<String, KeptArt> {
    let wanted = item
        .image
        .iter()
        .map(|url| ("image".to_owned(), url))
        .chain(item.artwork.iter().map(|(role, url)| (role_name(*role), url)))
        .filter(|(_, url)| !url.starts_with("data:"));
    let mut fetched: BTreeMap<&str, KeptArt> = BTreeMap::new();
    let mut art = BTreeMap::new();
    for (name, url) in wanted {
        if let Some(a) = fetched.get(url.as_str()) {
            art.insert(name, a.clone());
            continue;
        }
        match fetch_image(f, url).await {
            Ok((content_type, bytes)) => {
                let file = format!("{name}.{}", extension(&content_type));
                if let Err(e) = write_whole(&dir.join(&file), &bytes).await {
                    tracing::warn!(%url, error = %e, "a kept item's art couldn't be written");
                    continue;
                }
                let a = KeptArt { file, content_type, size: bytes.len() as u64 };
                fetched.insert(url, a.clone());
                art.insert(name, a);
            }
            Err(e) => tracing::warn!(%url, error = %e, "a kept item's art couldn't be fetched: a placeholder offline"),
        }
    }
    art
}

/// The picture at `url`, the server's (a path on it, with the user's
/// headers) or elsewhere's (with none), when it's an image let through.
async fn fetch_image(f: &Follow, url: &str) -> Result<(String, Vec<u8>), String> {
    let r = if url.starts_with('/') && !url.starts_with("//") {
        f.get_file(url).await?
    } else if url.starts_with("https://") || url.starts_with("http://") {
        let r = f.elsewhere(url).send().await.map_err(crate::body::unanswered)?;
        if !r.status().is_success() {
            return Err(crate::body::refusal(r).await.to_string());
        }
        r
    } else {
        return Err("not an address".into());
    };
    let essence = r
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|t| t.split(';').next())
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !IMAGE_TYPES.contains(&essence.as_str()) {
        return Err(format!("not an image let through: {essence:?}"));
    }
    Ok((essence, crate::body::read(r, IMAGE_MAX_BYTES).await?))
}

/// A file name's extension for an image type.
fn extension(content_type: &str) -> &'static str {
    match content_type {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "ico",
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::AssetRole;

    use super::*;

    #[test]
    fn art_is_named_for_its_type() {
        assert_eq!(extension("image/jpeg"), "jpg");
        assert_eq!(extension("image/png"), "png");
        assert_eq!(extension("image/x-icon"), "ico");
    }

    fn asset(id: &str, version: Option<&str>, size: Option<u64>) -> MediaAsset {
        let named = MediaAsset::new(id, AssetRole::Primary, format!("{id}.bin"), "application/octet-stream");
        MediaAsset { version: version.map(str::to_owned), size_bytes: size, ..named }
    }

    fn kept(asset: MediaAsset) -> KeptFile {
        KeptFile { file: asset.filename.clone(), size: 1, asset, from: None, parts: vec![] }
    }

    fn against(was: &[KeptFile], now: &[MediaAsset]) -> ServerCopy {
        super::against(was, &as_kept(now.to_vec(), false))
    }

    #[test]
    fn an_archive_listed_with_what_is_in_it_is_left_out() {
        let inside = |id: &str, of: &str| MediaAsset { inside: Some(of.into()), ..asset(id, None, None) };
        let listed = vec![asset("a", None, None), inside("a:1", "a"), inside("a:2", "a"), asset("b", None, None)];
        let ids: Vec<String> = each_once(listed).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["a:1", "a:2", "b"]);
    }

    #[test]
    fn the_kinds_left_out_are_not_kept_unless_nothing_else_is() {
        let of = |id: &str, kind: &str| MediaAsset { kind: Some(kind.into()), ..asset(id, None, None) };
        let listed = || vec![asset("own", None, None), of("1", "disc"), of("2", "Copy"), of("3", "update")];
        let ids = |listed: Vec<MediaAsset>, out: &[&str]| -> Vec<String> {
            let out: Vec<String> = out.iter().map(|k| (*k).to_owned()).collect();
            left_in(listed, &out).into_iter().map(|a| a.id).collect()
        };
        let default = palantarr_sdk::KeepRules::default().leave_out;
        assert_eq!(left_in(listed(), &default).len(), 3, "by default, all but the other copy");
        assert_eq!(ids(listed(), &["copy"]), ["own", "1", "3"], "in any case");
        assert_eq!(ids(listed(), &["copy", "update"]), ["own", "1"]);
        assert_eq!(ids(listed(), &[]), ["own", "1", "2", "3"]);
        assert_eq!(ids(vec![of("2", "copy")], &["copy"]), ["2"], "never nothing");
    }

    #[test]
    fn a_kept_copy_is_the_servers_only_when_every_version_says_so() {
        let one = |v, size| vec![asset("1", v, size)];
        let was = |v, size| vec![kept(asset("1", v, size))];
        assert_eq!(against(&was(Some("a"), None), &one(Some("a"), None)), ServerCopy::Same);
        assert_eq!(against(&was(Some("a"), None), &one(Some("b"), None)), ServerCopy::Changed);
        assert_eq!(against(&was(None, None), &one(Some("b"), None)), ServerCopy::Unknown, "none kept to compare");
        assert_eq!(against(&was(None, Some(1)), &one(None, Some(1))), ServerCopy::Unknown, "the same size says little");
        assert_eq!(against(&was(None, Some(1)), &one(None, Some(2))), ServerCopy::Changed);
        assert_eq!(against(&was(Some("a"), None), &[]), ServerCopy::Unknown, "nothing listed: not known");
        let two = vec![asset("1", Some("a"), None), asset("2", Some("a"), None)];
        assert_eq!(against(&was(Some("a"), None), &two), ServerCopy::Changed, "a file came");
        assert_eq!(against(&was(Some("a"), None), &[asset("2", Some("a"), None)]), ServerCopy::Changed);
    }
}
