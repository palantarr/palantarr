//! The report engine, over palantarr's data: run a
//! [`ReportSpec`] over the merged library and calendar, and get a
//! [`ReportResult`]. Pure: the caller fetches the rows and passes `now`.
//!
//! A row's fields are what its plugin declared, plus `title`,
//! `media_type`, `plugin` and `available`; a calendar entry adds `label`
//! and `at`. A spec names fields by id and never knows a media type.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use palantarr_sdk::{CalendarEntry, Dataset, FieldKind, FromPlugin, Item, MediaTypeView};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Where a series' rows come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The merged library: what's there and what's wanted.
    Library,
    /// The merged calendar, over the report's time range.
    Calendar,
    /// A tabular dataset contributed by a plugin (`dataset:<plugin>:<id>`).
    Dataset { plugin: String, id: String },
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Source::Library => s.serialize_str("library"),
            Source::Calendar => s.serialize_str("calendar"),
            Source::Dataset { plugin, id } => s.serialize_str(&format!("dataset:{plugin}:{id}")),
        }
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        match raw.as_str() {
            "library" => Ok(Source::Library),
            "calendar" => Ok(Source::Calendar),
            other => {
                let rest = other.strip_prefix("dataset:").ok_or_else(|| {
                    serde::de::Error::custom(format!(
                        "unknown report source {other:?} (expected library, calendar, or dataset:<plugin>:<id>)"
                    ))
                })?;
                let (plugin, id) = rest.split_once(':').ok_or_else(|| {
                    serde::de::Error::custom(format!(
                        "invalid dataset source {other:?} (expected dataset:<plugin>:<id>)"
                    ))
                })?;
                if plugin.is_empty() || id.is_empty() || id.contains(':') {
                    return Err(serde::de::Error::custom(format!(
                        "invalid dataset source {other:?} (expected dataset:<plugin>:<id>)"
                    )));
                }
                Ok(Source::Dataset { plugin: plugin.to_owned(), id: id.to_owned() })
            }
        }
    }
}

/// What a series measures per bucket (or `Rows` for unaggregated item lists/tables).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Metric {
    /// Rows in the bucket.
    #[default]
    Count,
    /// The total of a numeric field.
    Sum { field: String },
    /// The mean of a numeric field, over the rows that have it.
    Average { field: String },
    /// Raw filtered/sorted rows (for dynamic list, table, and text reports).
    Rows,
}

/// Optional ordering for aggregated points or raw rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Auto,
    Desc,
    Asc,
    LabelAsc,
    LabelDesc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Eq,
    Ne,
    /// Any of a comma-separated list.
    In,
    /// A case-insensitive substring.
    Contains,
    /// Greater or less: as numbers when both are, else as text (so dates
    /// compare too).
    Gt,
    Lt,
}

/// `field <op> value`. A field with several values (tags) matches if any
/// does (for `ne`: if none does).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub field: String,
    pub op: Op,
    pub value: String,
}

/// One measured stream in a report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Series {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub source: Source,
    #[serde(default)]
    pub metric: Metric,
    /// A field id, or `week` / `month` (a calendar entry's date). Absent:
    /// one value (or raw rows when `metric` is `Rows`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Condition>,
    /// Field to sort raw rows by when `metric` is `Rows`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    /// Ordering for points or raw rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortOrder>,
    /// Optional cap on the number of returned points or rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Preferred columns for `Rows` reports (list/table/text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

/// The calendar window, from today.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TimeRange {
    Next { days: u64 },
    Last { days: u64 },
}

impl Default for TimeRange {
    fn default() -> Self {
        TimeRange::Next { days: 90 }
    }
}

