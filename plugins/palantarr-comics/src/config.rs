//! Comics' settings: every manager's, as Comics names them.

use crate::Comics;

/// Resolved runtime configuration for `plugins/palantarr-comics`.
pub type ComicsConfig = palantarr_manager::Config<Comics>;

impl palantarr_manager::Configured for Comics {
    const FOLDER: &'static str = "comics";
    const FILE: &'static str = "comic";
    const RENAME_TEMPLATE: &'static str = "{series}/{title} ({year}).{ext}";
    const PLACEHOLDERS: &'static [&'static str] =
        &["series", "title", "volume", "number", "year", "publisher", "quality", "ext"];
    type Own = palantarr_manager::Reading;
}
