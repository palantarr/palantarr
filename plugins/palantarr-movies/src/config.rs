//! Movies' settings: every manager's, as Movies names them.

use crate::Movies;

/// Resolved runtime configuration for `plugins/palantarr-movies`.
pub type MoviesConfig = palantarr_manager::Config<Movies>;

impl palantarr_manager::Configured for Movies {
    const FOLDER: &'static str = "movies";
    const FILE: &'static str = "movie";
    const RENAME_TEMPLATE: &'static str = "{title} ({year})/{title} ({year}) [{quality}].{ext}";
    const PLACEHOLDERS: &'static [&'static str] = &["title", "year", "quality", "resolution", "edition", "ext"];
    type Own = ();
}
