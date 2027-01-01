//! palantarr-plugin-palantarr-fingerprinter: what kind of file each one is
//! (`file.tags`), for any media type: its format, and the platform a game
//! is for. By its header, then where it's kept, then its extension
//! ([`judge`]); each tag with how sure it is and why. It keeps nothing:
//! who asks keeps the answer, and a person's correction before it.

mod cartridge;
mod chd;
mod disc;
mod header;
pub mod judge;
mod sheet;
mod source;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Doc, Manifest, OfferedCapability, PluginCheck, Setting, SettingKind,
    answering::{self, Patience},
    runtime::{self, Plugin, PluginError},
    uses::Use,
};
use palantarr_sdk::{FileTags, FileTagsRequest, TaggedFile, UntaggedFile, service::FILE_TAGS};
use serde_json::Value;
use source::Source;

pub const ID: &str = "palantarr-fingerprinter";
const DEFAULT_MEDIA_ROOT: &str = "/media";
/// The most files a call may ask about.
pub const FILES_MAX: usize = 500;

/// Its answer about `asked`: read only inside `root`; a file elsewhere, or
/// that can't be read, by its name and folder, saying so.
pub fn tag_file(root: &Path, asked: &UntaggedFile) -> TaggedFile {
    let (header, unread) = match &asked.path {
        None => (None, Some("no path to it was given".to_owned())),
        Some(path) => match read(root, &palantarr_sdk::local_path(path)) {
            Ok(header) => (header, None),
            Err(why) => (None, Some(why)),
        },
    };
    let place = asked.path.as_deref().unwrap_or(&asked.name);
    let folders: Vec<String> = place.rsplit(['/', '\\']).skip(1).map(str::to_owned).collect();
    let tags = judge::tags(&asked.name, &folders, &asked.known, header.as_ref());
    TaggedFile { key: asked.key.clone(), tags, unread }
}

/// What the file at `path` says of itself, if it's inside `root`; or why it
/// can't be read.
fn read(root: &Path, path: &Path) -> Result<Option<header::Header>, String> {
    let failed = |e: std::io::Error| format!("it can't be read: {e}");
    let root = root.canonicalize().map_err(|e| format!("the media folder can't be read: {e}"))?;
    let real = path.canonicalize().map_err(failed)?;
    if !real.starts_with(&root) {
        return Err("it's outside the media folder".into());
    }
    let file = std::fs::File::open(&real).map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        return Err("it's no file".into());
    }
    let mut src = Source::new(file).map_err(failed)?;
    header::read(&mut src, path).map_err(failed)
}

/// What kind of file each one is, as a plugin.
#[derive(Clone, Copy, Default)]
pub struct Fingerprinter;

fn media_root() -> PathBuf {
    palantarr_sdk::local_path(runtime::settings().text("mediaRoot").unwrap_or(DEFAULT_MEDIA_ROOT))
}

impl Fingerprinter {
    /// `file.tags`'s answer to `asked`, each file read on a blocking
    /// thread; or that `root` stopped answering.
    pub async fn tagged(&self, root: PathBuf, asked: FileTagsRequest) -> Result<FileTags, PluginError> {
        if asked.files.len() > FILES_MAX {
            return Err(PluginError::BadRequest(format!("{} files: up to {FILES_MAX} a call", asked.files.len())));
        }
        let at = root.clone();
        let read =
            runtime::blocking(move || FileTags { files: asked.files.iter().map(|f| tag_file(&at, f)).collect() });
        let read = Patience::default().with(&root, read).await.map_err(PluginError::upstream)?;
        read.map_err(PluginError::upstream)
    }
}

#[async_trait]
impl Plugin for Fingerprinter {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_volume: true,
            uses: vec![Use::Tools],
            id: ID.into(),
            name: "Palantarr Fingerprinter".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(FILE_TAGS)],
            settings: vec![
                Setting::new("mediaRoot", "Media folder", SettingKind::Directory)
                    .default_value(DEFAULT_MEDIA_ROOT)
                    .describe("Files are read only inside it: every library's and download's folder. It writes none."),
            ],
            checks: vec![PluginCheck { id: "storage".into(), label: "Media folder readable".into() }],
            docs: vec![
                Doc::operating("Fingerprinter", "Says what kind of file each one is, by what's in it."),
                Doc::administering("Fingerprinter", "Tags files by header, folder and extension, for other plugins."),
            ],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        if id != "storage" {
            return Err(PluginError::Unsupported);
        }
        let root = media_root();
        let at = root.clone();
        let look = move || match std::fs::read_dir(&at) {
            Ok(_) => CheckOutcome::ok(format!("{} is readable", palantarr_sdk::host_path(&at))),
            Err(e) => CheckOutcome::failed(format!("{} can't be read: {e}", palantarr_sdk::host_path(&at))),
        };
        Ok(answering::checked(&root, look).await)
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        if capability != FILE_TAGS {
            return Err(PluginError::Unsupported);
        }
        let asked =
            serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(format!("{FILE_TAGS}: {e}")))?;
        serde_json::to_value(self.tagged(media_root(), asked).await?).map_err(PluginError::upstream)
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Fingerprinter, Fingerprinter);
