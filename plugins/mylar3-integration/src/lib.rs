//! palantarr-plugin-mylar3-integration: offers a Mylar3's comic series as the
//! `comic` media type: its library (each series with its issues), a
//! calendar of its issues' on-sale dates, search through Mylar3's ComicVine
//! lookup, requests that add a series, its history, removing a series and
//! searching again for an issue with a problem.
//!
//! Mylar3's API is one endpoint, `/api?apikey=…&cmd=…`. Most commands answer
//! `{"success": …, "data" | "error": …}`; some (`findComic`) answer the data
//! bare. A series' id is its ComicVine volume id, which Mylar3 keys it by.
//! Its cover is Mylar3's copy (`getArt`), streamed through `/v1/images`
//! (`series/<id>`).

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use palantarr_comic_series::{Series as ComicSeries, prelude::*};
use palantarr_sdk::{ImageSize, image_ref, runtime::ImageResponse};
use palantarr_titles::media_type::COMIC;
use serde::Deserialize;

const PLUGIN_ID: &str = "mylar3-integration";
/// The image reference a series' cover is named by: `series/<id>`.
const COVER_REF: &str = "series/";

/// A speech bubble, as a `data:` URL, in a grey that reads on light and dark.

#[derive(Default)]
pub struct Mylar3 {
    http: http::Client,
    /// What its searches found lately.
    found: palantarr_comic_series::Found,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Mylar3 URL", SettingKind::Url)
            .example("http://mylar3:8090")
            .required()
            .describe("Mylar3 as the plugin reaches it, with its HTTP root if it has one, e.g. http://mylar3:8090"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Mylar3: Settings, Web Interface, API (enable it, then generate a key)"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://mylar.example")
            .describe("Mylar3 as a browser reaches it, for links"),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("apiKey")
}

/// What a command answered: the envelope's data, or the answer itself when
/// it came bare. A failure envelope is Mylar3's error message.
fn unwrap(v: Value) -> Result<Value, PluginError> {
    match v.get("success").and_then(Value::as_bool) {
        Some(true) => Ok(v.get("data").cloned().unwrap_or(Value::Null)),
        Some(false) => {
            let msg = v["error"]["message"].as_str().or_else(|| v["error"].as_str()).unwrap_or("it failed");
            Err(PluginError::Upstream(format!("Mylar3: {msg}")))
        }
        None => Ok(v),
    }
}

/// A series, as `getIndex` lists it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Series {
    id: String,
    name: String,
    #[serde(rename = "imageURL")]
    image_url: Option<String>,
    /// Active, Paused, Loading, Error.
    status: Option<String>,
    publisher: Option<String>,
    year: Option<String>,
    #[serde(default, deserialize_with = "lenient_u32")]
    total_issues: u32,
}

impl Series {
    /// What a comic series shows of it, with `issues` its issues.
    fn series<'s>(&'s self, issues: &[Issue]) -> ComicSeries<'s> {
        let have = issues.iter().filter(|i| i.on_hand()).count();
        ComicSeries {
            title: &self.name,
            publisher: self.publisher.as_deref(),
            year: self.year.as_deref().and_then(|y| y.trim().parse().ok()).filter(|y| *y > 0),
            issues: Some(self.total_issues.max(issues.len() as u32).into()),
            have: Some(have as i64),
            monitored: palantarr_comic_series::watched(self.status.as_deref()),
        }
    }
}

/// An issue, as `getComic` lists them.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    id: String,
    name: Option<String>,
    number: Option<String>,
    release_date: Option<String>,
    issue_date: Option<String>,
    status: Option<String>,
}

impl Issue {
    /// On hand: Mylar3 has its file (or archived it).
    fn on_hand(&self) -> bool {
        matches!(self.status.as_deref(), Some("Downloaded" | "Archived"))
    }

    /// When it goes on sale: the store date, else the cover date when that's a
    /// whole date (cover dates are often `YYYY-MM-00`).
    fn on_sale(&self) -> Option<NaiveDate> {
        [&self.release_date, &self.issue_date]
            .into_iter()
            .flatten()
            .find_map(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok())
    }

    fn part(&self) -> ItemPart {
        let number = self.number.as_deref().unwrap_or("").trim();
        let label = match self.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => format!("#{number} {n}"),
            None => format!("#{number}"),
        };
        ItemPart {
            id: brokered::issue_part(&self.id),
            label,
            kind: Some("issue".into()),
            available: self.on_hand(),
            released: self.on_sale().map(|d| d.to_string()),
            ..Default::default()
        }
        .numbered(number)
    }
}

/// `getComic`'s answer.
#[derive(Debug, Default, Deserialize)]
struct ComicDetail {
    #[serde(default)]
    issues: Vec<Issue>,
}

