//! palantarr-plugin-emulatorjs-integration: framed in-browser retro game emulator.
//!
//! Contributes a `Launch` Component viewer (`<palantarr-emulator>`) backed by
//! self-hosted EmulatorJS assets (bundled in the plugin's image, and in its
//! module, which a device runs with its server out of reach) and the cores
//! the server fetches for it ([`cores`]), so the browser calls no CDN,
//! streaming ROMs via short-lived `host.assetGrantUrl(...)` and keeping each
//! user's in-game saves, save-state slots and settings in their own store.

pub mod cores;
pub mod files;
pub mod firmware;
mod games;
mod own;
mod parts;

use std::{
    borrow::Cow,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use async_trait::async_trait;
use chrono::{NaiveDateTime, SecondsFormat, Utc};
use palantarr_sdk::{
    AppRequest, CONFLICT_INFIX, CheckOutcome, Doc, JobOutcome, Manifest, OnConflict, PluginCheck, ScheduledJob,
    UserCollection, UserFile, ViewedItem, Viewer, ViewerInput, ViewerNeeds, ViewerOpen, ViewerVerb, conflict_key,
    one_user::For,
    runtime::{Expect, Plugin, PluginError, PluginStore, UiFile, caller, host, settings},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ID: &str = "emulatorjs-integration";
const DEFAULT_DATA_DIR: &str = "/usr/share/palantarr/emulatorjs/data";

/// What the emulator keeps for each user, a collection each, in their own
/// store: its path in the app, and the most one document of it may hold
/// (its JSON, as kept), never more than the store's largest. Each follows
/// the user between devices, keeping both copies on a conflict (the
/// manifest's `user_collections`): the device's beside the server's, listed
/// for the user to keep or delete.
struct Kept {
    collection: &'static str,
    /// What the user calls it.
    label: &'static str,
    cap: usize,
    /// Whether a write over one the browser hasn't seen keeps both, else
    /// the last written stands.
    both: bool,
    /// Whether its documents name their bytes as a file kept beside the
    /// store ([`parts`]), a state being larger than a document may be.
    files: bool,
}

/// A game's in-game save (the core's save file), one a game.
const SRAM: Kept = Kept { collection: "sram", label: "Saves", cap: 512 * 1024, both: true, files: false };

const KEPT: [Kept; 3] = [
    SRAM,
    // Save states, one a game and slot (`{game}:{slot}`), each a file's.
    Kept { collection: "saves", label: "Save states", cap: palantarr_sdk::DOC_MAX_BYTES, both: true, files: true },
    // EmulatorJS's settings (its localStorage), one a user. Two windows
    // open are no reason to ask which volume to keep: the last stands.
    Kept { collection: "settings", label: "The emulator's settings", cap: 512 * 1024, both: false, files: false },
];

// `FILES`: EmulatorJS's, each by its path under `data/`, in the module
// alone (build.rs); the image has them on disk.
include!(concat!(env!("OUT_DIR"), "/files.rs"));

const EMULATOR_JS: &str = include_str!("../ui/emulator.js");
const START_JS: &str = include_str!("../ui/start.js");
const KEEP_JS: &str = include_str!("../ui/keep.js");
const ROM_JS: &str = include_str!("../ui/rom.js");
const DISC_JS: &str = include_str!("../ui/disc.js");
const CORES_JS: &str = include_str!("../ui/cores.js");
const FIRMWARE_JS: &str = include_str!("../ui/firmware.js");
const EXTRACTZIP_GLUE_JS: &str = include_str!("../ui/extractzip-glue.js");
const DOC_OPERATING: &str = include_str!("../docs/operating.md");
const DOC_README: &str = include_str!("../docs/README.md");

/// The ZIP worker EmulatorJS loads by URL, a classic script: the shared ZIP
/// reader, then the glue speaking EmulatorJS's worker protocol.
static EXTRACTZIP_JS: LazyLock<String> =
    LazyLock::new(|| format!("{}\n{EXTRACTZIP_GLUE_JS}", palantarr_zip_js::classic()));

/// What a kept document's `file` is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum FileOf {
    /// A state's bytes, kept beside the store: the field the store looks at.
    Bytes(UserFile),
    /// An in-game save's ROM, by its file name, which the save's own is made
    /// of ([`files`]).
    Rom(String),
}

/// A kept document: its data (base64 bytes, or EmulatorJS's settings), or
/// its file, and the game's title, to list it by.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptDoc {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    data: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<FileOf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// The library's folder an in-game save's ROM is in ([`files`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    /// Which run of saves it's of: one browser's, since it last read the
    /// document. Its next save goes over its last, whatever it knows of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writer: Option<String>,
}

