//! What kind of file each of a library's is, as the plugin offering
//! `file.tags` says it, and as a person corrects it. What it said is kept
//! until the file changes; a correction is kept by what's in the file, so it
//! stands before any answer, through scans, renames and another plugin's
//! taking its place. With none to ask, a scan goes on without, and the next
//! asks again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::hash::{Hashes, Stamp, stamp_now, stamp_of, stand};
use crate::{Collection, Keyed, assets, extras::is_extra, path, served, taken};
use chrono::{DateTime, Utc};
use palantarr_probe::Broken;
use palantarr_sdk::runtime::{HostError, PluginError, blocking};
use palantarr_sdk::{AssetRole, BrokerRequest, DispatchMode, DocFilter, DocQuery, FilterOp, Item, NeededCapability};
use palantarr_sdk::{
    FileTag, FileTags, FileTagsRequest, TaggedFile, UntaggedFile,
    file_tag::{FORMAT, READ, parts},
    service::FILE_TAGS,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The screen a person corrects them on: each manager serves it as
/// `file-tags.js`, for its own screen to import (`host.module`).
pub const UI: &str = include_str!("../ui/file-tags.js");
/// How many files are asked about in one call.
pub const FILES_PER_CALL: usize = 50;
/// How sure a person is.
const CORRECTED: u8 = 100;

/// A library's file, as it was last tagged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileRecord {
    /// [`path::id`] of its path.
    pub id: String,
    /// Relative to the library.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<DateTime<Utc>>,
    /// What's in it ([`content_of`]): what a correction is kept by.
    pub content: String,
    /// Its hashes, once a scan read it whole ([`crate::Reader`]): a file no
    /// title is kept for isn't read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hashes: Option<Hashes>,
    /// The tags it went by from where it's kept, when it was asked about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<String>,
    /// What the plugin said it may be; none, none has answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected: Option<TaggedFile>,
    /// The tags it goes by, a person's before any other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Those of them a person gave it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corrected: Vec<String>,
    /// What it opens as beyond what its name says ([`opens_as`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opens_as: Vec<String>,
    /// Whether it was looked at for whether it's whole, as it is now
    /// ([`broken`](crate::broken)).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looked: bool,
    /// Why it can't be whole, if it can't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken: Option<Broken>,
    /// How the artwork sources were asked for a cover of its title, as it
    /// is now ([`coverless`](crate::coverless)), if they were, and those
    /// taken from a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_asked: Option<crate::coverless::Asked>,
}

impl Keyed for FileRecord {
    const COLLECTION: &'static str = "file-tags";
    fn key(&self) -> &str {
        &self.id
    }
}

impl FileRecord {
    /// Whether it's to be asked about: never answered, its bytes not read,
    /// or changed since, it being as `now` and kept as `known` say.
    fn stale(&self, now: Option<Stamp>, known: &[String]) -> bool {
        self.detected.as_ref().is_none_or(|s| s.unread.is_some())
            || !stand(now, self.size_bytes, self.modified)
            || self.known != known
    }

    /// The tag it goes by of `prefix`.
    pub fn tag(&self, prefix: &str) -> Option<&str> {
        self.tags.iter().filter_map(|t| parts(t)).find(|(p, _)| *p == prefix).map(|(_, value)| value)
    }

    /// The tag it goes by of `prefix`, and whether a person said so.
    pub fn said(&self, prefix: &str) -> Option<(&str, bool)> {
        Some((self.tag(prefix)?, self.is_corrected(prefix)))
    }

    /// Whether a person said its tag of `prefix`.
    pub fn is_corrected(&self, prefix: &str) -> bool {
        self.corrected.iter().any(|t| parts(t).is_some_and(|(p, _)| p == prefix))
    }

    /// Whether its tag of `prefix` is a person's word or its own bytes', not
    /// only its name's or its folder's.
    pub fn is_certain(&self, prefix: &str) -> bool {
        let read = |t: &FileTag| {
            t.confidence >= READ && t.parts().is_some_and(|p| Some(p.1) == self.tag(prefix) && p.0 == prefix)
        };
        self.is_corrected(prefix) || self.detected.iter().flat_map(|s| &s.tags).any(read)
    }

    /// It, going by `corrected`'s tags, else by what was said of it.
    fn going_by(mut self, corrected: Option<&Correction>) -> Self {
        let said = corrected
            .map_or_else(|| self.detected.clone(), |c| Some(c.over(self.detected.clone().unwrap_or_default())));
        self.tags = said.iter().flat_map(TaggedFile::sure_tags).map(str::to_owned).collect();
        self.corrected = corrected.map(|c| c.tags.clone()).unwrap_or_default();
        self.opens_as = opens_as(&self.path, &self.tags);
        self
    }
}

