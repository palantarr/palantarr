//! Importing another manager's comics: whatever plugin offers
//! `catalogue.export` for comics answers with its library, and each title
//! becomes (or updates) a comic here, idempotently, with a dry run to
//! preview it ([`palantarr_manager::Keeper::import_on`]). Comics never calls
//! that manager itself.

use palantarr_manager::Described;
use palantarr_sdk::ExportedTitle;
use palantarr_titles::comic;
use serde_json::Value;

use crate::{ComicRecord, ComicsConfig, comic_id, title_of};

/// A comic's id, as another manager exports it.
pub(crate) fn import_id(t: &ExportedTitle, _: &ComicsConfig) -> String {
    let i = issue(t);
    comic_id(&i.series, i.volume, i.number.as_deref(), t.year)
}

/// The series, volume and number an exported title is: as its fields say
/// (`series`, `volume`, `number` or `issue_number`), else as its title
/// reads; a title naming no number is the series itself.
fn issue(t: &ExportedTitle) -> crate::Issue {
    let text = |k: &str| match t.fields.get(k)? {
        Value::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let read = comic::parse(&t.title);
    let series = text("series").or_else(|| Some(read.series).filter(|s| !s.is_empty())).unwrap_or(t.title.clone());
    let volume = text("volume").and_then(|v| v.parse().ok()).or(read.volume);
    let number = text("number").or_else(|| text("issue_number")).and_then(|n| comic::number(&n)).or(read.number);
    crate::Issue { series, volume, number, year: t.year, external_ids: t.external_ids.clone() }
}

/// A title as a comic record, keeping what an existing one has that the
/// title doesn't say.
pub(crate) fn record(t: &ExportedTitle, existing: Option<&ComicRecord>, id: String, _: &ComicsConfig) -> ComicRecord {
    let i = issue(t);
    let quality =
        t.file.as_ref().map(|f| f.quality.clone().unwrap_or_else(|| palantarr_titles::quality::label_of(&f.path)));
    let publisher = t.fields.get("publisher").and_then(|p| p.get(0)?.as_str()).map(str::to_owned);
    let base = ComicRecord::exported(t, existing, id, quality);
    ComicRecord {
        about: Described { title: title_of(&i.series, i.volume, i.number.as_deref()), ..base.about },
        series: i.series,
        volume: i.volume,
        number: i.number,
        publisher: publisher.or(base.publisher),
        ..base
    }
}