impl KeptDoc {
    /// Whether `next` goes on from this one: the same run of saves.
    fn goes_on_in(&self, next: &KeptDoc) -> bool {
        next.writer.is_some() && self.writer == next.writer
    }

    /// The file its bytes are, a state's.
    fn bytes_file(&self) -> Option<&UserFile> {
        match &self.file {
            Some(FileOf::Bytes(file)) => Some(file),
            _ => None,
        }
    }

    /// Its ROM's file name, where it says.
    fn rom(&self) -> Option<&str> {
        match &self.file {
            Some(FileOf::Rom(name)) => Some(name),
            _ => None,
        }
    }

    /// Whether what it keeps is what `other` does.
    fn holds_as(&self, other: &KeptDoc) -> bool {
        self.data == other.data && self.bytes_file() == other.bytes_file()
    }

    /// The size of what it keeps: its file's, else its data's, as kept.
    fn bytes(&self) -> u64 {
        self.bytes_file().map_or_else(|| kept_bytes(&self.data) as u64, |f| f.size)
    }
}

/// A write's body: the document, and the version of the one there as the
/// browser last read or wrote it (0: none).
#[derive(Deserialize)]
struct Write {
    #[serde(flatten)]
    doc: KeptDoc,
    #[serde(default)]
    version: i64,
}

/// How often a write is tried again when another gets in between.
const WRITE_TRIES: usize = 5;

/// The format of a copy's write time in its key (`palantarr_sdk::conflict_key`).
const CONFLICT_TIME: &str = "%Y%m%dT%H%M%S%.3fZ";

/// A key, or a copy the sync kept beside one (`<key>#conflict-<time>`).
fn sanitize_key(raw: &str) -> Result<String, PluginError> {
    let trimmed = raw.trim();
    let document = match trimmed.split_once(CONFLICT_INFIX) {
        None => trimmed,
        Some((of, _)) if conflict_of(trimmed).is_some() => of,
        Some(_) => return Err(PluginError::BadRequest("invalid key".into())),
    };
    if document.is_empty()
        || document.len() > 200
        || !document.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        || document.contains("..")
    {
        return Err(PluginError::BadRequest("invalid key".into()));
    }
    Ok(trimmed.to_owned())
}

/// A second copy, another device's or browser's, kept beside the document on
/// a conflict: the key it's a copy of, and when it was written there
/// (RFC 3339, UTC).
fn conflict_of(key: &str) -> Option<(&str, String)> {
    let (of, at) = key.split_once(CONFLICT_INFIX)?;
    let at = NaiveDateTime::parse_from_str(at, CONFLICT_TIME).ok()?;
    Some((of, at.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)))
}

fn data_dir() -> PathBuf {
    std::env::var("PALANTARR_EMULATORJS_DATA_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR))
}

fn data_content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("js" | "mjs") => "text/javascript",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

fn read_data_file(base: &Path, rel: &str) -> Option<UiFile> {
    let rel_path = Path::new(rel);
    if rel.is_empty()
        || rel_path.is_absolute()
        || rel_path.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return None;
    }
    UiFile::file(&base.join(rel_path), data_content_type(rel)).ok()
}

/// EmulatorJS's file at `path`, `bytes`.
fn data_type(path: &str, bytes: impl Into<Cow<'static, [u8]>>) -> UiFile {
    UiFile { content_type: data_content_type(path), body: bytes.into(), tag: None }
}