impl TimeRange {
    /// The window's first and last days.
    pub fn bounds(&self, now: DateTime<Utc>) -> (NaiveDate, NaiveDate) {
        let today = now.date_naive();
        match *self {
            TimeRange::Next { days } => (today, today + Days::new(days.min(3660))),
            TimeRange::Last { days } => (today - Days::new(days.min(3660)), today),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Render {
    Stat,
    Bar,
    Column,
    Pie,
    Donut,
    Line,
    Area,
    List,
    Table,
    Plaintext,
}

/// A report: what to measure, and how to draw it. A built-in one is a
/// template: saving it saves a copy under a new name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    /// Only this media type's rows (what the library and calendar are
    /// asked for); absent, every type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default)]
    pub time_range: TimeRange,
    pub series: Vec<Series>,
    pub render: Render,
}

impl ReportSpec {
    pub fn uses(&self, source: &Source) -> bool {
        self.series.iter().any(|s| &s.source == source)
    }

    /// Every unique `(plugin, dataset_id)` pair referenced by this report's series.
    pub fn dataset_sources(&self) -> Vec<(String, String)> {
        let mut set = BTreeSet::new();
        for s in &self.series {
            if let Source::Dataset { plugin, id } = &s.source {
                set.insert((plugin.clone(), id.clone()));
            }
        }
        set.into_iter().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub label: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultSeries {
    pub label: String,
    pub points: Vec<Point>,
    /// The declared kind of the field its values are of (one totalled or
    /// averaged, or a row's value): absent for a count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FieldKind>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportResult {
    pub name: String,
    pub render: Render,
    pub series: Vec<ResultSeries>,
    /// Column order for raw-row reports (`Metric::Rows`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// Unaggregated rows for `Metric::Rows` reports (powers dynamic list/table/text views).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<BTreeMap<String, Value>>,
    /// The declared kind of each of `columns` that has one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<String, FieldKind>,
}

/// The kinds of the fields a report's sources declare: the media types'
/// (the library's and the calendar's), and each dataset's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declared {
    pub library: BTreeMap<String, FieldKind>,
    pub datasets: BTreeMap<(String, String), BTreeMap<String, FieldKind>>,
}

impl Declared {
    /// What `media_types` and `datasets` declare; a field two media types
    /// declare takes the first's kind.
    pub fn of(media_types: &[MediaTypeView], datasets: &[FromPlugin<Dataset>]) -> Self {
        let mut library = BTreeMap::new();
        for f in media_types.iter().flat_map(|t| &t.media_type.fields) {
            library.entry(f.id.clone()).or_insert(f.kind);
        }
        let datasets = datasets
            .iter()
            .map(|d| {
                let kinds = d.item.fields.iter().map(|f| (f.id.clone(), f.kind)).collect();
                ((d.plugin.clone(), d.item.id.clone()), kinds)
            })
            .collect();
        Declared { library, datasets }
    }

    /// The kind `source` declares `field` of, if it declares it.
    pub fn kind(&self, source: &Source, field: &str) -> Option<FieldKind> {
        match source {
            Source::Library | Source::Calendar => self.library.get(field),
            Source::Dataset { plugin, id } => self.datasets.get(&(plugin.clone(), id.clone()))?.get(field),
        }
        .copied()
    }
}

/// The bucket of rows with no value for the field grouped by.
const NONE: &str = "(none)";

/// One row, whatever its source: each field's values as text plus raw JSON for row views.
struct Row {
    fields: BTreeMap<String, Vec<String>>,
    raw: BTreeMap<String, Value>,
    at: Option<NaiveDate>,
}

impl Row {
    fn get(&self, field: &str) -> &[String] {
        self.fields.get(field).map(Vec::as_slice).unwrap_or(&[])
    }
    fn number(&self, field: &str) -> Option<f64> {
        self.get(field).first().and_then(|v| v.parse().ok())
    }
}

fn values(v: &Value) -> Vec<String> {
    match v {
        Value::Null => vec![],
        Value::String(s) if s.is_empty() => vec![],
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(values).collect(),
        other => vec![other.to_string()],
    }
}

fn base(plugin: &str, media_type: &str, title: &str, available: bool) -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([
        ("plugin".into(), vec![plugin.into()]),
        ("media_type".into(), vec![media_type.into()]),
        ("title".into(), vec![title.into()]),
        ("available".into(), vec![if available { "yes" } else { "no" }.into()]),
    ])
}

fn item_row(i: &FromPlugin<Item>) -> Row {
    let mut fields = base(&i.plugin, &i.item.media_type, &i.item.title, i.item.available);
    let mut raw = BTreeMap::from([
        ("plugin".into(), Value::String(i.plugin.clone())),
        ("media_type".into(), Value::String(i.item.media_type.clone())),
        ("title".into(), Value::String(i.item.title.clone())),
        ("available".into(), Value::String(if i.item.available { "yes" } else { "no" }.into())),
    ]);
    if let Some(sub) = &i.item.subtitle {
        raw.insert("subtitle".into(), Value::String(sub.clone()));
    }
    if let Some(link) = &i.item.link {
        raw.insert("link".into(), Value::String(link.clone()));
    }
    for (k, v) in &i.item.fields {
        fields.entry(k.clone()).or_insert_with(|| values(v));
        raw.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Row { fields, raw, at: None }
}

fn entry_row(e: &FromPlugin<CalendarEntry>) -> Row {
    let mut fields = base(&e.plugin, &e.item.media_type, &e.item.title, e.item.available);
    let day = e.item.at.date_naive();
    fields.insert("label".into(), vec![e.item.label.clone()]);
    fields.insert("at".into(), vec![day.to_string()]);
    let mut raw = BTreeMap::from([
        ("plugin".into(), Value::String(e.plugin.clone())),
        ("media_type".into(), Value::String(e.item.media_type.clone())),
        ("title".into(), Value::String(e.item.title.clone())),
        ("available".into(), Value::String(if e.item.available { "yes" } else { "no" }.into())),
        ("label".into(), Value::String(e.item.label.clone())),
        ("at".into(), Value::String(day.to_string())),
    ]);
    if let Some(sub) = &e.item.subtitle {
        raw.insert("subtitle".into(), Value::String(sub.clone()));
    }
    if let Some(link) = &e.item.link {
        raw.insert("link".into(), Value::String(link.clone()));
    }
    Row { fields, raw, at: Some(day) }
}

fn parse_day(v: &Value) -> Option<NaiveDate> {
    let s = v.as_str()?;
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(d);
    }
    DateTime::parse_from_rfc3339(s).ok().map(|dt| dt.date_naive())
}

fn dataset_row(plugin: &str, raw_in: &BTreeMap<String, Value>) -> Row {
    let mut fields = BTreeMap::new();
    fields.insert("plugin".into(), vec![plugin.into()]);
    let mut raw = BTreeMap::new();
    raw.insert("plugin".into(), Value::String(plugin.into()));
    let mut at = None;
    for (k, v) in raw_in {
        if k == "at" {
            at = parse_day(v);
        }
        fields.insert(k.clone(), values(v));
        raw.insert(k.clone(), v.clone());
    }
    Row { fields, raw, at }
}

fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.total_cmp(&y),
        _ => a.cmp(b),
    }
}

