//! Client media downloads: an item's downloadable files and sidecars.

use serde::{Deserialize, Serialize};

/// Role of a downloadable file belonging to an item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AssetRole {
    /// Primary media file (movie, episode, audiobook track, comic/book archive).
    Primary,
    /// External subtitle track (`.srt`, `.ass`, `.vtt`, etc.).
    Subtitle,
    /// Cover, poster, or backdrop artwork image.
    Artwork,
    /// Sidecar metadata file (`.nfo`, `.json`, `.opf`, etc.).
    Metadata,
    /// Any other auxiliary file.
    #[default]
    #[serde(other)]
    Other,
}

impl AssetRole {
    pub fn as_str(self) -> &'static str {
        match self {
            AssetRole::Primary => "primary",
            AssetRole::Subtitle => "subtitle",
            AssetRole::Artwork => "artwork",
            AssetRole::Metadata => "metadata",
            AssetRole::Other => "other",
        }
    }
}

/// One downloadable file or sidecar asset belonging to a media item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaAsset {
    /// Opaque plugin-scoped asset identifier passed back to `GET /v1/asset/{id}`.
    pub id: String,
    pub role: AssetRole,
    /// Suggested download filename (sanitized by the server before serving or zipping).
    pub filename: String,
    pub content_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_id: Option<String>,
    /// What its file is beside the media itself, as
    /// `ItemFile::kind` says; none, the media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Which bytes these are: another when they change, compared only for
    /// being the same. A hash already held, or [`file_version`]; none when
    /// that isn't known, and nobody takes them for unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The id of the asset these bytes are also inside, listed beside it
    /// (an archive's entries and pages). Setting it promises that all the
    /// media in that asset is listed too, each part answered by its own id:
    /// who keeps the parts needn't keep the asset. With any of it unlisted
    /// (too big to unpack, or of a format the lister doesn't know), no part
    /// sets this, and the asset is kept as well. What comes with media and
    /// isn't any (a readme, art, sidecar metadata) may go unlisted: only the
    /// asset itself has every byte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    /// The id of the asset, listed beside it, that this is converted from
    /// as it plays, for who can't play that one: only to play, never
    /// downloaded, and kept only if it's `keepable`. It's asked for in
    /// parts, each `GET
    /// /v1/asset/{id}/{part}`: an `application/vnd.apple.mpegurl` one is a
    /// playlist at `index.m3u8`, naming the others relative to itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converts: Option<String>,
    /// One that `converts` can be kept by a device, whole, for playing with
    /// the server out of reach: its part [`AssetParts::NAME`] lists the
    /// others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keepable: bool,
}

/// Every part of an asset converted as it plays: the answer to `GET
/// /v1/asset/{id}/parts.json`, for one that's `keepable`. Each is asked for
/// once, in this order, at `<under>/<name>`; whoever kept them answers a
/// player with them by `name` alone, so what names one names it that way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssetParts {
    /// What this conversion is known by, of the plugin's choosing.
    pub under: String,
    /// The parts' names, the one a player opens first among them.
    pub parts: Vec<String>,
}

impl AssetParts {
    /// The part that lists the others.
    pub const NAME: &str = "parts.json";
}

impl MediaAsset {
    /// One of a `role`, its size, language, part and version not known.
    pub fn new(
        id: impl Into<String>,
        role: AssetRole,
        filename: impl Into<String>,
        content_type: impl Into<String>,
    ) -> MediaAsset {
        MediaAsset {
            id: id.into(),
            role,
            filename: filename.into(),
            content_type: content_type.into(),
            size_bytes: None,
            language: None,
            part_id: None,
            kind: None,
            version: None,
            inside: None,
            converts: None,
            keepable: false,
        }
    }
}

/// A file's [`MediaAsset::version`] from what its folder says of it, its
/// size and when it was last written, without reading it: none where its
/// disk doesn't say when.
pub fn file_version(file: &std::fs::Metadata) -> Option<String> {
    let written = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{:x}-{:x}", file.len(), written.as_nanos()))
}

/// Answer to `GET /v1/assets/{media_type}/{item_id}`: all downloadable files for an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssetsResponse {
    #[serde(default)]
    pub assets: Vec<MediaAsset>,
}

/// The content types [`asset_kind`] gives the formats a viewer reads, for
/// a viewer's `accepts`.
pub mod content_types {
    pub const CBZ: &str = "application/vnd.comicbook+zip";
    pub const CBR: &str = "application/vnd.comicbook-rar";
    pub const EPUB: &str = "application/epub+zip";
    pub const PDF: &str = "application/pdf";
    /// A film's disc: an image of it, or its folder. Not by an extension,
    /// as an image may hold anything: a plugin whose images are films says
    /// so of its items.
    pub const VIDEO_DISC: &str = "application/x-video-disc";
}