/// What a person says a file is, by what's in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Correction {
    /// [`content_of`] it.
    pub id: String,
    /// Each in place of whatever's said of its prefix.
    pub tags: Vec<String>,
    /// When, and of which file, for a person reading them.
    pub at: String,
    pub path: String,
}

impl Keyed for Correction {
    const COLLECTION: &'static str = "file-corrections";
    fn key(&self) -> &str {
        &self.id
    }
}

impl Correction {
    /// `said`, each of its tags of a prefix a person corrected giving way
    /// to theirs.
    fn over(&self, mut said: TaggedFile) -> TaggedFile {
        let prefix = |tag: &str| parts(tag).map(|(p, _)| p.to_owned());
        let theirs: Vec<Option<String>> = self.tags.iter().map(|t| prefix(t)).collect();
        said.tags.retain(|t| !theirs.contains(&prefix(&t.tag)));
        let corrected = self.tags.iter().map(|tag| FileTag {
            tag: tag.clone(),
            confidence: CORRECTED,
            why: "a person said so".into(),
        });
        said.tags.splice(..0, corrected);
        said
    }
}

/// What's in the file at `path`, as an id: its size, and a hash of its start
/// and end ([`palantarr_probe::hash_file`]).
fn content_of(path: &Path) -> std::io::Result<String> {
    Ok(format!("{:x}-{:016x}", std::fs::metadata(path)?.len(), palantarr_probe::hash_file(path)?))
}

/// What the file `name`, going by `tags`, opens as that its name doesn't
/// say: its format's content type, and every other tag as it is, for a
/// viewer that takes it.
fn opens_as(name: &str, tags: &[String]) -> Vec<String> {
    let tags = tags.iter().filter_map(|t| Some((t, parts(t)?)));
    tags.filter_map(|(tag, (prefix, value))| {
        if prefix != FORMAT {
            return Some(tag.clone());
        }
        let (content_type, role) = assets::content_type_for_path(&format!("file.{value}"));
        let news = role == AssetRole::Primary && content_type != assets::content_type_for_path(name).0;
        news.then(|| content_type.to_owned())
    })
    .collect()
}

/// What a manager needs declared to ask.
pub fn file_tags_need() -> NeededCapability {
    NeededCapability::new(FILE_TAGS)
        .mode(DispatchMode::One)
        .reason("What kind of file each one is, where its name or folder doesn't say")
}

/// A file to ask about.
struct Asked {
    /// Relative to the library.
    path: String,
    known: Vec<String>,
    stamp: Option<Stamp>,
    /// What's kept of it, if anything.
    kept: Option<FileRecord>,
}

/// Tags each of `files` of the library at `root` (relative to it, with the
/// tags it goes by from where it's kept): those new, changed or unanswered
/// before asked about, [`FILES_PER_CALL`] at a time, and what's kept of
/// those gone forgotten. What fails is one of `failures`; the files it
/// failed for are asked about again next time.
pub async fn tag_library(
    root: &Path,
    files: Vec<(String, Vec<String>)>,
    failures: &mut Vec<String>,
) -> Result<(), PluginError> {
    record_library(root, files, Some(failures)).await
}

/// Keeps a record of each of `files` of the library at `root` (relative to
/// it) as [`tag_library`] does, with nobody asked what they are: for a
/// manager whose files are what they're named.
pub async fn keep_library(root: &Path, files: Vec<String>) -> Result<(), PluginError> {
    record_library(root, files.into_iter().map(|f| (f, vec![])).collect(), None).await
}