fn holds(c: &Condition, row: &Row) -> bool {
    let vals = row.get(&c.field);
    let eq = |v: &String| v.eq_ignore_ascii_case(c.value.trim());
    match c.op {
        Op::Eq => vals.iter().any(eq),
        Op::Ne => !vals.iter().any(eq),
        Op::In => {
            let wanted: Vec<&str> = c.value.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            vals.iter().any(|v| wanted.iter().any(|w| v.eq_ignore_ascii_case(w)))
        }
        Op::Contains => {
            let needle = c.value.to_lowercase();
            vals.iter().any(|v| v.to_lowercase().contains(&needle))
        }
        Op::Gt => vals.iter().any(|v| compare(v, c.value.trim()).is_gt()),
        Op::Lt => vals.iter().any(|v| compare(v, c.value.trim()).is_lt()),
    }
}

/// The buckets a row falls in: one per value of the field (a tagged row
/// in each tag's), `(none)` when it has none.
fn buckets(row: &Row, by: &str) -> Vec<String> {
    match by {
        "week" | "month" => match row.at {
            Some(d) if by == "week" => {
                let monday = d - Days::new(u64::from(d.weekday().num_days_from_monday()));
                vec![monday.to_string()]
            }
            Some(d) => vec![format!("{}-{:02}", d.year(), d.month())],
            None => vec![NONE.into()],
        },
        field => {
            let v = row.get(field);
            if v.is_empty() { vec![NONE.into()] } else { v.to_vec() }
        }
    }
}

fn measure(metric: &Metric, rows: &[&Row]) -> f64 {
    match metric {
        Metric::Count | Metric::Rows => rows.len() as f64,
        Metric::Sum { field } => rows.iter().filter_map(|r| r.number(field)).sum(),
        Metric::Average { field } => {
            let n: Vec<f64> = rows.iter().filter_map(|r| r.number(field)).collect();
            if n.is_empty() { 0.0 } else { (n.iter().sum::<f64>() / n.len() as f64 * 100.0).round() / 100.0 }
        }
    }
}

fn default_label(s: &Series) -> String {
    let what = match &s.metric {
        Metric::Count => "Count".to_owned(),
        Metric::Sum { field } => format!("Total {field}"),
        Metric::Average { field } => format!("Average {field}"),
        Metric::Rows => "Items".to_owned(),
    };
    let from = match &s.source {
        Source::Library => "library",
        Source::Calendar => "calendar",
        Source::Dataset { id, .. } => id.as_str(),
    };
    format!("{what} ({from})")
}

fn first_text(row: &Row, field: &str) -> String {
    row.get(field).first().cloned().unwrap_or_default()
}

