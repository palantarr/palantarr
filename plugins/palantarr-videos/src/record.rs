use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_manager::{Extra, assets::content_type_for_path};
use palantarr_sdk::{Field, FieldKind, Item, ItemFile};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const OWNED: &str = "owned";
pub const WANTED: &str = "wanted";
pub const DOWNLOADING: &str = "downloading";

/// One managed video in `palantarr-videos`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VideoRecord {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    /// The cover beside its file, relative to the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked_as: Vec<String>,
    /// Its trailers, featurettes and other extras, as the last scan found
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<Extra>,
    #[serde(default)]
    pub updated_at: DateTime<Utc>,
}

impl VideoRecord {
    pub fn is_owned(&self) -> bool {
        self.status == OWNED && self.file_path.is_some()
    }

    /// Whether a scan made it, of a file it found: nobody asked for it.
    pub(crate) fn is_a_scans(&self) -> bool {
        self.asked_as.is_empty() && self.source_url.is_none() && self.download_id.is_none()
    }

    /// Its own file, then its extras'.
    pub(crate) fn files(&self) -> Vec<ItemFile> {
        let own = self.file_path.as_ref().map(|path| ItemFile::new(path, self.size_bytes));
        palantarr_manager::with_extras(own.into_iter().collect(), &self.extras)
    }

    pub fn to_item(&self, media_type: &str) -> Item {
        let mut fields = BTreeMap::new();
        fields.insert("status".into(), json!(self.status));
        if let Some(ch) = &self.channel {
            fields.insert("channel".into(), json!(ch));
        }
        if let Some(res) = &self.resolution {
            fields.insert("resolution".into(), json!(res));
        }
        if let Some(dur) = self.duration_secs.filter(|&d| d > 0) {
            fields.insert("runtime".into(), json!((dur + 30) / 60));
        }
        if let Some(sz) = self.size_bytes {
            fields.insert("size_bytes".into(), json!(sz));
        }
        if let Some(path) = &self.file_path {
            fields.insert("file_path".into(), json!(path));
        }
        if let Some(pub_at) = &self.published_at {
            fields.insert("published_at".into(), json!(pub_at));
        }

        let mut asset_types = Vec::new();
        if let Some(path) = &self.file_path {
            let (ct, _) = content_type_for_path(path);
            if ct != "application/octet-stream" {
                asset_types.push(ct.to_owned());
            }
        }

        let mut sub_parts = Vec::new();
        if let Some(ch) = &self.channel {
            sub_parts.push(ch.clone());
        }
        if let Some(res) = &self.resolution {
            sub_parts.push(res.clone());
        }

        palantarr_manager::assets::with_discs(Item {
            id: self.id.clone(),
            media_type: media_type.to_owned(),
            title: self.title.clone(),
            subtitle: (!sub_parts.is_empty()).then(|| sub_parts.join(" · ")),
            overview: self.overview.clone(),
            image: self.art.as_deref().map(palantarr_manager::art::reference),
            link: self.source_url.clone(),
            available: self.is_owned(),
            files: self.files(),
            asset_types,
            external_ids: self.external_ids.clone(),
            fields,
            ..Default::default()
        })
    }
}

pub fn fields() -> Vec<Field> {
    vec![
        Field::new("channel", "Channel", FieldKind::Enum),
        Field::status(),
        Field::new("resolution", "Resolution", FieldKind::Enum),
        Field::runtime(),
        Field::size(),
        Field::new("file_path", "File path", FieldKind::Text),
        Field::new("published_at", "Published", FieldKind::Date),
        palantarr_manager::broken::field(),
    ]
}

/// Stable slug id from a title or URL.
pub fn video_id(raw: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_end_matches('-');
    let base = if trimmed.is_empty() { "video" } else { trimmed };
    if base.len() <= 64 {
        base.to_owned()
    } else {
        // Keep prefix + short FNV-1a hash so long URLs stay unique and bounded.
        let mut h: u64 = 0xcbf29ce484222325;
        for b in raw.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x100000001b3);
        }
        format!("{}-{:08x}", &base[..55], (h as u32))
    }
}

/// Strips `[id]` suffixes and extensions from a downloaded filename into a clean title.
pub fn title_from_filename(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let cleaned = match stem.rsplit_once(" [") {
        Some((head, tail)) if tail.ends_with(']') && tail.len() <= 42 => head,
        _ => stem,
    };
    palantarr_sdk::collapse_whitespace(&cleaned.replace('_', " ").replace('\u{FF1A}', ":"))
}

/// Extracts the bracketed `[id]` tag from a downloaded filename when present.
pub fn bracket_id(name: &str) -> Option<String> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let (_, tail) = stem.rsplit_once(" [")?;
    let inner = tail.strip_suffix(']')?.trim();
    (!inner.is_empty() && inner.len() <= 40).then(|| inner.to_owned())
}