/// A search result, as `findComic` lists them.
#[derive(Debug, Deserialize)]
struct Found {
    comicid: Value,
    name: String,
    comicyear: Option<Value>,
    #[serde(default)]
    issues: Option<Value>,
    publisher: Option<String>,
    deck: Option<String>,
    description: Option<String>,
    /// "No", or how Mylar3 has it.
    haveit: Option<Value>,
}

/// A `snatched` row, as `getHistory` lists them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Snatched {
    #[serde(rename = "IssueID")]
    issue_id: Option<String>,
    comic_name: Option<String>,
    #[serde(rename = "Issue_Number")]
    issue_number: Option<String>,
    date_added: Option<String>,
    status: Option<String>,
    provider: Option<String>,
}

/// A count Mylar3 may give as a number or as text.
fn lenient_u32<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_u64().unwrap_or(0) as u32,
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    })
}

fn text(v: &Option<Value>) -> Option<String> {
    match v.as_ref()? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A series' cover, as its own image reference: Mylar3's copy, streamed.
fn cover_ref(id: &str) -> String {
    image_ref(format!("{COVER_REF}{id}"))
}

/// The series a cover reference names: a ComicVine volume id; `None` for
/// another reference.
fn covered(reference: &str) -> Option<&str> {
    reference.strip_prefix(COVER_REF).filter(|id| !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit()))
}

fn series_link(public_url: Option<&str>, id: &str) -> Option<String> {
    public_url.map(|base| format!("{base}/comicDetails?ComicID={id}"))
}

/// A series as an item: available once any issue is on hand, with its
/// issues as parts (newest first, as Mylar3 lists them).
fn item(s: &Series, issues: &[Issue], public_url: Option<&str>) -> Item {
    let series = s.series(issues);
    Item {
        id: s.id.clone(),
        media_type: COMIC.into(),
        title: s.name.clone(),
        subtitle: series.subtitle(),
        image: s.image_url.as_ref().map(|_| cover_ref(&s.id)),
        link: series_link(public_url, &s.id),
        available: series.have.is_some_and(|n| n > 0),
        fields: series.fields(),
        parts: issues.iter().map(Issue::part).collect(),
        external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), s.id.clone())]),
        ..Default::default()
    }
}

/// A series' issues going on sale in `[start, end]`, as calendar entries.
fn entries(
    s: &Series,
    issues: &[Issue],
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Vec<CalendarEntry> {
    issues
        .iter()
        .filter_map(|i| {
            let day = i.on_sale().filter(|d| (start..=end).contains(d))?;
            Some(CalendarEntry {
                id: i.id.clone(),
                media_type: COMIC.into(),
                title: format!("{} #{}", s.name, i.number.as_deref().unwrap_or("").trim()),
                subtitle: i.name.clone().filter(|n| !n.trim().is_empty()),
                label: "On sale".into(),
                available: i.on_hand(),
                image: s.image_url.as_ref().map(|_| cover_ref(&s.id)),
                link: series_link(public_url, &s.id),
                ..CalendarEntry::all_day(day)
            })
        })
        .collect()
}

/// A search result as an item, and whether Mylar3 has it.
fn found_item(f: &Found, public_url: Option<&str>) -> Option<SearchResult> {
    let id = text(&Some(f.comicid.clone()))?;
    let in_library = text(&f.haveit).is_some_and(|h| !h.eq_ignore_ascii_case("no"));
    let series = ComicSeries {
        title: &f.name,
        publisher: f.publisher.as_deref(),
        year: text(&f.comicyear).and_then(|y| y.parse().ok()),
        issues: text(&f.issues).and_then(|n| n.parse::<u32>().ok()).map(i64::from),
        ..ComicSeries::default()
    };
    let overview = f.deck.clone().filter(|d| !d.trim().is_empty()).or_else(|| f.description.clone());
    Some(SearchResult {
        item: Item {
            id: id.clone(),
            media_type: COMIC.into(),
            title: f.name.clone(),
            subtitle: series.subtitle(),
            overview: overview.filter(|o| !o.trim().is_empty()),
            // ComicVine's cover is ComicVine's to give, by its id, until Mylar3 has it.
            image: in_library.then(|| cover_ref(&id)),
            link: in_library.then(|| series_link(public_url, &id)).flatten(),
            fields: series.fields(),
            external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), id)]),
            ..Default::default()
        },
        in_library,
    })
}

/// A request's standing from a series' issues: available with every issue
/// on hand, else on its way.
fn status_of(issues: &[Issue]) -> RequestStatus {
    if !issues.is_empty() && issues.iter().all(Issue::on_hand) {
        RequestStatus::Available
    } else {
        RequestStatus::Approved
    }
}

