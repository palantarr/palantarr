//! Importing another manager's films: whatever plugin offers
//! `catalogue.export` for films answers with its library, and each title
//! becomes (or updates) a movie here, idempotently, with a dry run to
//! preview it ([`palantarr_manager::Keeper::import_on`]). Movies never
//! calls that manager itself.

use palantarr_sdk::ExportedTitle;
use palantarr_titles::film;

use crate::{MovieRecord, MoviesConfig};

/// A film's id, as another manager exports it.
pub(crate) fn import_id(t: &ExportedTitle, _: &MoviesConfig) -> String {
    crate::film_id(&t.external_ids, &t.title, t.year)
}

/// A title as a movie record, keeping what an existing one has that the
/// title doesn't say.
pub(crate) fn record(t: &ExportedTitle, existing: Option<&MovieRecord>, id: String, _: &MoviesConfig) -> MovieRecord {
    let parsed = t.file.as_ref().map(|f| film::parse(&f.path));
    let file = t.file.as_ref();
    let quality = file.and_then(|f| f.quality.clone()).or_else(|| parsed.as_ref().and_then(|p| p.quality.named()));
    let resolution =
        file.and_then(|f| f.resolution.clone()).or_else(|| parsed.as_ref().and_then(|p| p.quality.resolution_label()));
    let edition = file.and_then(|f| f.edition.clone()).or_else(|| parsed.as_ref().and_then(|p| p.edition.clone()));
    let base = MovieRecord::exported(t, existing, id, quality);
    MovieRecord {
        resolution: resolution.or(base.resolution),
        edition: edition.or(base.edition),
        tags: t.tags.clone(),
        ..base
    }
}