/// [`tag_library`], asking only where there are `failures` to add to.
async fn record_library(
    root: &Path,
    files: Vec<(String, Vec<String>)>,
    mut failures: Option<&mut Vec<String>>,
) -> Result<(), PluginError> {
    let records = Collection::<FileRecord>::default();
    let mut kept: HashMap<String, FileRecord> =
        records.list().await?.into_iter().map(|r| (r.path.clone(), r)).collect();
    let mut stale: Vec<Asked> = vec![];
    let at = root.to_owned();
    let stamped =
        blocking(move || files.into_iter().map(|(f, known)| (stamp_now(&at.join(&f)), f, known)).collect::<Vec<_>>())
            .await
            .map_err(PluginError::upstream)?;
    let paths: Vec<String> = stamped.iter().map(|(_, path, _)| path.clone()).collect();
    for (stamp, path, known) in stamped {
        let had = kept.remove(&path);
        if had.as_ref().is_none_or(|r| r.stale(stamp, &known)) {
            stale.push(Asked { path, known, stamp, kept: had });
        }
    }
    let mut left = vec![];
    for gone in kept.into_values() {
        records.delete(&gone.id).await?;
        left.extend(gone.cover_asked.into_iter().flat_map(|a| a.taken));
    }
    let all = stale.len();
    for (n, batch) in stale.chunks(FILES_PER_CALL).enumerate() {
        tracing::info!(done = n * FILES_PER_CALL, of = all, "tagging files");
        let said = match failures.as_deref_mut() {
            Some(failures) => ask(root, batch.iter().map(|a| (a.path.as_str(), a.known.as_slice())), failures).await,
            None => None,
        };
        // Nobody to ask, or a call that failed: not once a batch.
        failures = failures.filter(|_| said.is_some());
        for a in batch {
            keep_said(&records, root, a, said.as_ref().and_then(|s| s.get(a.path.as_str()))).await?;
        }
    }
    taken::handed_on(left, &paths).await
}

/// Keeps what was `said` of `a`, if anything was. A file that can't be read
/// now is left for the next scan.
async fn keep_said(
    records: &Collection<FileRecord>,
    root: &Path,
    a: &Asked,
    said: Option<&TaggedFile>,
) -> Result<(), PluginError> {
    let changed = a.kept.as_ref().is_none_or(|r| !stand(a.stamp, r.size_bytes, r.modified));
    let (content, hashes) = match a.kept.as_ref().filter(|_| !changed) {
        Some(r) => (r.content.clone(), r.hashes.clone()),
        None => match hashed(&root.join(&a.path)).await {
            Ok(content) => (content, None),
            Err(e) => {
                // The scan's own to say, if it needs to read it.
                tracing::warn!(file = a.path, error = %e, "not tagged");
                return Ok(());
            }
        },
    };
    // What was said before stands while the file does.
    let before = a.kept.as_ref().filter(|_| !changed).and_then(|r| r.detected.clone());
    // Known as it was until it's answered with what's known now.
    let known = match (said, &a.kept) {
        (None, Some(r)) => r.known.clone(),
        _ => a.known.clone(),
    };
    let looked = a.kept.as_ref().filter(|r| !changed && r.looked);
    let record = FileRecord {
        looked: looked.is_some(),
        broken: looked.and_then(|r| r.broken),
        cover_asked: a.kept.as_ref().and_then(|r| r.cover_asked.clone()).and_then(|c| c.of_file(changed)),
        id: path::id(&a.path),
        path: a.path.clone(),
        size_bytes: a.stamp.map(|(size, _)| size),
        modified: a.stamp.map(|(_, modified)| modified),
        content,
        hashes,
        known,
        detected: said.cloned().or(before),
        ..Default::default()
    };
    let _held = records.held(&record.id).await?;
    let corrected = Collection::<Correction>::default().get(&record.content).await?;
    let record = record.going_by(corrected.as_ref());
    if a.kept.as_ref() != Some(&record) {
        records.put(&record).await?;
    }
    Ok(())
}

/// [`content_of`], on a blocking thread.
pub(crate) async fn hashed(path: &Path) -> std::io::Result<String> {
    let path = path.to_owned();
    blocking(move || content_of(&path)).await?
}

/// What each of `files`, in the folder `root`, is said to be, by its path as
/// given. None when there's none to ask, or the call failed, which is one
/// of `failures`.
async fn ask<'a>(
    root: &Path,
    files: impl Iterator<Item = (&'a str, &'a [String])>,
    failures: &mut Vec<String>,
) -> Option<HashMap<String, TaggedFile>> {
    let file = |(path, known): (&str, &[String])| UntaggedFile {
        key: path.to_owned(),
        name: path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned(),
        path: Some(root.join(path).to_string_lossy().into_owned()),
        known: known.to_vec(),
    };
    let asked = FileTagsRequest { files: files.map(file).collect() };
    let resp = match served().ok()?.call_capability(&BrokerRequest::new(FILE_TAGS).payload(json!(asked))).await {
        Ok(resp) => resp,
        // Not approved to ask: as none to.
        Err(HostError::PermissionDenied { .. }) => return None,
        Err(e) => {
            failures.push(format!("{FILE_TAGS}: {e}"));
            return None;
        }
    };
    failures.extend(resp.failures.iter().map(ToString::to_string));
    let answer = resp.answers.into_iter().next()?;
    match serde_json::from_value::<FileTags>(answer.payload) {
        Ok(tags) => Some(tags.files.into_iter().map(|f| (f.key.clone(), f)).collect()),
        Err(e) => {
            failures.push(format!("{}: unreadable answer to {FILE_TAGS}: {e}", answer.plugin));
            None
        }
    }
}