fn infer_columns(rows: &[&Row], preferred: &[String]) -> Vec<String> {
    if !preferred.is_empty() {
        return preferred.to_vec();
    }
    let mut cols = Vec::new();
    for priority in ["title", "name", "node", "artist", "album", "media_type", "status", "label", "at"] {
        if rows.iter().any(|r| r.raw.contains_key(priority)) {
            cols.push(priority.to_owned());
        }
    }
    if let Some(first) = rows.first() {
        for k in first.raw.keys() {
            if k != "link" && k != "subtitle" && !cols.contains(k) {
                cols.push(k.clone());
            }
        }
    }
    cols.truncate(6);
    cols
}

/// Runs `spec` over the library and the calendar's entries in its range.
pub fn run(
    spec: &ReportSpec,
    library: &[FromPlugin<Item>],
    calendar: &[FromPlugin<CalendarEntry>],
    now: DateTime<Utc>,
) -> ReportResult {
    run_with_datasets(spec, library, calendar, &BTreeMap::new(), &Declared::default(), now)
}

/// Runs `spec` over the library, the calendar, and any queried plugin datasets.
pub fn run_with_datasets(
    spec: &ReportSpec,
    library: &[FromPlugin<Item>],
    calendar: &[FromPlugin<CalendarEntry>],
    datasets: &BTreeMap<(String, String), Vec<BTreeMap<String, Value>>>,
    declared: &Declared,
    now: DateTime<Utc>,
) -> ReportResult {
    let (start, end) = spec.time_range.bounds(now);
    let library: Vec<Row> = library.iter().map(item_row).collect();
    let calendar: Vec<Row> =
        calendar.iter().map(entry_row).filter(|r| r.at.is_some_and(|d| d >= start && d <= end)).collect();
    let dataset_rows: BTreeMap<(String, String), Vec<Row>> = datasets
        .iter()
        .map(|((plugin, id), rows)| {
            ((plugin.clone(), id.clone()), rows.iter().map(|r| dataset_row(plugin, r)).collect())
        })
        .collect();
    let empty_rows: Vec<Row> = vec![];
    let mut result_columns: Vec<String> = vec![];
    let mut result_rows: Vec<BTreeMap<String, Value>> = vec![];
    let mut result_kinds = BTreeMap::new();
    let series = spec
        .series
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let source_rows: &[Row] = match &s.source {
                Source::Library => &library,
                Source::Calendar => &calendar,
                Source::Dataset { plugin, id } => {
                    dataset_rows.get(&(plugin.clone(), id.clone())).map(Vec::as_slice).unwrap_or(&empty_rows)
                }
            };
            let mut rows: Vec<&Row> = source_rows.iter().filter(|r| s.filters.iter().all(|c| holds(c, r))).collect();
            if s.metric == Metric::Rows {
                let sort_field = s.sort_by.as_deref().or(s.group_by.as_deref());
                let order = s.sort.unwrap_or(SortOrder::Auto);
                if let Some(sf) = sort_field {
                    let ascending = match order {
                        SortOrder::Asc | SortOrder::LabelAsc => true,
                        SortOrder::Desc | SortOrder::LabelDesc => false,
                        SortOrder::Auto => sf == "at" || sf == "title" || sf == "name",
                    };
                    rows.sort_by(|a, b| {
                        let cmp = compare(&first_text(a, sf), &first_text(b, sf));
                        if ascending { cmp } else { cmp.reverse() }
                    });
                }
                let cap = s.limit.unwrap_or(50).min(250);
                rows.truncate(cap);
                let cols = infer_columns(&rows, &s.columns);
                if idx == 0 {
                    result_kinds =
                        cols.iter().filter_map(|c| Some((c.clone(), declared.kind(&s.source, c)?))).collect();
                    result_columns = cols.clone();
                    result_rows = rows.iter().map(|r| r.raw.clone()).collect();
                }
                let label_field = cols.first().map(String::as_str).unwrap_or("title");
                let value_field = sort_field
                    .filter(|sf| rows.iter().any(|r| r.number(sf).is_some()))
                    .or_else(|| cols.iter().map(String::as_str).find(|c| rows.iter().any(|r| r.number(c).is_some())));
                let points = rows
                    .iter()
                    .map(|r| {
                        let lbl = first_text(r, label_field);
                        let val = value_field.and_then(|vf| r.number(vf)).unwrap_or(1.0);
                        Point { label: if lbl.is_empty() { NONE.into() } else { lbl }, value: val }
                    })
                    .collect();
                let kind = value_field.and_then(|f| declared.kind(&s.source, f));
                return ResultSeries { label: s.label.clone().unwrap_or_else(|| default_label(s)), points, kind };
            }
            let points = match &s.group_by {
                None => vec![Point { label: String::new(), value: measure(&s.metric, &rows) }],
                Some(by) => grouped_points(s, &rows, by),
            };
            let kind = match &s.metric {
                Metric::Sum { field } | Metric::Average { field } => declared.kind(&s.source, field),
                Metric::Count | Metric::Rows => None,
            };
            ResultSeries { label: s.label.clone().unwrap_or_else(|| default_label(s)), points, kind }
        })
        .collect();
    ReportResult {
        name: spec.name.clone(),
        render: spec.render,
        series,
        columns: result_columns,
        rows: result_rows,
        kinds: result_kinds,
    }
}