/// One of EmulatorJS's files: the module's own, or the image's.
fn data_file(rel: &str) -> Option<UiFile> {
    let own = FILES.iter().find(|(path, _)| *path == rel);
    own.map(|(path, bytes)| data_type(path, *bytes)).or_else(|| read_data_file(&data_dir(), rel))
}

fn user_store() -> Result<PluginStore, PluginError> {
    host().map(|h| h.user_store()).ok_or_else(|| PluginError::Upstream("plugin host unavailable".into()))
}

/// The size of `value` as kept: its JSON.
fn kept_bytes(value: &impl Serialize) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |v| v.len())
}

/// `GET {collection}?prefix=`: what the user keeps there (under keys
/// starting with `prefix`), by key, title, size and version; a second copy
/// with `conflict: { of, at }`.
async fn list_kept(kept: &Kept, prefix: &str) -> Result<Value, PluginError> {
    let docs = user_store()?.list_all::<KeptDoc>(kept.collection, prefix, None).await.map_err(PluginError::upstream)?;
    let items: Vec<Value> = docs
        .into_iter()
        .map(|d| {
            let mut item = json!({ "key": d.key, "title": d.value.title, "bytes": d.value.bytes(), "version": d.version, "updated_at": d.updated_at });
            if let Some((of, at)) = conflict_of(&d.key) {
                item["conflict"] = json!({ "of": of, "at": at });
            }
            item
        })
        .collect();
    Ok(json!({ "items": items }))
}

async fn get_kept(kept: &Kept, key: &str) -> Result<Value, PluginError> {
    let stored = user_store()?.get::<KeptDoc>(kept.collection, key).await.map_err(PluginError::upstream)?;
    let version = stored.as_ref().map_or(0, |d| d.version);
    let mut answer = json!({ "found": stored.is_some(), "version": version });
    let doc = stored.map(|d| d.value);
    match doc.as_ref().and_then(KeptDoc::bytes_file) {
        Some(file) => answer["file"] = json!(file),
        None => answer["data"] = doc.map_or(Value::Null, |d| d.data),
    }
    Ok(answer)
}

/// `POST {collection}/{key}`: writes it over the version the browser has
/// seen. Over another's it's kept beside it, as a second copy, and the
/// answer names it (`copy`).
async fn put_kept(kept: &Kept, key: &str, body: Option<Value>) -> Result<Value, PluginError> {
    if conflict_of(key).is_some() {
        return Err(PluginError::BadRequest("a second copy is kept or deleted, not written".into()));
    }
    let body = body.ok_or_else(|| PluginError::BadRequest("a body is required".into()))?;
    let Write { doc, version } =
        serde_json::from_value(body).map_err(|e| PluginError::BadRequest(format!("invalid body: {e}")))?;
    if doc.bytes_file().is_some() != kept.files || doc.data.is_null() != kept.files {
        let what = if kept.files { "file, its bytes sent first" } else { "data" };
        return Err(PluginError::BadRequest(format!("{} is kept by its {what}", kept.collection)));
    }
    if kept_bytes(&doc) > kept.cap {
        let cap = palantarr_sdk::byte_size(kept.cap as u64);
        return Err(PluginError::BadRequest(format!("{} is kept up to {cap} each", kept.collection)));
    }
    let bytes = doc.bytes();
    let saved = |version: i64| Ok(json!({ "saved": true, "bytes": bytes, "version": version }));
    let store = user_store()?;
    let mut expect = match version {
        _ if !kept.both => Expect::Any,
        0 => Expect::Absent,
        v => Expect::Version(v),
    };
    for _ in 0..WRITE_TRIES {
        if let Ok(version) = store.put(kept.collection, key, &doc, expect).await.map_err(PluginError::upstream)? {
            return saved(version);
        }
        let there = store.get::<KeptDoc>(kept.collection, key).await.map_err(PluginError::upstream)?;
        expect = match there {
            // Deleted since: nothing to keep it beside.
            None => Expect::Absent,
            Some(now) if now.value.holds_as(&doc) => return saved(now.version),
            // This browser's own last save, its answer lost.
            Some(now) if now.value.goes_on_in(&doc) => Expect::Version(now.version),
            Some(_) => {
                if let Some(copy) = keep_beside(&store, kept, key, &doc).await? {
                    return Ok(json!({ "saved": true, "bytes": bytes, "copy": copy }));
                }
                expect
            }
        };
    }
    Err(PluginError::Upstream(format!("{key} keeps changing: try again")))
}