/// What the file at `path`, one not in the library (a download), is: as a
/// person corrected one with its bytes, else as it's said to be. Nothing of
/// it when there's none to say. It isn't kept.
pub async fn tagged(path: &Path) -> Result<FileRecord, PluginError> {
    let name = path.to_string_lossy().into_owned();
    let said = asked_apart(&[name.as_str()]).await.remove(&name);
    let content = hashed(path).await.map_err(PluginError::upstream)?;
    let corrected = Collection::<Correction>::default().get(&content).await?;
    Ok(FileRecord { path: name, content, detected: said, ..Default::default() }.going_by(corrected.as_ref()))
}

/// The format of each of `paths`, in their order: as it's said to be, else
/// as its name says; none when neither does.
pub async fn formats(paths: &[PathBuf]) -> Vec<Option<String>> {
    let names: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let said = asked_apart(&names.iter().map(String::as_str).collect::<Vec<_>>()).await;
    let named = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).filter(|e| !e.is_empty());
    let format = |name: &String| said.get(name)?.sure(FORMAT).map(str::to_owned);
    paths.iter().zip(&names).map(|(p, name)| format(name).or_else(|| named(p))).collect()
}

/// What each of the files `names`, whole paths, is said to be; what fails is
/// logged, and nothing said of it.
async fn asked_apart(names: &[&str]) -> HashMap<String, TaggedFile> {
    let (mut said, mut failures) = (HashMap::new(), vec![]);
    for batch in names.chunks(FILES_PER_CALL) {
        let files = batch.iter().map(|name| (*name, [].as_slice()));
        let Some(answer) = ask(Path::new(""), files, &mut failures).await else { break };
        said.extend(answer);
    }
    for why in failures {
        tracing::warn!(why, "files not tagged");
    }
    said
}

/// Keeps the `hashes` read of the library's file at `path` when it was as
/// `stamp` says, if that's how it's kept.
pub(crate) async fn keep_hashes(path: &str, stamp: Option<Stamp>, hashes: &Hashes) -> Result<(), PluginError> {
    let records = Collection::<FileRecord>::default();
    let _held = records.held(&path::id(path)).await?;
    match record(path).await? {
        Some(r) if stand(stamp, r.size_bytes, r.modified) => {
            records.put(&FileRecord { hashes: Some(hashes.clone()), ..r }).await
        }
        _ => Ok(()),
    }
}

/// What's kept of the library's file at `path`.
pub async fn record(path: &str) -> Result<Option<FileRecord>, PluginError> {
    Collection::<FileRecord>::default().get(&path::id(path)).await
}

/// What's kept of each of the library's files, by its path there.
pub async fn library_tags() -> Result<HashMap<String, FileRecord>, PluginError> {
    let kept = Collection::<FileRecord>::default().list().await?;
    Ok(kept.into_iter().map(|r| (r.path.clone(), r)).collect())
}

/// Gives each of `items` what its files open as that their names don't say:
/// one whose content is another type than its name's opens as that instead.
pub async fn overlay<'a>(items: impl IntoIterator<Item = &'a mut Item>) -> Result<(), PluginError> {
    let items: Vec<&mut Item> = items.into_iter().collect();
    if items.iter().all(|i| i.files.is_empty()) {
        return Ok(());
    }
    let mut asked = DocQuery::default().and(DocFilter::new("opens_as", FilterOp::Ne, Value::Null));
    if let [one] = &items[..] {
        let ids: Vec<String> = one.files.iter().map(|f| path::id(&f.name)).collect();
        asked = asked.and(DocFilter::one_of("id", ids));
    }
    let kept: HashMap<String, FileRecord> =
        Collection::<FileRecord>::default().query(&asked).await?.into_iter().map(|r| (r.path.clone(), r)).collect();
    for item in items {
        let named = |f: &str| assets::content_type_for_path(f).0;
        for r in item.files.iter().filter(|f| !is_extra(f)).filter_map(|f| kept.get(&f.name)) {
            let retyped = r.opens_as.iter().any(|t| parts(t).is_none());
            let others =
                item.files.iter().any(|f| !is_extra(f) && f.name != r.path && named(&f.name) == named(&r.path));
            if retyped && !others {
                item.asset_types.retain(|t| t != named(&r.path));
            }
            for t in &r.opens_as {
                if !item.asset_types.contains(t) {
                    item.asset_types.push(t.clone());
                }
            }
        }
    }
    Ok(())
}