fn map_snatched(r: Snatched) -> Option<HistoryEntry> {
    let event_type = match r.status.as_deref()? {
        "Snatched" => "grabbed",
        "Post-Processed" | "Downloaded" => "imported",
        "Failed" => "failed",
        _ => return None,
    };
    // Mylar3 writes the server's local time without a zone: read as UTC.
    let at = NaiveDateTime::parse_from_str(r.date_added.as_deref()?.trim(), "%Y-%m-%d %H:%M:%S").ok()?;
    let name = r.comic_name.unwrap_or_default();
    let number = r.issue_number.unwrap_or_default();
    Some(HistoryEntry {
        id: format!("{}-{}", r.issue_id.unwrap_or_default(), at.and_utc().timestamp()),
        title: format!("{name} #{number}").trim().to_owned(),
        media_type: Some(COMIC.into()),
        event_type: event_type.into(),
        at: at.and_utc(),
        quality: None,
        details: r.provider.filter(|p| !p.is_empty()).map(|p| format!("via {p}")),
        disagrees: vec![],
    })
}

impl Mylar3 {
    /// Sends a command with its parameters: its answer, if Mylar3 took it.
    async fn send(&self, c: &Config, cmd: &str, params: &[(&str, &str)]) -> Result<http::Response, PluginError> {
        let mut query: Vec<(&str, &str)> = vec![("apikey", c.key.as_str()), ("cmd", cmd)];
        query.extend_from_slice(params);
        let res = self
            .http
            .get(format!("{}/api", c.url))
            .query_pairs(&query)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("can't reach Mylar3: {e}")))?;
        if !res.is_success() {
            return Err(PluginError::Upstream(format!("Mylar3 answered HTTP {}", res.status())));
        }
        Ok(res)
    }

    /// Runs a command with its parameters.
    async fn cmd<T: DeserializeOwned>(&self, c: &Config, cmd: &str, params: &[(&str, &str)]) -> Result<T, PluginError> {
        let res = self.send(c, cmd, params).await?;
        let body: Value = res.json().map_err(|e| PluginError::Upstream(format!("Mylar3's answer isn't JSON: {e}")))?;
        serde_json::from_value(unwrap(body)?)
            .map_err(|e| PluginError::Upstream(format!("unexpected answer to {cmd}: {e}")))
    }

    async fn index(&self, c: &Config) -> Result<Vec<Series>, PluginError> {
        self.cmd(c, "getIndex", &[]).await
    }

    async fn comic(&self, c: &Config, id: &str) -> Result<ComicDetail, PluginError> {
        self.cmd(c, "getComic", &[("id", id)]).await
    }

    /// Every series with its issues, read a few at a time. A series whose
    /// issues can't be read fails the answer.
    async fn with_issues(&self, c: &Config, series: Vec<Series>) -> Result<Vec<(Series, Vec<Issue>)>, PluginError> {
        read_each(series.into_iter().map(|s| async move {
            let issues = self.comic(c, &s.id).await?.issues;
            Ok((s, issues))
        }))
        .await
    }
}

/// Mylar3's brokered capabilities: its history, removing a series, and
/// searching again for an issue (`queueIssue`: wanted, and searched for).
/// It lists no downloads, and searches for one series' issues only with
/// everything wanted (`forceSearch`), so a whole series' problem isn't its.
#[async_trait]
impl Manager for Mylar3 {
    const PLUGIN: &'static str = PLUGIN_ID;
    const NAME: &'static str = "Mylar3";

    async fn history(&self, c: &Config, asked: HistoryRequest) -> Result<HistoryPage, PluginError> {
        let rows: Vec<Snatched> = self.cmd(c, "getHistory", &[]).await?;
        Ok(asked.answer(rows.into_iter().filter_map(map_snatched)))
    }

    async fn held(&self, c: &Config, item_id: &str) -> Result<Option<Held>, PluginError> {
        let found = self.index(c).await?.into_iter().find(|s| s.id == item_id);
        Ok(found.map(|s| Held { id: s.id, title: s.name }))
    }

    async fn delete(&self, c: &Config, held: &Held, delete_files: bool) -> Result<(), PluginError> {
        let directory = if delete_files { "true" } else { "false" };
        self.cmd::<Value>(c, "delComic", &[("id", &held.id), ("directory", directory)]).await.map(drop)
    }

    async fn search_again(&self, c: &Config, held: &Held, issue: Option<&str>) -> Result<Option<String>, PluginError> {
        let Some(issue) = issue else { return Ok(None) };
        // It answers `OK` bare, once it's searched.
        self.send(c, "queueIssue", &[("id", issue)]).await?;
        Ok(Some(format!("{} (issue {issue})", held.title)))
    }
}