/// Keeps `doc` beside the document at `key`, named by when, as a device's
/// copy is by the sync, in place of the last of the same run of saves. The
/// copy's key; none where another took it.
async fn keep_beside(
    store: &PluginStore,
    kept: &Kept,
    key: &str,
    doc: &KeptDoc,
) -> Result<Option<String>, PluginError> {
    let beside = format!("{key}{CONFLICT_INFIX}");
    let copies = store.list_all::<KeptDoc>(kept.collection, &beside, None).await.map_err(PluginError::upstream)?;
    let copy = conflict_key(key, Utc::now());
    if store.put(kept.collection, &copy, doc, Expect::Absent).await.map_err(PluginError::upstream)?.is_err() {
        return Ok(None);
    }
    // Written first: a failure between leaves both.
    for last in copies.iter().filter(|c| c.value.goes_on_in(doc)) {
        delete_from(store, kept, &last.key).await?;
    }
    Ok(Some(copy))
}

async fn delete_kept(kept: &Kept, key: &str) -> Result<Value, PluginError> {
    delete_from(&user_store()?, kept, key).await
}

async fn delete_from(store: &PluginStore, kept: &Kept, key: &str) -> Result<Value, PluginError> {
    let deleted = store
        .delete(kept.collection, key, Expect::Any)
        .await
        .map_err(PluginError::upstream)?
        .map_err(|c| PluginError::Upstream(c.error))?;
    Ok(json!({ "deleted": deleted }))
}

/// `POST {collection}/{copy}/keep`: a second copy becomes the
/// document it's a copy of, and is gone. Written before it's deleted: a
/// failure between leaves both.
async fn keep_copy(kept: &Kept, key: &str) -> Result<Value, PluginError> {
    let (of, _) = conflict_of(key)
        .ok_or_else(|| PluginError::BadRequest("only a second copy is kept over its document".into()))?;
    let store = user_store()?;
    let copy = store
        .get::<Value>(kept.collection, key)
        .await
        .map_err(PluginError::upstream)?
        .ok_or_else(|| PluginError::BadRequest(format!("no copy {key} in {}", kept.collection)))?;
    store
        .put(kept.collection, of, &copy.value, Expect::Any)
        .await
        .map_err(PluginError::upstream)?
        .map_err(|c| PluginError::Upstream(c.error))?;
    delete_kept(kept, key).await?;
    Ok(json!({ "kept": of }))
}

/// The game whose save is read is brought in step with its file first.
async fn opening(key: &str, req: &AppRequest) {
    let said = |of: &str| req.query.get(of).filter(|v| !v.is_empty()).cloned();
    let game = files::Game { key: key.to_owned(), title: said("title"), file: said("file"), folder: said("folder") };
    if let (Some(host), Some(me)) = (host(), caller()) {
        files::opening(&host, host.user_store(), &For::from(&me), &settings(), &game).await;
    }
}

