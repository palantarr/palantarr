use palantarr_sdk::{Setting, SettingKind, runtime};

pub const DEFAULT_LIBRARY_ROOT: &str = "/media/library/videos";
pub const DEFAULT_MEDIA_TYPE: &str = "video";
pub const DEFAULT_MEDIA_TYPE_LABEL: &str = "Videos";

/// Runtime configuration for a `palantarr-videos` instance.
#[derive(Clone, Debug)]
pub struct VideosConfig {
    pub library_root: String,
    pub media_type: String,
    pub media_type_label: String,
}

impl Default for VideosConfig {
    fn default() -> Self {
        Self {
            library_root: DEFAULT_LIBRARY_ROOT.into(),
            media_type: DEFAULT_MEDIA_TYPE.into(),
            media_type_label: DEFAULT_MEDIA_TYPE_LABEL.into(),
        }
    }
}

impl VideosConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            library_root: s.text("libraryRoot").unwrap_or(DEFAULT_LIBRARY_ROOT).to_owned(),
            media_type: s.text("mediaType").unwrap_or(DEFAULT_MEDIA_TYPE).to_ascii_lowercase(),
            media_type_label: s.text("mediaTypeLabel").unwrap_or(DEFAULT_MEDIA_TYPE_LABEL).to_owned(),
        }
    }
}

pub fn settings() -> Vec<Setting> {
    vec![
        Setting::new("libraryRoot", "Library root", SettingKind::Text)
            .default_value(DEFAULT_LIBRARY_ROOT)
            .describe("Root directory for stored video files"),
        Setting::new("mediaType", "Media type id", SettingKind::Text)
            .default_value(DEFAULT_MEDIA_TYPE)
            .describe("Media type id managed by this instance (override for separate libraries)"),
        Setting::new("mediaTypeLabel", "Media type label", SettingKind::Text)
            .default_value(DEFAULT_MEDIA_TYPE_LABEL)
            .describe("Plural display label for this video library"),
    ]
}