#[async_trait]
impl Datasets for Mylar3 {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "series" {
            return Err(PluginError::Unsupported);
        }
        let all = self.with_issues(c, self.index(c).await?).await?;
        let rows = all
            .iter()
            .map(|(s, issues)| {
                let mut row = s.series(issues).row();
                row.insert("status".into(), json!(s.status.as_deref().unwrap_or("")));
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for Mylar3 {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        if r.media_type != COMIC {
            return Err(PluginError::BadRequest(format!("Mylar3 has comics, not {}", r.media_type)));
        }
        let id = palantarr_comic_series::volume_id(&r.item_id);
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(PluginError::BadRequest(format!("{} is not a ComicVine volume id", r.item_id)));
        }
        if self.index(c).await?.iter().any(|s| s.id == id) {
            let issues = self.comic(c, id).await?.issues;
            let status = status_of(&issues);
            let message =
                if status == RequestStatus::Available { "Already in Mylar3" } else { "Already wanted in Mylar3" };
            return Ok(RequestOutcome { status, message: Some(message.into()) });
        }
        let _: Value = self.cmd(c, "addComic", &[("id", id)]).await?;
        palantarr_sdk::log::info!(series = id; "added to Mylar3");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Mylar3".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let index = self.index(c).await?;
        let mut out = vec![];
        for item in items {
            if item.media_type != COMIC || !index.iter().any(|s| s.id == item.item_id) {
                continue;
            }
            let issues = self.comic(c, &item.item_id).await?.issues;
            out.push(ItemStatus { status: status_of(&issues), item, ..Default::default() });
        }
        Ok(out)
    }
}

#[async_trait]
impl Views for Mylar3 {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(COMIC) {
            return Ok(vec![]);
        }
        let all = self.with_issues(c, self.index(c).await?).await?;
        let base = c.public_url.as_deref();
        Ok(all.iter().map(|(s, issues)| item(s, issues, base)).collect())
    }

    /// A series' cover, for `series/<id>`: Mylar3's copy (`getArt`); `None`
    /// for another reference, or when Mylar3 answers that it has none.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = covered(reference) else {
            return Ok(None);
        };
        let res = self.send(c, "getArt", &[("id", id)]).await?;
        if !res.header("content-type").is_some_and(|t| t.starts_with("image/")) {
            return Ok(None);
        }
        ImageResponse::passed_on(res, "image/jpeg")
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        match q.typed_for(COMIC) {
            None => Ok(Vec::new()),
            Some(typed) => {
                let found: Vec<Found> = self.cmd(c, "findComic", &[("name", typed)]).await?;
                Ok(self.found.keep(found.iter().filter_map(|f| found_item(f, c.public_url.as_deref())).collect()))
            }
        }
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != COMIC {
            return Ok(None);
        }
        let id = palantarr_comic_series::volume_id(id);
        match self.index(c).await?.iter().find(|s| s.id == id) {
            Some(s) => Ok(Some(item(s, &self.comic(c, id).await?.issues, c.public_url.as_deref()))),
            None => Ok(self.found.get(COMIC, id)),
        }
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let all = self.with_issues(c, self.index(c).await?).await?;
        Ok(all.iter().flat_map(|(s, issues)| entries(s, issues, q.start, q.end, c.public_url.as_deref())).collect())
    }
}