/// Series `s` measured over `rows` per bucket of field `by`, in its order,
/// those without a value last, up to its limit.
fn grouped_points(s: &Series, rows: &[&Row], by: &str) -> Vec<Point> {
    let mut groups: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    for r in rows {
        for b in buckets(r, by) {
            groups.entry(b).or_default().push(r);
        }
    }
    let mut points: Vec<Point> =
        groups.into_iter().map(|(label, rows)| Point { value: measure(&s.metric, &rows), label }).collect();
    let order = s.sort.unwrap_or(SortOrder::Auto);
    match order {
        SortOrder::Auto => {
            if by != "week" && by != "month" {
                points.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.label.cmp(&b.label)));
            }
        }
        SortOrder::Desc => {
            points.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.label.cmp(&b.label)));
        }
        SortOrder::Asc => {
            points.sort_by(|a, b| a.value.total_cmp(&b.value).then_with(|| a.label.cmp(&b.label)));
        }
        SortOrder::LabelAsc => {
            points.sort_by(|a, b| a.label.cmp(&b.label));
        }
        SortOrder::LabelDesc => {
            points.sort_by(|a, b| b.label.cmp(&a.label));
        }
    }
    // Rows without a value come last, whatever their count.
    points.sort_by_key(|p| p.label == NONE);
    if let Some(lim) = s.limit {
        points.truncate(lim);
    }
    points
}

/// What `evaluate` is given: a merged library and calendar, and when.
#[derive(Deserialize)]
pub struct Evaluate {
    pub library: Vec<FromPlugin<Item>>,
    pub calendar: Vec<FromPlugin<CalendarEntry>>,
    pub now: DateTime<Utc>,
}

/// One template, and what it shows over [`Evaluate`]'s rows.
#[derive(Serialize)]
pub struct Evaluated {
    pub spec: ReportSpec,
    pub result: ReportResult,
}

/// Every template run over `over`: what the static demo shows.
pub fn evaluate(over: &Evaluate) -> Vec<Evaluated> {
    templates()
        .into_iter()
        .map(|spec| Evaluated { result: run(&spec, &over.library, &over.calendar, over.now), spec })
        .collect()
}