/// `GET {collection}` lists, `GET` / `POST {collection}/{key}` reads and
/// writes one, `POST {collection}/{key}/delete` deletes it, and
/// `POST {collection}/{copy}/keep` keeps a second copy over its document.
/// A state's bytes are `parts`' ([`parts::call`]), a core `cores`'
/// ([`cores::call`]), which file is an item's game `games`'
/// ([`games::call`]) and whether that can be whole ([`games::whole`]), and a console's own files `firmware`'s
/// ([`firmware::call`]).
async fn kept_call(req: AppRequest) -> Result<Value, PluginError> {
    let unknown = || PluginError::BadRequest(format!("unknown path: {}", req.path));
    let (name, rest) = req.path.split_once('/').map_or((req.path.as_str(), None), |(n, r)| (n, Some(r)));
    if let ("parts", Some(sha256)) = (name, rest) {
        return parts::call(&user_store()?, sha256, &req).await;
    }
    if let ("core", Some(path)) = (name, rest) {
        return cores::call(path, &req).await;
    }
    if ("POST", "game") == (req.method.as_str(), req.path.as_str()) {
        return games::call(req.body, &settings()).await;
    }
    if ("POST", "whole") == (req.method.as_str(), req.path.as_str()) {
        return games::whole(req.body);
    }
    if let ("firmware", Some(path)) = (name, rest) {
        return firmware::call(path, &req, &settings()).await;
    }
    let kept = KEPT.iter().find(|k| k.collection == name).ok_or_else(unknown)?;
    match (req.method.as_str(), rest) {
        ("GET", None) => list_kept(kept, req.query.get("prefix").map_or("", String::as_str)).await,
        ("GET", Some(key)) => {
            let key = sanitize_key(key)?;
            if kept.collection == SRAM.collection && conflict_of(&key).is_none() {
                opening(&key, &req).await;
            }
            get_kept(kept, &key).await
        }
        ("POST", Some(rest)) => match rest.rsplit_once('/') {
            Some((key, "delete")) => delete_kept(kept, &sanitize_key(key)?).await,
            Some((key, "keep")) => keep_copy(kept, &sanitize_key(key)?).await,
            Some(_) => Err(unknown()),
            None => put_kept(kept, &sanitize_key(rest)?, req.body.clone()).await,
        },
        _ => Err(unknown()),
    }
}

#[derive(Clone, Default)]
pub struct EmulatorJs;

#[async_trait]
impl Plugin for EmulatorJs {
    fn manifest(&self) -> Manifest {
        let viewer = |id: &str, label: &str, threads: bool| {
            let ui = ViewerOpen::Component { module: "emulator.js".into(), element: "palantarr-emulator".into() };
            // A game: every key and button is its own while it's full.
            let input = ViewerInput::Captured;
            let check = Some(firmware::CHECK.into());
            let fits = games::fits(threads);
            Viewer {
                input,
                threads,
                check,
                fits,
                ..Viewer::new(id, label, ViewerVerb::Launch, games::accepts(threads), ui)
            }
        };
        Manifest {
            id: ID.into(),
            name: "EmulatorJS".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            viewers: vec![
                viewer("play", "EmulatorJS", false),
                viewer("play-threads", "EmulatorJS, for PSP and DOS", true),
            ],
            file_sets: vec![cores::set()],
            docs: vec![
                Doc::operating("EmulatorJS", "Launch retro game ROMs in the browser with per-user saves."),
                Doc::administering("EmulatorJS", "Framed in-browser retro emulator powered by self-hosted EmulatorJS."),
            ],
            // Saves and settings are the user's wherever they play; a game
            // saved on two devices keeps both, for the user to choose.
            user_collections: KEPT
                .iter()
                .map(|k| UserCollection {
                    collection: k.collection.into(),
                    label: k.label.into(),
                    kept: palantarr_sdk::Kept::FollowsUser,
                    on_conflict: OnConflict::KeepBoth,
                    files: k.files,
                    ..Default::default()
                })
                .collect(),
            user_data: true,
            names_users: own::names_users(),
            settings: files::settings().into_iter().chain([firmware::setting()]).collect(),
            checks: vec![
                PluginCheck { id: firmware::CHECK.into(), label: "Console firmware".into() },
                PluginCheck::settings(),
            ],
            jobs: vec![
                ScheduledJob::every("saves", "Save files", 20)
                    .describe("Bring in-game saves in step with their files in the Saves folder."),
            ],
            on_devices: palantarr_sdk::OnDevices::Always,
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "emulator.js" => Some(UiFile::module(EMULATOR_JS)),
            "keep.js" => Some(UiFile::module(KEEP_JS)),
            "rom.js" => Some(UiFile::module(ROM_JS)),
            "disc.js" => Some(UiFile::module(DISC_JS)),
            "start.js" => Some(UiFile::module(START_JS)),
            "cores.js" => Some(UiFile::module(CORES_JS)),
            "firmware.js" => Some(UiFile::module(FIRMWARE_JS)),
            "data/compression/extractzip.js" => Some(UiFile::module(&EXTRACTZIP_JS)),
            _ => path.strip_prefix("data/").and_then(data_file),
        }
    }