/// Each extension's content type and role: the one table every plugin reads.
const KINDS: &[(&str, &str, AssetRole)] = &[
    ("mp4", "video/mp4", AssetRole::Primary),
    ("m4v", "video/mp4", AssetRole::Primary),
    ("webm", "video/webm", AssetRole::Primary),
    ("mkv", "video/x-matroska", AssetRole::Primary),
    ("mov", "video/quicktime", AssetRole::Primary),
    ("avi", "video/x-msvideo", AssetRole::Primary),
    ("mp3", "audio/mpeg", AssetRole::Primary),
    ("flac", "audio/flac", AssetRole::Primary),
    ("ogg", "audio/ogg", AssetRole::Primary),
    ("opus", "audio/ogg", AssetRole::Primary),
    ("m4a", "audio/mp4", AssetRole::Primary),
    ("m4b", "audio/mp4", AssetRole::Primary),
    ("wav", "audio/wav", AssetRole::Primary),
    ("cbz", content_types::CBZ, AssetRole::Primary),
    ("cbr", content_types::CBR, AssetRole::Primary),
    ("epub", content_types::EPUB, AssetRole::Primary),
    ("pdf", content_types::PDF, AssetRole::Primary),
    ("gb", "application/x-gameboy-rom", AssetRole::Primary),
    ("gbc", "application/x-gameboy-color-rom", AssetRole::Primary),
    ("gba", "application/x-gba-rom", AssetRole::Primary),
    ("nes", "application/x-nes-rom", AssetRole::Primary),
    ("sfc", "application/x-snes-rom", AssetRole::Primary),
    ("smc", "application/x-snes-rom", AssetRole::Primary),
    ("sms", "application/x-sms-rom", AssetRole::Primary),
    ("gg", "application/x-gamegear-rom", AssetRole::Primary),
    ("srt", "application/x-subrip", AssetRole::Subtitle),
    ("vtt", "text/vtt", AssetRole::Subtitle),
    ("jpg", "image/jpeg", AssetRole::Other),
    ("jpeg", "image/jpeg", AssetRole::Other),
    ("png", "image/png", AssetRole::Other),
    ("webp", "image/webp", AssetRole::Other),
    ("gif", "image/gif", AssetRole::Other),
    ("avif", "image/avif", AssetRole::Other),
    ("bmp", "image/bmp", AssetRole::Other),
];

/// A file's content type and role by its extension: `name` is a file name,
/// a path or a bare extension (`"mkv"`). `None` for one not known here.
pub fn asset_kind(name: &str) -> Option<(&'static str, AssetRole)> {
    let ext = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let ext = ext.rsplit('.').next().unwrap_or(ext).to_ascii_lowercase();
    KINDS.iter().find(|(k, _, _)| *k == ext).map(|(_, ct, role)| (*ct, *role))
}

/// A file's content type by its extension (see [`asset_kind`]).
pub fn content_type_of(name: &str) -> Option<&'static str> {
    asset_kind(name).map(|(ct, _)| ct)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_files_version_is_another_once_its_bytes_are_replaced() {
        let dir = TempDir::new("file-version");
        let at = dir.path().join("a");
        std::fs::write(&at, "one").unwrap();
        let version = || file_version(&std::fs::metadata(&at).unwrap());
        let first = version();
        assert!(first.is_some());
        assert_eq!(version(), first);
        std::fs::write(&at, "three").unwrap();
        assert_ne!(version(), first);
        let same_size = version();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&at).unwrap().set_modified(later).unwrap();
        assert_ne!(version(), same_size, "as long, written later");
    }

    #[test]
    fn a_files_content_type_is_its_extensions() {
        assert_eq!(content_type_of("Film (2001).MKV"), Some("video/x-matroska"));
        assert_eq!(content_type_of("mp4"), Some("video/mp4"));
        assert_eq!(content_type_of("a/b.c/Book.m4b"), Some("audio/mp4"));
        assert_eq!(content_type_of(r"C:\x.y\Issue 1.cbz"), Some("application/vnd.comicbook+zip"));
        assert_eq!(content_type_of("notes.txt"), None);
        assert_eq!(content_type_of("a.dir/noext"), None);
    }

    #[test]
    fn a_files_role_comes_with_its_type() {
        assert_eq!(asset_kind("Issue 1.CBR"), Some(("application/vnd.comicbook-rar", AssetRole::Primary)));
        assert_eq!(asset_kind("uCity.gbc"), Some(("application/x-gameboy-color-rom", AssetRole::Primary)));
        assert_eq!(asset_kind("Film.en.srt"), Some(("application/x-subrip", AssetRole::Subtitle)));
        assert_eq!(asset_kind("cover.jpg"), Some(("image/jpeg", AssetRole::Other)));
        assert_eq!(asset_kind("notes.txt"), None);
    }
}