/// The reports every user starts with: about any media type.
pub fn templates() -> Vec<ReportSpec> {
    let series = |source, group_by: Option<&str>| Series {
        label: None,
        source,
        metric: Metric::Count,
        group_by: group_by.map(str::to_owned),
        filters: vec![],
        sort_by: None,
        sort: None,
        limit: None,
        columns: vec![],
    };
    let template = |name: &str, description: &str, time_range, series, render| ReportSpec {
        name: name.into(),
        description: Some(description.into()),
        builtin: true,
        media_type: None,
        time_range,
        series: vec![series],
        render,
    };
    vec![
        template(
            "Library by media type",
            "How much of each kind of media the library holds",
            TimeRange::default(),
            Series { label: Some("Items".into()), ..series(Source::Library, Some("media_type")) },
            Render::Bar,
        ),
        template(
            "In the library or wanted",
            "What's on hand, and what's still wanted",
            TimeRange::default(),
            Series { label: Some("Items".into()), ..series(Source::Library, Some("available")) },
            Render::Donut,
        ),
        template(
            "Upcoming releases",
            "Next 30 days of calendar entries as a live list",
            TimeRange::Next { days: 30 },
            Series {
                label: Some("Upcoming".into()),
                metric: Metric::Rows,
                sort_by: Some("at".into()),
                sort: Some(SortOrder::Asc),
                limit: Some(15),
                columns: vec!["title".into(), "media_type".into(), "label".into(), "at".into()],
                ..series(Source::Calendar, None)
            },
            Render::List,
        ),
        template(
            "Wanted items",
            "Titles tracked across plugins that are not yet in the library",
            TimeRange::default(),
            Series {
                label: Some("Wanted".into()),
                metric: Metric::Rows,
                filters: vec![Condition { field: "available".into(), op: Op::Eq, value: "no".into() }],
                sort_by: Some("title".into()),
                sort: Some(SortOrder::Asc),
                limit: Some(25),
                columns: vec!["title".into(), "media_type".into(), "plugin".into(), "year".into()],
                ..series(Source::Library, None)
            },
            Render::Table,
        ),
        template(
            "Coming up by week",
            "Calendar entries per week, the next twelve weeks",
            TimeRange::Next { days: 84 },
            Series { label: Some("Entries".into()), ..series(Source::Calendar, Some("week")) },
            Render::Area,
        ),
        template(
            "Coming up by media type",
            "The next month's calendar entries, by kind of media",
            TimeRange::Next { days: 30 },
            Series { label: Some("Entries".into()), ..series(Source::Calendar, Some("media_type")) },
            Render::Column,
        ),
        template(
            "Library totals",
            "Headline count of everything in your library",
            TimeRange::default(),
            Series { label: Some("Total items".into()), ..series(Source::Library, None) },
            Render::Stat,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::item;
    use serde_json::json;

    use super::*;

    #[test]
    fn every_template_is_evaluated_over_what_its_given() {
        let over = Evaluate {
            library: vec![item("p", "book", "A", true, json!({})), item("p", "film", "B", false, json!({}))],
            calendar: vec![],
            now: "2026-11-24T00:00:00Z".parse().unwrap(),
        };
        let all = evaluate(&over);
        assert_eq!(all.len(), templates().len());
        let by_type = all.iter().find(|e| e.spec.series[0].group_by.as_deref() == Some("media_type")).unwrap();
        assert_eq!(by_type.result, run(&by_type.spec, &over.library, &over.calendar, over.now));
        assert_eq!(by_type.result.series[0].points.len(), 2);
    }

    fn entry(media_type: &str, title: &str, at: &str) -> FromPlugin<CalendarEntry> {
        FromPlugin {
            plugin: "p".into(),
            item: CalendarEntry {
                content_rating: None,
                id: title.into(),
                media_type: media_type.into(),
                title: title.into(),
                subtitle: None,
                label: "Out".into(),
                at: format!("{at}T00:00:00Z").parse().unwrap(),
                all_day: true,
                available: false,
                image: None,
                link: None,
                ..Default::default()
            },
        }
    }

    fn now() -> DateTime<Utc> {
        "2026-11-24T12:00:00Z".parse().unwrap()
    }

    fn library() -> Vec<FromPlugin<Item>> {
        vec![
            item("b", "book", "A", true, json!({"genre": ["Fantasy", "Nordic"], "rating": 8.0, "year": 2019})),
            item("b", "book", "B", true, json!({"genre": ["Fantasy"], "rating": 7.0, "year": 2024})),
            item("b", "book", "C", false, json!({"genre": [], "year": 2026})),
            item("m", "movie", "D", true, json!({"rating": 6.5})),
        ]
    }

    fn spec(series: Vec<Series>) -> ReportSpec {
        ReportSpec {
            name: "t".into(),
            description: None,
            builtin: false,
            media_type: None,
            time_range: TimeRange::default(),
            series,
            render: Render::Bar,
        }
    }

    fn one(source: Source, metric: Metric, group_by: Option<&str>, filters: Vec<Condition>) -> Series {
        Series {
            label: None,
            source,
            metric,
            group_by: group_by.map(str::to_owned),
            filters,
            sort_by: None,
            sort: None,
            limit: None,
            columns: vec![],
        }
    }

    #[test]
    fn a_rows_columns_are_the_ones_asked_for_else_the_telling_ones_first() {
        let row = |fields: Value| dataset_row("p", &serde_json::from_value(fields).unwrap());
        let cols = |rows: &[Row], preferred: &[&str]| {
            let rows: Vec<&Row> = rows.iter().collect();
            infer_columns(&rows, &preferred.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
        };
        let a = row(json!({ "zeta": 1, "status": "up", "title": "A", "link": "x", "subtitle": "y", "size": 2 }));
        // A telling field any row has counts, in its own order.
        let b = row(json!({ "node": "n1", "at": "2026-11-24" }));
        for (rows, preferred, want) in [
            (vec![], vec![], vec![]),
            (vec![row(json!({ "title": "A" }))], vec!["size", "title"], vec!["size", "title"]),
            (vec![a, b], vec![], vec!["title", "node", "status", "at", "plugin", "size"]),
            (vec![row(json!({ "b": 1, "a": 2, "link": "x" }))], vec![], vec!["a", "b", "plugin"]),
            (
                vec![row(json!({ "c1": 1, "c2": 1, "c3": 1, "c4": 1, "c5": 1, "c6": 1, "c7": 1 }))],
                vec![],
                vec!["c1", "c2", "c3", "c4", "c5", "c6"],
            ),
        ] {
            assert_eq!(cols(&rows, &preferred), want, "{preferred:?}");
        }
    }

    #[test]
    fn rows_metric_sorts_limits_and_infers_columns() {
        let mut s = spec(vec![Series {
            sort_by: Some("rating".into()),
            sort: Some(SortOrder::Desc),
            limit: Some(2),
            columns: vec!["title".into(), "rating".into(), "year".into()],
            ..one(Source::Library, Metric::Rows, None, vec![])
        }]);
        s.render = Render::List;
        let r = run(&s, &library(), &[], now());
        assert_eq!(r.render, Render::List);
        assert_eq!(r.columns, ["title", "rating", "year"]);
        assert_eq!(r.rows.len(), 2);
        assert_eq!(r.rows[0]["title"], "A");
        assert_eq!(r.rows[1]["title"], "B");
        assert_eq!(points(&r), [("A".into(), 8.0), ("B".into(), 7.0)]);
    }

    fn points(r: &ReportResult) -> Vec<(String, f64)> {
        r.series[0].points.iter().map(|p| (p.label.clone(), p.value)).collect()
    }

    #[test]
    fn counts_group_by_any_field_and_a_tagged_row_counts_in_each_tag() {
        let r = run(&spec(vec![one(Source::Library, Metric::Count, Some("genre"), vec![])]), &library(), &[], now());
        assert_eq!(points(&r), [("Fantasy".into(), 2.0), ("Nordic".into(), 1.0), ("(none)".into(), 2.0)]);
        let r =
            run(&spec(vec![one(Source::Library, Metric::Count, Some("media_type"), vec![])]), &library(), &[], now());
        assert_eq!(points(&r), [("book".into(), 3.0), ("movie".into(), 1.0)]);
        assert_eq!(r.series[0].label, "Count (library)");
    }

    #[test]
    fn sums_averages_and_filters() {
        let avg = Metric::Average { field: "rating".into() };
        let r = run(&spec(vec![one(Source::Library, avg, None, vec![])]), &library(), &[], now());
        assert_eq!(points(&r), [(String::new(), 7.17)]);
        let books = Condition { field: "media_type".into(), op: Op::Eq, value: "Book".into() };
        let recent = Condition { field: "year".into(), op: Op::Gt, value: "2020".into() };
        let r = run(
            &spec(vec![one(Source::Library, Metric::Count, None, vec![books.clone(), recent])]),
            &library(),
            &[],
            now(),
        );
        assert_eq!(points(&r), [(String::new(), 2.0)]);
        let not_fantasy = Condition { field: "genre".into(), op: Op::Ne, value: "fantasy".into() };
        let r = run(
            &spec(vec![one(Source::Library, Metric::Count, None, vec![books, not_fantasy])]),
            &library(),
            &[],
            now(),
        );
        assert_eq!(points(&r), [(String::new(), 1.0)]);
        let sum = Metric::Sum { field: "year".into() };
        let wanted = Condition { field: "available".into(), op: Op::In, value: "no, maybe".into() };
        let r = run(&spec(vec![one(Source::Library, sum, None, vec![wanted])]), &library(), &[], now());
        assert_eq!(points(&r), [(String::new(), 2026.0)]);
    }

    #[test]
    fn the_calendar_counts_its_window_by_week_in_order() {
        let cal = vec![
            entry("book", "x", "2026-11-25"),
            entry("book", "y", "2026-11-27"),
            entry("movie", "z", "2026-12-08"),
            entry("book", "past", "2026-11-01"),
            entry("book", "far", "2027-06-01"),
        ];
        let mut s = spec(vec![one(Source::Calendar, Metric::Count, Some("week"), vec![])]);
        s.time_range = TimeRange::Next { days: 30 };
        assert_eq!(points(&run(&s, &[], &cal, now())), [("2026-11-23".into(), 2.0), ("2026-12-07".into(), 1.0)]);
        s.series[0].group_by = Some("month".into());
        assert_eq!(points(&run(&s, &[], &cal, now())), [("2026-11".into(), 2.0), ("2026-12".into(), 1.0)]);
        s.time_range = TimeRange::Last { days: 30 };
        assert_eq!(points(&run(&s, &[], &cal, now())), [("2026-11".into(), 1.0)]);
    }

    #[test]
    fn templates_read_back_and_run() {
        for t in templates() {
            let back: ReportSpec = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
            assert_eq!(back, t);
            assert!(back.builtin);
            assert_eq!(run(&t, &library(), &[], now()).series.len(), 1);
        }
    }

    #[test]
    fn dataset_sources_round_trip_and_run_queries() {
        let src = Source::Dataset { plugin: "metrics-src".into(), id: "hosts".into() };
        let encoded = serde_json::to_value(&src).unwrap();
        assert_eq!(encoded, json!("dataset:metrics-src:hosts"));
        let decoded: Source = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, src);
        assert!(serde_json::from_value::<Source>(json!("dataset:broken")).is_err());
        assert!(serde_json::from_value::<Source>(json!("dataset::id")).is_err());
        assert!(serde_json::from_value::<Source>(json!("dataset:p:")).is_err());

        let mut datasets = BTreeMap::new();
        datasets.insert(
            ("metrics-src".into(), "hosts".into()),
            vec![
                serde_json::from_value(json!({"group": "a", "name": "h1", "load": 40.0, "at": "2026-11-24"})).unwrap(),
                serde_json::from_value(json!({"group": "a", "name": "h2", "load": 60.0, "at": "2026-11-25"})).unwrap(),
                serde_json::from_value(json!({"group": "b", "name": "h3", "load": 10.0, "at": "2026-12-03"})).unwrap(),
            ],
        );

        let s = spec(vec![
            one(src.clone(), Metric::Average { field: "load".into() }, Some("group"), vec![]),
            one(
                src,
                Metric::Count,
                Some("month"),
                vec![Condition { field: "load".into(), op: Op::Gt, value: "20".into() }],
            ),
        ]);
        assert_eq!(s.dataset_sources(), vec![("metrics-src".into(), "hosts".into())]);
        let r = run_with_datasets(&s, &[], &[], &datasets, &Declared::default(), now());
        assert_eq!(points(&r), [("a".into(), 50.0), ("b".into(), 10.0)]);
        assert_eq!(r.series[0].label, "Average load (hosts)");
        assert_eq!(
            r.series[1].points.iter().map(|p| (p.label.clone(), p.value)).collect::<Vec<_>>(),
            [("2026-11".into(), 2.0)]
        );
    }

    #[test]
    fn a_value_says_the_kind_its_field_is_declared_of() {
        let src = Source::Dataset { plugin: "store".into(), id: "shelves".into() };
        let rows = vec![
            serde_json::from_value(json!({"room": "a", "name": "one", "size_bytes": 2048, "count": 3})).unwrap(),
            serde_json::from_value(json!({"room": "b", "name": "two", "size_bytes": 1024, "count": 1})).unwrap(),
        ];
        let datasets = BTreeMap::from([(("store".to_owned(), "shelves".to_owned()), rows)]);
        let kinds = BTreeMap::from([("size_bytes".to_owned(), FieldKind::Bytes), ("count".into(), FieldKind::Number)]);
        let declared =
            Declared { datasets: BTreeMap::from([(("store".into(), "shelves".into()), kinds)]), ..Default::default() };
        let total = |field: &str| one(src.clone(), Metric::Sum { field: field.into() }, Some("room"), vec![]);
        let listed = Series {
            columns: vec!["name".into(), "size_bytes".into()],
            ..one(src.clone(), Metric::Rows, None, vec![])
        };
        let s = spec(vec![listed, total("size_bytes"), total("count"), one(src.clone(), Metric::Count, None, vec![])]);
        let r = run_with_datasets(&s, &[], &[], &datasets, &declared, now());
        let said: Vec<Option<FieldKind>> = r.series.iter().map(|s| s.kind).collect();
        assert_eq!(said, [Some(FieldKind::Bytes), Some(FieldKind::Bytes), Some(FieldKind::Number), None]);
        assert_eq!(r.kinds, BTreeMap::from([("size_bytes".into(), FieldKind::Bytes)]));
        let undeclared = run_with_datasets(&s, &[], &[], &datasets, &Declared::default(), now());
        assert!(undeclared.series.iter().all(|s| s.kind.is_none()) && undeclared.kinds.is_empty());
    }
}
