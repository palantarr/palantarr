//! A comic series (a volume, in some managers' word) as palantarr shows it:
//! the fields of its item, its subtitle, and its row in a manager's
//! dataset, the same whichever manager tells it.

pub mod brokered;
mod found;

pub use found::{Found, volume_id};

/// What a comic manager's plugin names throughout: the parts it
/// implements, the SDK's views and requests, a series and its fields, and
/// what reads an upstream's JSON.
pub mod prelude {
    pub use async_trait::async_trait;
    pub use palantarr_sdk::{
        CalendarEntry, CalendarQuery, CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, HistoryEntry,
        HistoryPage, HistoryRequest, Item, ItemPart, ItemRef, ItemStatus, LibraryQuery, Manifest, MediaType,
        OfferedCapability, PluginCheck, PluginReport, RequestOutcome, RequestStatus, SearchQuery, SearchResult,
        Setting, SettingKind, http,
        integration::{
            Arrivals, Artwork, Assets, Brokered, Configured, Datasets, Integration, Jobs, Requests, Views, Watching,
        },
        runtime::{self, PluginError},
        service,
    };
    pub use serde::de::DeserializeOwned;
    pub use serde_json::{Value, json};

    pub use crate::{
        Series,
        brokered::{self, Held, Manager},
        count_fields, dataset_fields, fields, read_each, series_type,
    };
}

use std::collections::BTreeMap;

use futures::{StreamExt, TryStreamExt, stream};
use palantarr_sdk::{Field, FieldKind, MediaType, OfferedCapability, runtime::PluginError, service};
use serde_json::{Value, json};

/// How many of a manager's reads (each series' issues, say) run at once.
const AT_ONCE: usize = 8;

/// What a manager says of a series. Each is what the manager knows: the
/// year a positive one, the counts those it gives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Series<'a> {
    pub title: &'a str,
    pub publisher: Option<&'a str>,
    pub year: Option<i64>,
    /// Its issues, all told.
    pub issues: Option<i64>,
    /// Its issues on hand.
    pub have: Option<i64>,
    /// Whether its manager looks out for its issues.
    pub monitored: Option<bool>,
}

/// Whether a series of `status` is monitored, as Mylar and its forks say
/// it; none for any other word.
pub fn watched(status: Option<&str>) -> Option<bool> {
    match status? {
        "Active" | "Loading" => Some(true),
        "Paused" => Some(false),
        _ => None,
    }
}

/// A series' issue counts, as its item's fields and its dataset row's: all
/// told, on hand, and missing.
pub fn count_fields() -> [Field; 3] {
    [
        Field::new("issues_total", "Total issues", FieldKind::Number),
        Field::new("issues_have", "Issues on hand", FieldKind::Number),
        Field::new("issues_missing", "Missing issues", FieldKind::Number),
    ]
}

/// The fields a series' item declares.
pub fn fields() -> Vec<Field> {
    [Field::publisher(), Field::year()].into_iter().chain(count_fields()).chain([Field::monitored()]).collect()
}

/// What every comic manager's plugin offers, whichever the manager.
pub fn offers() -> Vec<OfferedCapability> {
    OfferedCapability::everyones_library(OfferedCapability::each(&service::TITLES))
}

/// The media type `id` a manager holds series of, with its items' `fields`,
/// browsed by publisher.
pub fn series_type(id: &str, name: &str, icon: &str, fields: Vec<Field>) -> MediaType {
    MediaType { fields, ..MediaType::new(id, name).icon(icon).browsed_by("publisher") }
}

/// A manager's dataset of its series: each one's title (as `title` calls
/// it), publisher, then `own` columns, its year and issue counts.
pub fn dataset_fields(title: &str, own: impl IntoIterator<Item = Field>) -> Vec<Field> {
    [Field::new("title", title, FieldKind::Text), Field::new("publisher", "Publisher", FieldKind::Enum)]
        .into_iter()
        .chain(own)
        .chain([Field::year()])
        .chain(count_fields())
        .collect()
}

/// Each of `reads` (a series' issues, say), a few at a time, in order.
/// One that fails fails them all: a series whose issues weren't read is
/// not a series of none.
pub async fn read_each<T, F>(reads: impl IntoIterator<Item = F>) -> Result<Vec<T>, PluginError>
where
    F: Future<Output = Result<T, PluginError>>,
{
    stream::iter(reads).buffered(AT_ONCE).try_collect().await
}

