//! What the server answers when it has asked every capable plugin: the
//! app reads these, and so does a plugin using the plugin API.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::{CalendarEntry, Field, Item, MediaType, ProgressItem, SearchResult};

/// One plugin's answer within a merged one, tagged with the plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FromPlugin<T> {
    pub plugin: String,
    #[serde(flatten)]
    pub item: T,
}

/// A plugin that didn't answer a merged call: shown beside what the others
/// returned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Failure {
    pub plugin: String,
    pub error: String,
    /// Shown in its place: the plugin's last good answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    #[serde(flatten)]
    pub why: Why,
}

/// Why a call failed, in terms any view or plugin can act on: what a
/// plugin's error answer says ([`crate::ErrorBody`]), and a [`Failure`]
/// passes on as it was said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Why {
    /// Why, in words any view can say: `error` is detail, maybe an
    /// upstream's, and never shown for it.
    #[serde(default, skip_serializing_if = "FailureKind::is_unanswered")]
    pub kind: FailureKind,
    /// `limited`: when it may be asked again, if it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<DateTime<Utc>>,
}

impl Why {
    pub fn of(kind: FailureKind) -> Why {
        Why { kind, retry_after: None }
    }

    pub fn not_set_up() -> Why {
        Why::of(FailureKind::NotSetUp)
    }

    pub fn timed_out() -> Why {
        Why::of(FailureKind::TimedOut)
    }

    pub fn refused() -> Why {
        Why::of(FailureKind::Refused)
    }

    /// Limited, to be asked again after `retry_after` if it said when.
    pub fn limited(retry_after: Option<DateTime<Utc>>) -> Why {
        Why { kind: FailureKind::Limited, retry_after }
    }
}

/// Why a plugin failed a call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// Missing settings it requires: never asked until an admin sets it up.
    NotSetUp,
    /// It, or what it asked, ran out of time.
    TimedOut,
    /// What it talks to refused its credentials: an admin sets working
    /// ones.
    Refused,
    /// What it talks to is limiting its requests: ask again after
    /// `retry_after`, if it said.
    Limited,
    /// It didn't answer, or answered wrong: why is in its `error`. A kind
    /// from a newer contract is this one.
    #[default]
    #[serde(other)]
    Unanswered,
}

impl FailureKind {
    fn is_unanswered(&self) -> bool {
        *self == FailureKind::Unanswered
    }
}

impl Failure {
    pub fn new(plugin: impl Into<String>, error: impl Into<String>) -> Failure {
        Failure::because(plugin, error, Why::default())
    }

    /// `plugin` failed for `why`, said in `error`.
    pub fn because(plugin: impl Into<String>, error: impl Into<String>, why: Why) -> Failure {
        Failure { plugin: plugin.into(), error: error.into(), stale: false, why }
    }

    /// `plugin` isn't set up: `why`, what it's missing.
    pub fn not_set_up(plugin: impl Into<String>, why: impl Into<String>) -> Failure {
        Failure::because(plugin, why, Why::not_set_up())
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.plugin, self.error)
    }
}

/// Every calendar-capable plugin's entries in a range, in date order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergedCalendar {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub entries: Vec<FromPlugin<CalendarEntry>>,
    pub failures: Vec<Failure>,
}

/// One row of a paged library response (`GET /api/media/v1/library/page`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Where the user got to in it, on a shelf of what they started or
    /// finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<ProgressItem>,
    #[serde(flatten)]
    pub item: FromPlugin<Item>,
}

/// Counts of matching items per media type, plugin, and filterable field.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryFacets {
    pub media_types: BTreeMap<String, usize>,
    pub plugins: BTreeMap<String, usize>,
    /// Each filterable field's values (enum, tags, and text with few), with
    /// how many items have each.
    pub fields: BTreeMap<String, BTreeMap<String, usize>>,
}

/// A filtered, sorted, grouped page of the merged library (`GET
/// /api/v1/library/page`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryPage {
    /// The fields of the media types in the page.
    pub fields: Vec<Field>,
    pub rows: Vec<LibraryRow>,
    /// Rows in all pages.
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub facets: LibraryFacets,
    pub failures: Vec<Failure>,
    /// `available` means playable from this device (kept here, or in its
    /// own library), not held by a server: the page of a device's server
    /// keeping a copy of the server it follows, as last seen there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub available_here: bool,
}

/// A media type as the live plugins offer it, merged (`GET /api/v1/media-types`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MediaTypeView {
    #[serde(flatten)]
    pub media_type: MediaType,
    /// The ids of the plugins offering it.
    pub plugins: Vec<String>,
    /// The services those plugins offer for it, merged.
    pub services: Vec<String>,
}

/// How big one media type's library is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryCount {
    pub media_type: String,
    /// Items in the library.
    pub total: usize,
    /// Of those, the ones on hand (not just wanted).
    pub available: usize,
    /// Its field browsed by ([`MediaType::browse_by`]) and the field's
    /// values; none when it names none, or its items have fewer than two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse: Option<BrowseValues>,
}

/// The values of the field a library is browsed by, as far as they're
/// listed: those on the most items, the most first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrowseValues {
    /// The field's id.
    pub field: String,
    pub values: Vec<BrowseValue>,
    /// How many values it has besides those listed.
    pub more: usize,
}

/// One value of the field a library is browsed by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BrowseValue {
    pub value: String,
    /// The items with it, wanted ones too: as many as the library filtered
    /// by it shows.
    pub total: usize,
}

/// Counts per media type (`GET /api/v1/library/summary`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibrarySummary {
    /// One per media type a library-capable plugin offers, by id; a type
    /// with nothing in it yet counts zero.
    pub counts: Vec<LibraryCount>,
    /// Plugins that didn't answer: their types' counts are short by theirs.
    pub failures: Vec<Failure>,
}

/// Every search-capable plugin's results, each plugin's in its own order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MergedSearch {
    pub results: Vec<FromPlugin<SearchResult>>,
    pub failures: Vec<Failure>,
}