/// The content type of each of `files` of the library whose content is
/// another than its name says, by its path there.
pub async fn content_types(files: impl Iterator<Item = &str>) -> Result<HashMap<String, String>, PluginError> {
    let asked = DocQuery::default()
        .and(DocFilter::new("opens_as", FilterOp::Ne, Value::Null))
        .and(DocFilter::one_of("id", files.map(path::id).collect::<Vec<_>>()));
    let kept = Collection::<FileRecord>::default().query(&asked).await?;
    Ok(kept.into_iter().filter_map(|r| Some((r.path, r.opens_as.into_iter().find(|t| parts(t).is_none())?))).collect())
}

/// `GET file-tags`: each of `files` of the library, with the tags it goes
/// by, what it was said to be and why, what a person corrected, and why it
/// can't be whole.
pub async fn files_answer(files: &[String]) -> Result<Value, PluginError> {
    let ids: Vec<String> = files.iter().map(|f| path::id(f)).collect();
    let kept =
        Collection::<FileRecord>::default().query(&DocQuery::default().and(DocFilter::one_of("id", ids))).await?;
    let mut said = vec![];
    for name in files {
        let record = kept.iter().find(|r| r.path == *name);
        let detected = record.and_then(|r| r.detected.as_ref());
        said.push(json!({
            "path": name,
            "tags": record.map(|r| r.tags.as_slice()).unwrap_or_default(),
            "detected": detected.map(|s| s.tags.as_slice()).unwrap_or_default(),
            "unread": detected.and_then(|s| s.unread.as_deref()),
            "asked": detected.is_some(),
            "corrected": record.map(|r| r.corrected.as_slice()).unwrap_or_default(),
            "broken": record.and_then(|r| r.broken).map(Broken::why),
        }));
    }
    Ok(json!({ "files": said }))
}

/// `POST file-tags`: a person's word on one of a title's files.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Corrected {
    /// The title it's a file of.
    pub id: String,
    /// Relative to the library.
    pub path: String,
    /// What it is; none, what it's said to be stands again.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Keeps `asked`, whose file is one of the library's at `root` (its caller's
/// to check): the tags the file goes by now. Every file with the same bytes
/// goes by them too.
pub async fn correct(root: &Path, asked: &Corrected) -> Result<Vec<String>, PluginError> {
    let mut tags: BTreeMap<&str, &str> = BTreeMap::new();
    for tag in &asked.tags {
        let (prefix, _) = parts(tag.trim())
            .ok_or_else(|| PluginError::BadRequest(format!("{tag:?} isn't a tag: a prefix, a colon and a value")))?;
        if tags.insert(prefix, tag.trim()).is_some() {
            return Err(PluginError::BadRequest(format!("two tags of {prefix}: a file goes by one")));
        }
    }
    let at = root.join(&asked.path);
    let content = hashed(&at).await.map_err(|e| PluginError::Upstream(format!("{}: {e}", asked.path)))?;
    let corrections = Collection::<Correction>::default();
    let correction = Correction {
        id: content.clone(),
        tags: tags.into_values().map(str::to_owned).collect(),
        at: Utc::now().to_rfc3339(),
        path: asked.path.clone(),
    };
    let correction = Some(correction).filter(|c| !c.tags.is_empty());
    match &correction {
        Some(c) => corrections.put(c).await?,
        None => {
            corrections.delete(&content).await?;
        }
    }
    let records = Collection::<FileRecord>::default();
    let mut same = records.query(&DocQuery::default().and(DocFilter::eq("content", content.as_str()))).await?;
    if !same.iter().any(|r| r.path == asked.path) {
        // Not scanned yet: kept as unanswered, so the next scan asks.
        let stamp = stamp_of(&at).await;
        same.push(FileRecord {
            id: path::id(&asked.path),
            path: asked.path.clone(),
            size_bytes: stamp.map(|(size, _)| size),
            modified: stamp.map(|(_, modified)| modified),
            content,
            ..Default::default()
        });
    }
    let mut now = vec![];
    for r in same {
        let _held = records.held(&r.id).await?;
        let r = r.going_by(correction.as_ref());
        records.put(&r).await?;
        if r.path == asked.path {
            now = r.tags;
        }
    }
    Ok(now)
}