impl Series<'_> {
    fn publisher(&self) -> Option<&str> {
        self.publisher.filter(|p| !p.is_empty())
    }

    /// Its publisher and year, either alone, or none.
    pub fn subtitle(&self) -> Option<String> {
        match (self.publisher(), self.year) {
            (Some(p), Some(y)) => Some(format!("{p} · {y}")),
            (Some(p), None) => Some(p.to_owned()),
            (None, y) => y.map(|y| y.to_string()),
        }
    }

    /// How many of its issues are missing, when it's known how many it has
    /// of how many.
    fn missing(&self) -> Option<i64> {
        Some((self.issues? - self.have?).max(0))
    }

    /// Its item's fields (see [`fields`]): those it has, its publisher a
    /// tag.
    pub fn fields(&self) -> BTreeMap<String, Value> {
        [
            ("publisher", self.publisher().map(|p| json!([p]))),
            ("year", self.year.map(|y| json!(y))),
            ("issues_total", self.issues.map(|n| json!(n))),
            ("issues_have", self.have.map(|n| json!(n))),
            ("issues_missing", self.missing().map(|n| json!(n))),
            ("monitored", self.monitored.map(palantarr_sdk::monitored_field)),
        ]
        .into_iter()
        .filter_map(|(k, v)| Some((k.to_owned(), v?)))
        .collect()
    }

    /// Its row in a manager's dataset (see [`dataset_fields`]), but the
    /// manager's own columns: an unknown publisher is `Unknown`, unknown
    /// counts none.
    pub fn row(&self) -> BTreeMap<String, Value> {
        let known = Series { issues: Some(self.issues.unwrap_or(0)), have: Some(self.have.unwrap_or(0)), ..*self };
        let mut row: BTreeMap<String, Value> =
            known.fields().into_iter().filter(|(k, _)| k.starts_with("issues_")).collect();
        row.extend([
            ("title".to_owned(), json!(self.title)),
            ("publisher".to_owned(), json!(self.publisher().unwrap_or("Unknown"))),
        ]);
        if let Some(y) = self.year {
            row.insert("year".to_owned(), json!(y));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAGA: Series = Series {
        title: "Saga",
        publisher: Some("Image"),
        year: Some(2012),
        issues: Some(66),
        have: Some(60),
        monitored: Some(true),
    };

    #[test]
    fn a_subtitle_is_its_publisher_and_year_either_alone_or_none() {
        assert_eq!(SAGA.subtitle().as_deref(), Some("Image · 2012"));
        assert_eq!(Series { year: None, ..SAGA }.subtitle().as_deref(), Some("Image"));
        assert_eq!(Series { publisher: Some(""), ..SAGA }.subtitle().as_deref(), Some("2012"));
        assert_eq!(Series::default().subtitle(), None);
    }

    #[test]
    fn its_fields_are_those_it_has() {
        let f = SAGA.fields();
        let ids: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert_eq!(f.keys().collect::<Vec<_>>().len(), ids.len(), "{f:?}");
        assert!(ids.iter().all(|id| f.contains_key(id)), "{f:?} against {ids:?}");
        assert_eq!((f["issues_total"].clone(), f["issues_missing"].clone()), (json!(66), json!(6)));
        assert_eq!(f["publisher"], json!(["Image"]), "a tag");
        assert_eq!(f["monitored"], "monitored", "as every manager says it");
        assert_eq!(
            [Some("Active"), Some("Paused"), Some("?"), None].map(watched),
            [Some(true), Some(false), None, None]
        );
        assert!(fields().contains(&Field::publisher()));
        let unknown = Series { have: None, ..SAGA }.fields();
        assert!(unknown.contains_key("issues_total") && !unknown.contains_key("issues_missing"), "{unknown:?}");
        let bare = Series { publisher: Some(""), ..Series::default() }.fields();
        assert!(bare.is_empty(), "{bare:?}");
    }

    #[test]
    fn its_row_counts_whats_missing_and_names_an_unknown_publisher() {
        let row = SAGA.row();
        assert_eq!((row["issues_missing"].clone(), row["year"].clone()), (json!(6), json!(2012)));
        let row = Series { title: "Odd", have: Some(3), issues: Some(2), ..Series::default() }.row();
        assert_eq!((row["publisher"].clone(), row["issues_missing"].clone()), (json!("Unknown"), json!(0)));
        assert!(!row.contains_key("year"));
        let names: Vec<_> = dataset_fields("Series", []).into_iter().map(|f| f.id).collect();
        assert_eq!(names, ["title", "publisher", "year", "issues_total", "issues_have", "issues_missing"]);
        let counts: Vec<_> = count_fields().into_iter().map(|f| f.id).collect();
        assert!(counts.iter().all(|c| fields().iter().any(|f| f.id == *c)), "an item counts as its row does");
    }

    #[tokio::test]
    async fn each_read_is_kept_in_order_and_one_failing_fails_them_all() {
        let read =
            |n: u32| async move { if n == 3 { Err(PluginError::Upstream(format!("{n}: refused"))) } else { Ok(n) } };
        assert_eq!(read_each((0..3).map(read)).await.ok(), Some(vec![0, 1, 2]));
        let failed = read_each((0..5).map(read)).await;
        assert!(matches!(&failed, Err(PluginError::Upstream(e)) if e == "3: refused"), "{failed:?}");
    }
}