impl Configured for Mylar3 {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Integration for Mylar3 {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Manager],
            id: PLUGIN_ID.into(),
            name: "Mylar3".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![series_type(COMIC, "Comics", palantarr_sdk::icon::SPEECH, fields())],
            offers: [palantarr_comic_series::offers(), brokered::offers::<Mylar3>()].concat(),
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Mylar3 reachable".into() }],
            datasets: vec![Dataset {
                id: "series".into(),
                label: "Mylar3 series".into(),
                description: Some("Comic series in Mylar3 with publisher, status and issues on hand.".into()),
                fields: dataset_fields("Series", [Field::status()]),
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "mylar3-missing-by-publisher".into(),
                name: "Missing comic issues by publisher".into(),
                description: Some("Issues Mylar3 doesn't have yet, per publisher.".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Missing issues",
                        "source": "dataset:mylar3-integration:series",
                        "metric": { "kind": "sum", "field": "issues_missing" },
                        "group_by": "publisher",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("Mylar3", "Mylar3 adds your comic series to palantarr and lets you request new ones."),
                Doc::administering("Mylar3", "Comics in palantarr, from Mylar3."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.cmd::<Value>(c, "getVersion", &[]).await, |v| {
            match v["current_version"].as_str().filter(|s| !s.is_empty()) {
                Some(version) => format!("Mylar3 {version}"),
                None => "Mylar3 answers".into(),
            }
        })
    }
}

#[async_trait]
impl Brokered for Mylar3 {
    async fn capability(&self, c: &Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        brokered::answer(self, c, capability, payload).await
    }
}

impl Artwork for Mylar3 {}
impl Assets for Mylar3 {}
impl Watching for Mylar3 {}
impl Arrivals for Mylar3 {}
impl Jobs for Mylar3 {}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Mylar3>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{Json, Router, extract::Query, response::IntoResponse, routing::get};

    use palantarr_sdk::sync::Locked as _;

    use super::*;
    use palantarr_sdk::testing::everyones_library;

    fn index() -> Value {
        json!([
            { "id": "18166", "name": "Saga", "imageURL": "https://cv/saga.jpg", "status": "Active",
              "publisher": "Image", "year": "2012", "latestIssue": "66", "totalIssues": 3, "detailsURL": "https://cv/18166" },
            { "id": "4050", "name": "Paper Girls", "imageURL": null, "status": "Paused",
              "publisher": "Image", "year": "2015", "totalIssues": "2" }
        ])
    }

    fn saga_issues() -> Value {
        json!([
            { "id": "903", "name": "Chapter Sixty-Six", "number": "66", "releaseDate": "2026-12-09", "issueDate": "2027-01-00", "status": "Wanted" },
            { "id": "902", "name": null, "number": "2", "releaseDate": "", "issueDate": "2012-04-01", "status": "Downloaded" },
            { "id": "901", "name": "Chapter One", "number": "1", "releaseDate": "2012-03-14", "issueDate": "2012-03-00", "status": "Archived" }
        ])
    }

    /// A Mylar3: the envelope for most commands, bare data for findComic,
    /// a failure for a wrong key; it records adds and deletes.
    async fn fake(calls: Arc<Mutex<Vec<String>>>) -> String {
        let app = Router::new().route(
            "/api",
            get(move |Query(q): Query<BTreeMap<String, String>>| {
                let calls = calls.clone();
                async move {
                    let ok = |data: Value| Json(json!({ "success": true, "data": data }));
                    if q.get("apikey").map(String::as_str) != Some("k") {
                        return Json(json!({ "success": false, "error": { "code": 500, "message": "Incorrect API key" } }))
                            .into_response();
                    }
                    let id = q.get("id").cloned().unwrap_or_default();
                    // It marks the issue wanted, searches for it, and answers `OK` bare.
                    if q.get("cmd").map(String::as_str) == Some("queueIssue") {
                        calls.locked().push(format!("queue {id}"));
                        return "OK".into_response();
                    }
                    // Its copy of a series' cover, or why it has none.
                    if q.get("cmd").map(String::as_str) == Some("getArt") {
                        calls.locked().push(format!("art {id}"));
                        if id == "18166" {
                            return ([("content-type", "image/jpeg")], "saga.jpg").into_response();
                        }
                        return Json(json!({ "success": false, "error": { "code": 500, "message": "Failed to return a image" } }))
                            .into_response();
                    }
                    match q.get("cmd").map(String::as_str).unwrap_or("") {
                        "getIndex" => ok(index()),
                        "getComic" if id == "18166" => {
                            ok(json!({ "comic": [index()[0]], "issues": saga_issues(), "annuals": [] }))
                        }
                        "getComic" if id == "4050" => ok(json!({ "comic": [index()[1]], "issues": [
                            { "id": "811", "number": "1", "releaseDate": "2015-10-07", "status": "Downloaded" },
                            { "id": "812", "number": "2", "releaseDate": "2015-11-04", "status": "Downloaded" }
                        ], "annuals": [] })),
                        "findComic" => Json(json!([
                            { "comicid": "18166", "name": "Saga", "comicyear": "2012", "issues": "66", "publisher": "Image",
                              "comicimage": "https://cv/saga.jpg", "deck": "Star-crossed.", "haveit": "Active" },
                            { "comicid": 120000, "name": "Saga of the Swamp Thing", "comicyear": "1982", "issues": "64",
                              "publisher": "DC Comics", "comicimage": "https://cv/swamp.jpg", "description": "", "haveit": "No" }
                        ])),
                        "addComic" => {
                            calls.locked().push(format!("add {id}"));
                            ok(json!(format!("Successfully queued up addding id: {id}")))
                        }
                        "delComic" => {
                            let dir = q.get("directory").cloned().unwrap_or_default();
                            calls.locked().push(format!("del {id} {dir}"));
                            ok(json!("Successfully deleted"))
                        }
                        "getHistory" => ok(json!([
                            { "IssueID": "903", "ComicName": "Saga", "Issue_Number": "66", "DateAdded": "2026-12-10 08:30:00",
                              "Status": "Snatched", "Provider": "DDL", "ComicID": "18166" },
                            { "IssueID": "902", "ComicName": "Saga", "Issue_Number": "2", "DateAdded": "2026-12-01 10:00:00",
                              "Status": "Post-Processed", "ComicID": "18166" },
                            { "IssueID": "800", "ComicName": "Odd", "Issue_Number": "1", "DateAdded": "nonsense", "Status": "Snatched" }
                        ])),
                        "getVersion" => ok(json!({ "current_version": "v0.8.2", "install_type": "docker" })),
                        other => Json(json!({ "success": false, "error": { "code": 460, "message": format!("Unknown command: {other}") } })),
                    }
                    .into_response()
                }
            }),
        );
        palantarr_sdk::testing::serve(app).await
    }

    fn cfg(url: &str, key: &str) -> Config {
        Config { url: url.into(), key: key.into(), public_url: Some("https://mylar.example".into()) }
    }

    #[test]
    fn answers_come_in_an_envelope_or_bare() {
        assert_eq!(unwrap(json!({"success": true, "data": [1]})).unwrap(), json!([1]));
        assert_eq!(unwrap(json!([{"a": 1}])).unwrap(), json!([{"a": 1}]));
        let err = unwrap(json!({"success": false, "error": {"message": "API not enabled"}})).unwrap_err();
        assert!(err.to_string().contains("API not enabled"), "{err}");
    }

    #[test]
    fn an_issue_goes_on_sale_on_its_store_date_or_a_whole_cover_date() {
        let issues: Vec<Issue> = serde_json::from_value(saga_issues()).unwrap();
        assert_eq!(issues[0].on_sale(), NaiveDate::from_ymd_opt(2026, 12, 9));
        assert_eq!(issues[1].on_sale(), NaiveDate::from_ymd_opt(2012, 4, 1));
        let undated: Issue = serde_json::from_value(json!({"id": "1", "issueDate": "2027-01-00"})).unwrap();
        assert_eq!(undated.on_sale(), None);
        assert!(issues[2].on_hand() && issues[1].on_hand() && !issues[0].on_hand());
    }

    #[test]
    fn an_issue_between_two_others_keeps_its_place() {
        let half: Issue = serde_json::from_value(json!({ "id": "9", "number": "1.5" })).unwrap();
        let p = half.part();
        assert_eq!((p.label.as_str(), p.number, p.position), ("#1.5", None, Some(1.5)));
    }

    #[test]
    fn a_series_is_available_once_an_issue_is_on_hand_with_its_issues_as_parts() {
        let s: Vec<Series> = serde_json::from_value(index()).unwrap();
        let issues: Vec<Issue> = serde_json::from_value(saga_issues()).unwrap();
        let i = item(&s[0], &issues, Some("https://mylar.example"));
        assert_eq!((i.id.as_str(), i.media_type.as_str(), i.title.as_str()), ("18166", "comic", "Saga"));
        assert!(i.available);
        assert_eq!(i.subtitle.as_deref(), Some("Image · 2012"));
        assert_eq!(i.link.as_deref(), Some("https://mylar.example/comicDetails?ComicID=18166"));
        assert_eq!((i.fields["issues_total"].as_u64(), i.fields["issues_have"].as_u64()), (Some(3), Some(2)));
        assert_eq!(i.fields["publisher"], json!(["Image"]), "a tag");
        assert_eq!((&i.fields["monitored"], i.fields.get("status")), (&json!("monitored"), None), "Active, to Mylar3");
        assert_eq!(i.parts.len(), 3);
        assert_eq!(i.external_ids["comicvine"], "18166");
        assert_eq!(i.parts[0].label, "#66 Chapter Sixty-Six");
        assert_eq!(i.image.as_deref(), Some("plugin-image:series/18166"), "Mylar3's copy, streamed");
        assert_eq!(item(&s[1], &[], None).image, None, "Mylar3 has no cover for it");
        assert_eq!((i.parts[1].label.as_str(), i.parts[1].number), ("#2", Some(2)));
        let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
        // Tracked with nothing on hand isn't available.
        assert!(!item(&s[1], &[], None).available);
        assert_eq!(s[1].total_issues, 2);
    }

    #[test]
    fn history_maps_snatches_and_imports_and_skips_what_it_cant_date() {
        let rows: Vec<Snatched> = serde_json::from_value(json!([
            { "IssueID": "1", "ComicName": "Saga", "Issue_Number": "1", "DateAdded": "2026-12-10 08:30:00", "Status": "Snatched", "Provider": "DDL" },
            { "IssueID": "2", "ComicName": "Saga", "Issue_Number": "2", "DateAdded": "2026-12-10 09:00:00", "Status": "Post-Processed" },
            { "IssueID": "3", "DateAdded": "2026-12-10 09:00:00", "Status": "Something" },
            { "IssueID": "4", "DateAdded": "nonsense", "Status": "Snatched" }
        ]))
        .unwrap();
        let items: Vec<HistoryEntry> = rows.into_iter().filter_map(map_snatched).collect();
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].event_type.as_str(), items[0].title.as_str()), ("grabbed", "Saga #1"));
        assert_eq!(items[0].details.as_deref(), Some("via DDL"));
        assert_eq!(items[0].at.to_rfc3339(), "2026-12-10T08:30:00+00:00");
        assert_eq!(items[1].event_type, "imported");
    }

    #[test]
    fn its_manifest_is_valid() {
        palantarr_sdk::testing::requires(&Mylar3::default().manifest(), &["url", "apiKey"]);
    }

    #[tokio::test]
    async fn library_calendar_and_search_go_through_mylar3() {
        let url = fake(Arc::default()).await;
        let p = Mylar3::default();
        let c = cfg(&url, "k");

        let lib = everyones_library(&p.manifest(), || p.library(&c, LibraryQuery::default())).await;
        let got: Vec<(&str, bool)> = lib.iter().map(|i| (i.id.as_str(), i.available)).collect();
        assert_eq!(got, [("18166", true), ("4050", true)]);
        assert!(p.library(&c, LibraryQuery::of("book")).await.unwrap().is_empty());

        let entry = palantarr_sdk::testing::one_dated(&p, &c, CalendarQuery::month(2026, 12).unwrap()).await;
        assert_eq!((entry.title.as_str(), entry.label.as_str(), entry.available), ("Saga #66", "On sale", false));

        let found = p.search(&c, SearchQuery::new("saga")).await.unwrap();
        let got: Vec<(&str, bool)> = found.iter().map(|r| (r.item.id.as_str(), r.in_library)).collect();
        assert_eq!(got, [("18166", true), ("120000", false)]);
        assert!(found[1].item.link.is_none());
        assert_eq!(found[0].item.overview.as_deref(), Some("Star-crossed."));
        assert_eq!(entry.image.as_deref(), Some("plugin-image:series/18166"));
        assert_eq!(found[0].item.image.as_deref(), Some("plugin-image:series/18166"), "Mylar3's, once it's there");
        assert_eq!(found[1].item.image, None, "ComicVine's cover is ComicVine's to give, by its id");
    }

    #[tokio::test]
    async fn a_series_cover_is_streamed_from_mylar3s_copy() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let (p, c) = (Mylar3::default(), cfg(&url, "k"));

        let cover = p.image(&c, "series/18166", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((cover.content_type.as_str(), cover.body.as_slice()), ("image/jpeg", b"saga.jpg".as_slice()));
        // Mylar3 answers why it has no cover in JSON: no image.
        assert_eq!(p.image(&c, "series/4050", ImageSize::Card).await.unwrap(), None);
        // A reference names a series by its ComicVine id, and nothing else is asked.
        for other in ["series/../api", "series/", "series/1 2", "issue/903"] {
            assert_eq!(p.image(&c, other, ImageSize::Card).await.unwrap(), None, "{other}");
        }
        assert_eq!(calls.lock().unwrap().as_slice(), ["art 18166", "art 4050"]);
    }

    #[tokio::test]
    async fn a_series_whose_issues_cant_be_read_fails_the_answer() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.query.contains("cmd=getIndex") {
                Answer::json(json!({ "success": true, "data": index() }))
            } else if asked.query.contains("id=18166") {
                Answer::json(json!({ "success": false, "error": { "code": 500, "message": "database is locked" } }))
            } else {
                Answer::json(json!({ "success": true, "data": { "comic": [], "issues": [], "annuals": [] } }))
            }
        })
        .await;
        let (p, c) = (Mylar3::default(), cfg(up.url(), "k"));
        let lib = p.library(&c, LibraryQuery::default()).await;
        assert!(lib.is_err(), "a series' issues unread is a failure, not a series of none: {lib:?}");
        assert!(p.calendar(&c, CalendarQuery::month(2026, 12).unwrap()).await.is_err());
        assert!(p.dataset(&c, "series").await.is_err());
    }

    /// What a request is checked by: a series it has, or one its search
    /// found, says what it was shown with.
    #[tokio::test]
    async fn a_series_is_looked_up_from_mylar3_or_what_its_search_found() {
        let (p, c) = (Mylar3::default(), cfg(&fake(Arc::default()).await, "k"));
        assert!(p.manifest().offers(service::LOOKUP));
        let had = p.item(&c, COMIC, "18166").await.unwrap().unwrap();
        assert_eq!((had.title.as_str(), had.parts.len()), ("Saga", 3));
        assert_eq!(p.item(&c, COMIC, "120000").await.unwrap(), None);
        let found = p.search(&c, SearchQuery::new("saga")).await.unwrap().remove(1).item;
        assert_eq!(found.id, "120000");
        assert_eq!(p.item(&c, COMIC, "4050-120000").await.unwrap(), Some(found));
        assert_eq!(p.item(&c, "book", "18166").await.unwrap(), None);
    }

    #[tokio::test]
    async fn requests_add_only_whats_new_and_report_progress() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Mylar3::default();
        let c = cfg(&url, "k");

        let have = p.request(&c, ItemRef::new("comic", "18166")).await.unwrap();
        assert_eq!(have.status, RequestStatus::Approved, "Saga isn't complete");
        let done = p.request(&c, ItemRef::new("comic", "4050")).await.unwrap();
        assert_eq!(done.status, RequestStatus::Available);
        let added = p.request(&c, ItemRef::new("comic", "4050-120000")).await.unwrap();
        assert_eq!(added.status, RequestStatus::Approved);
        assert_eq!(calls.lock().unwrap().as_slice(), ["add 120000"]);
        assert!(p.request(&c, ItemRef::new("comic", "saga")).await.is_err());
        assert!(p.request(&c, ItemRef::new("book", "1")).await.is_err());

        let st = p.request_status(&c, vec![ItemRef::new("comic", "4050"), ItemRef::new("comic", "999")]).await.unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].status, RequestStatus::Available);
    }

    #[tokio::test]
    async fn a_problem_with_an_issue_queues_it_and_one_with_a_whole_series_isnt_handled() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Mylar3::default();
        let c = cfg(&url, "k");
        let report = |part: Option<&str>| json!({ "media_type": "comic", "item_id": "18166", "part": part, "message": "bad scan" });

        let issue = p.capability(&c, service::PROBLEM_REPORT, report(Some("issue-903"))).await.unwrap();
        assert_eq!((issue["handled"].clone(), issue["action"].clone()), (json!(true), json!("search_triggered")));
        assert_eq!(calls.lock().unwrap().as_slice(), ["queue 903"]);
        // Mylar3 searches for an issue, or for everything wanted: not for one series.
        let series = p.capability(&c, service::PROBLEM_REPORT, report(None)).await.unwrap();
        assert_eq!(
            (series["handled"].clone(), series["message"].clone()),
            (json!(false), json!("Mylar3 searches again only for an issue"))
        );
        let names: Vec<_> = p.manifest().offers.into_iter().map(|o| o.capability).collect();
        assert!(names.contains(&service::PROBLEM_REPORT.to_owned()) && !names.contains(&service::QUEUE.to_owned()));
    }

    #[tokio::test]
    async fn history_removal_dataset_and_the_check() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Mylar3::default();
        let c = cfg(&url, "k");

        let history = async |payload| p.capability(&c, service::HISTORY, payload).await;
        let h = history(json!({"event_type": "imported"})).await.unwrap();
        assert_eq!(h["items"].as_array().unwrap().len(), 1);
        // Mylar3 records no deletions: none, not an error.
        assert_eq!(history(json!({"event_type": "deleted"})).await.unwrap()["items"], json!([]));
        assert!(history(json!({"event_type": "renamed"})).await.is_err());
        assert_eq!(history(json!({"media_type": "book"})).await.unwrap()["items"], json!([]));
        // It lists no downloads.
        assert!(matches!(p.capability(&c, service::QUEUE, json!({})).await, Err(PluginError::Unsupported)));

        let remove = async |payload| p.capability(&c, service::MEDIA_REMOVE, payload).await;
        let rem = remove(json!({"media_type": "comic", "item_id": "4050", "delete_files": false})).await.unwrap();
        assert_eq!(rem["deleted_files"], false);
        assert_eq!(calls.lock().unwrap().as_slice(), ["del 4050 false"]);
        assert!(remove(json!({"media_type": "comic", "item_id": "1"})).await.is_err());
        assert!(matches!(
            remove(json!({"media_type": "book", "item_id": "4050"})).await,
            Err(PluginError::Unsupported)
        ));

        let ds = p.dataset(&c, "series").await.unwrap();
        assert_eq!((ds.rows[0]["issues_have"].as_u64(), ds.rows[0]["issues_missing"].as_u64()), (Some(2), Some(1)));

        let ok = p.check_upstream(&c).await;
        assert!(ok.ok && ok.message == "Mylar3 v0.8.2", "{ok:?}");
        let bad = p.check_upstream(&cfg(&url, "wrong")).await;
        assert!(!bad.ok && bad.message.contains("Incorrect API key"), "{bad:?}");
    }
}