    async fn made_ui_file(&self, path: &str) -> Result<Option<UiFile>, PluginError> {
        match path.strip_prefix("data/") {
            Some(core) => cores::served(core).await,
            None => Ok(None),
        }
    }

    async fn made_ui_file_tag(&self, path: &str) -> Result<Option<String>, PluginError> {
        match path.strip_prefix("data/") {
            Some(core) => cores::tag(core).await,
            None => Ok(None),
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        self.check_for(id, &[]).await
    }

    async fn check_for(&self, id: &str, types: &[String]) -> Result<CheckOutcome, PluginError> {
        match id {
            firmware::CHECK => Ok(firmware::check(types, &settings()).await),
            PluginCheck::SETTINGS => Ok(files::known(&settings())),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn viewer_needs(&self, _viewer: &str, item: ViewedItem) -> Result<ViewerNeeds, PluginError> {
        Ok(games::needs(&item))
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "operating.md" => Some(UiFile::markdown(DOC_OPERATING)),
            "README.md" => Some(UiFile::markdown(DOC_README)),
            _ => None,
        }
    }

    async fn app(&self, req: AppRequest) -> Result<Value, PluginError> {
        caller().ok_or_else(|| PluginError::Forbidden("sign in to use emulator saves".into()))?;
        kept_call(req).await
    }

    async fn take_user_data(&self) -> Result<palantarr_sdk::UserData, PluginError> {
        own::take(&user_store()?).await
    }

    async fn bring_user_doc(&self, doc: palantarr_sdk::BringDoc) -> Result<palantarr_sdk::BroughtDoc, PluginError> {
        own::fit(doc)
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        match (id, host()) {
            ("saves", Some(host)) => files::job(&host, &settings(), files::SETTLE).await,
            _ => Err(PluginError::Unsupported),
        }
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(EmulatorJs, EmulatorJs);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_launch_viewer_and_serves_ui_and_docs() {
        let plugin = EmulatorJs;
        let m = plugin.manifest();
        assert_eq!(m.id, ID);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(m.viewers.iter().map(|v| v.threads).collect::<Vec<_>>(), [false, true]);
        for v in &m.viewers {
            assert_eq!((v.verb, v.input), (ViewerVerb::Launch, ViewerInput::Captured), "a game takes the keys and pad");
        }
        for opened in ["platform:gbc", "platform:ps1", "platform:nds", "application/x-gameboy-color-rom"] {
            assert!(m.viewers[0].accepts.iter().any(|a| a == opened), "{opened}");
        }
        assert!(m.file_sets[0].files.len() > 100, "its cores");
        assert!(plugin.ui_file("emulator.js").is_some());
        assert!(plugin.ui_file("rom.js").is_some());
        assert!(plugin.ui_file("disc.js").is_some());
        assert!(plugin.ui_file("keep.js").is_some());
        assert!(plugin.doc_file("operating.md").is_some());
        assert!(plugin.doc_file("README.md").is_some());
    }

    #[test]
    fn the_zip_worker_is_the_shared_reader_then_the_glue() {
        let served = EmulatorJs.ui_file("data/compression/extractzip.js").map(|f| f.body.into_owned()).unwrap();
        let served = String::from_utf8(served).unwrap();
        assert_eq!(served, format!("{}\n{EXTRACTZIP_GLUE_JS}", palantarr_zip_js::classic()));
        assert!(!served.lines().any(|l| l.trim_start().starts_with("export") || l.trim_start().starts_with("import ")));
        assert!(served.contains("\nfunction openZip(bytes) {"), "the glue's openZip is the shared one");
    }

    #[test]
    fn key_validation() {
        assert_eq!(sanitize_key("palantarr-games:ucity:2").unwrap(), "palantarr-games:ucity:2");
        assert!(sanitize_key("../escape").is_err());
        assert!(sanitize_key("a/b").is_err());
        assert!(sanitize_key("").is_err());
        // A second copy, as the sync names it; nothing else after `#`.
        assert_eq!(
            sanitize_key("games:g1:2#conflict-20261214T101112.345Z").unwrap(),
            "games:g1:2#conflict-20261214T101112.345Z"
        );
        assert!(sanitize_key("games:g1#conflict-yesterday").is_err());
        assert!(sanitize_key("games:g1#other").is_err());
        assert!(sanitize_key("a/b#conflict-20261214T101112.345Z").is_err());
    }

    #[test]
    fn a_copy_names_its_document_and_when_it_was_written() {
        assert_eq!(
            conflict_of("games:g1#conflict-20261214T101112.345Z"),
            Some(("games:g1", "2026-12-14T10:11:12.345Z".to_owned()))
        );
        assert_eq!(conflict_of("games:g1"), None);
    }

    #[test]
    fn what_is_kept_follows_the_user_and_keeps_both_on_a_conflict() {
        let m = EmulatorJs.manifest();
        assert_eq!(m.user_collections.len(), KEPT.len());
        for kept in &KEPT {
            assert!(m.user_collections.iter().any(|c| c.collection == kept.collection), "{} declared", kept.collection);
            let declared = m.user_collection(kept.collection);
            assert!(declared.follows_user(), "{}", kept.collection);
            assert_eq!(declared.rule(), OnConflict::KeepBoth, "{}", kept.collection);
        }
    }

    #[test]
    fn data_file_reader_serves_assets_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("palantarr-ejs-data-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("cores"));
        std::fs::write(dir.join("emulator.min.js"), b"console.log(1);").unwrap();
        std::fs::write(dir.join("cores").join("gambatte-wasm.data"), b"DATA").unwrap();

        let js = read_data_file(&dir, "emulator.min.js").unwrap();
        assert_eq!(js.content_type, "text/javascript");
        assert_eq!(js.body.as_ref(), b"console.log(1);");

        let core = read_data_file(&dir, "cores/gambatte-wasm.data").unwrap();
        assert_eq!(core.content_type, "application/octet-stream");
        assert_eq!(core.body.as_ref(), b"DATA");

        assert!(read_data_file(&dir, "../secret").is_none());
        assert!(read_data_file(&dir, "/etc/passwd").is_none());
        assert!(read_data_file(&dir, "").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_kept_is_in_collections_the_store_takes() {
        for kept in &KEPT {
            assert!(palantarr_sdk::store_query::collection_ok(kept.collection), "{}", kept.collection);
        }
    }

    #[test]
    fn each_cap_fits_the_stores_document() {
        for kept in &KEPT {
            assert!(kept.cap <= palantarr_sdk::DOC_MAX_BYTES, "{} is kept up to {}", kept.collection, kept.cap);
        }
    }

    #[tokio::test]
    async fn app_refuses_unauthenticated_calls() {
        let req = AppRequest { method: "GET".into(), path: "saves/g1:1".into(), query: Default::default(), body: None };
        let err = EmulatorJs.app(req).await.unwrap_err();
        assert!(matches!(err, PluginError::Forbidden(_)));
    }

    #[tokio::test]
    async fn a_kept_write_needs_its_data_and_a_known_collection() {
        let saves = &KEPT[1];
        assert!(matches!(put_kept(saves, "g1:1", None).await, Err(PluginError::BadRequest(_))));
        assert!(matches!(put_kept(saves, "g1:1", Some(json!({ "wrong": 1 }))).await, Err(PluginError::BadRequest(_))));
        let req =
            AppRequest { method: "GET".into(), path: "elsewhere/g1".into(), query: Default::default(), body: None };
        assert!(matches!(kept_call(req).await, Err(PluginError::BadRequest(_))));
    }
}
