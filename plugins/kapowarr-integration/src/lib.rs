//! palantarr-plugin-kapowarr-integration: offers a Kapowarr's comic volumes
//! as the `comic` media type: its library, a calendar of its issues' release
//! dates, search through Kapowarr's ComicVine lookup, requests that add a
//! volume and search for it, its queue and history, removing a volume and
//! searching again for one with a problem.
//!
//! Kapowarr's API is under `/api`, keyed by `api_key`, and answers
//! `{"error": …, "result": …}`. A volume's item id is its ComicVine volume id
//! (what search and adds use); Kapowarr's own id is looked up from it. Covers
//! need the API key, so they're streamed through the plugin.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use palantarr_arr_client::files::{ArrFile, item_files};
use palantarr_comic_series::prelude::*;
use palantarr_sdk::{
    ImageSize,
    http::Method,
    image_ref,
    runtime::{ImageResponse, Upstream},
};
use palantarr_titles::media_type::COMIC;
use serde::Deserialize;

const PLUGIN_ID: &str = "kapowarr-integration";

/// A speech bubble, as a `data:` URL, in a grey that reads on light and dark.

#[derive(Default)]
pub struct Kapowarr {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Kapowarr URL", SettingKind::Url)
            .example("http://kapowarr:5656")
            .required()
            .describe("Kapowarr as the plugin reaches it, with its URL base if it has one, e.g. http://kapowarr:5656"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Kapowarr: Settings, General, API key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://kapowarr.example")
            .describe("Kapowarr as a browser reaches it, for links"),
        Setting::new("rootFolder", "Root folder", SettingKind::Text)
            .describe("Where requested volumes go, by path or id; Kapowarr's first if unset"),
    ]
}

/// The settings, as one call uses them.
pub struct Config {
    up: Upstream,
    root_folder: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        Ok(Config { up: s.upstream("apiKey")?, root_folder: s.text("rootFolder").map(str::to_owned) })
    }
}

/// A volume, as the library lists it.
#[derive(Clone, Debug, Deserialize)]
struct Volume {
    id: i64,
    comicvine_id: i64,
    title: String,
    year: Option<i64>,
    publisher: Option<String>,
    volume_number: Option<i64>,
    description: Option<String>,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    issue_count: u32,
    #[serde(default)]
    issues_downloaded: u32,
    #[serde(default)]
    total_size: Option<f64>,
    #[serde(default)]
    folder: Option<String>,
}

impl Volume {
    /// What a comic series shows of it.
    fn series(&self) -> Series<'_> {
        Series {
            title: &self.title,
            publisher: self.publisher.as_deref(),
            year: self.year.filter(|y| *y > 0),
            issues: Some(self.issue_count.into()),
            have: Some(self.issues_downloaded.into()),
            monitored: Some(self.monitored),
        }
    }

    fn status(&self) -> RequestStatus {
        if self.issue_count > 0 && self.issues_downloaded >= self.issue_count {
            RequestStatus::Available
        } else {
            RequestStatus::Approved
        }
    }
}

/// An issue, as one volume lists them.
#[derive(Clone, Debug, Deserialize)]
struct Issue {
    id: i64,
    issue_number: Option<String>,
    title: Option<String>,
    date: Option<String>,
    #[serde(default)]
    files: Vec<ArrFile>,
}

impl Issue {
    fn on_hand(&self) -> bool {
        !self.files.is_empty()
    }

    fn released(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(self.date.as_deref()?.trim(), "%Y-%m-%d").ok()
    }

    fn part(&self) -> ItemPart {
        let number = self.issue_number.as_deref().unwrap_or("").trim();
        ItemPart {
            id: brokered::issue_part(self.id),
            label: match self.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                Some(t) => format!("#{number} {t}"),
                None => format!("#{number}"),
            },
            kind: Some("issue".into()),
            available: self.on_hand(),
            released: self.released().map(|d| d.to_string()),
            ..Default::default()
        }
        .numbered(number)
    }
}

/// A volume's issue files, each once, named within its `folder` and
/// holding the issues it's the file of (a collected edition holds several).
fn volume_files(folder: Option<&str>, issues: &[Issue]) -> Vec<palantarr_sdk::ItemFile> {
    let mut files: Vec<ArrFile> = vec![];
    for f in issues.iter().flat_map(|i| &i.files) {
        if !files.iter().any(|seen| seen.id == f.id) {
            files.push(f.clone());
        }
    }
    item_files(&files, folder.as_slice(), |f| {
        issues.iter().filter(|i| i.files.iter().any(|g| g.id == f.id)).map(|i| brokered::issue_part(i.id)).collect()
    })
}

/// One volume with its issues.
#[derive(Debug, Deserialize)]
struct VolumeDetail {
    #[serde(default)]
    issues: Vec<Issue>,
}

/// A ComicVine search result.
#[derive(Debug, Deserialize)]
struct Found {
    comicvine_id: i64,
    title: String,
    year: Option<i64>,
    publisher: Option<String>,
    description: Option<String>,
    issue_count: Option<i64>,
    /// Kapowarr's id, when it's already in the library.
    already_added: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RootFolder {
    id: i64,
    folder: String,
}

/// A download in the queue.
#[derive(Debug, Deserialize)]
struct Download {
    id: i64,
    title: Option<String>,
    web_title: Option<String>,
    status: String,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    size: i64,
    download_service: Option<String>,
    source_name: Option<String>,
}

/// A download history row.
#[derive(Debug, Deserialize)]
struct Downloaded {
    web_title: Option<String>,
    web_sub_title: Option<String>,
    file_title: Option<String>,
    volume_id: Option<i64>,
    issue_id: Option<i64>,
    source: Option<String>,
    downloaded_at: i64,
    success: Option<bool>,
}

/// Kapowarr's answer: its `result`, or its `error` as an upstream error.
fn unwrap(status: u16, body: Value) -> Result<Value, PluginError> {
    if let Some(Value::String(e)) = body.get("error")
        && !e.is_empty()
    {
        let detail = body["result"]["description"].as_str().map(|d| format!(": {d}")).unwrap_or_default();
        return Err(PluginError::Upstream(format!("Kapowarr: {e}{detail}")));
    }
    if !(200..300).contains(&status) {
        return Err(PluginError::Upstream(format!("Kapowarr answered HTTP {status}")));
    }
    Ok(match body {
        Value::Object(mut envelope) => envelope.remove("result").unwrap_or(Value::Null),
        _ => Value::Null,
    })
}

/// A series' fields, and its volume's.
fn fields() -> Vec<Field> {
    palantarr_comic_series::fields().into_iter().chain([Field::volume()]).collect()
}

fn volume_link(public_url: Option<&str>, id: i64) -> Option<String> {
    public_url.map(|base| format!("{base}/volumes/{id}"))
}

/// A volume as an item: available once any issue is on hand, its cover
/// streamed through the plugin.
fn item(v: &Volume, public_url: Option<&str>) -> Item {
    let series = v.series();
    let mut fields = series.fields();
    if let Some(n) = v.volume_number.filter(|n| *n > 0) {
        fields.insert("volume".into(), json!(n));
    }
    let cv = v.comicvine_id.to_string();
    Item {
        id: cv.clone(),
        media_type: COMIC.into(),
        title: v.title.clone(),
        subtitle: series.subtitle(),
        overview: v.description.clone().filter(|d| !d.trim().is_empty()),
        image: Some(image_ref(format!("volume/{}", v.id))),
        link: volume_link(public_url, v.id),
        available: v.issues_downloaded > 0,
        fields,
        external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), cv)]),
        ..Default::default()
    }
}

/// A volume's issues released in `[start, end]`, as calendar entries.
fn entries(
    v: &Volume,
    issues: &[Issue],
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Vec<CalendarEntry> {
    issues
        .iter()
        .filter_map(|i| {
            let day = i.released().filter(|d| (start..=end).contains(d))?;
            Some(CalendarEntry {
                id: i.id.to_string(),
                media_type: COMIC.into(),
                title: format!("{} #{}", v.title, i.issue_number.as_deref().unwrap_or("").trim()),
                subtitle: i.title.clone().filter(|t| !t.trim().is_empty()),
                label: "Released".into(),
                available: i.on_hand(),
                image: Some(image_ref(format!("volume/{}", v.id))),
                link: volume_link(public_url, v.id),
                ..CalendarEntry::all_day(day)
            })
        })
        .collect()
}

fn found_result(f: &Found, public_url: Option<&str>) -> SearchResult {
    let cv = f.comicvine_id.to_string();
    let series = Series {
        title: &f.title,
        publisher: f.publisher.as_deref(),
        year: f.year.filter(|y| *y > 0),
        issues: f.issue_count,
        ..Series::default()
    };
    SearchResult {
        item: Item {
            id: cv.clone(),
            media_type: COMIC.into(),
            title: f.title.clone(),
            subtitle: series.subtitle(),
            overview: f.description.clone().filter(|d| !d.trim().is_empty()),
            image: f.already_added.map(|id| image_ref(format!("volume/{id}"))),
            link: f.already_added.and_then(|id| volume_link(public_url, id)),
            fields: series.fields(),
            external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), cv)]),
            ..Default::default()
        },
        in_library: f.already_added.is_some(),
    }
}

fn map_download(d: Download) -> palantarr_sdk::Download {
    let status = match d.status.as_str() {
        "queued" => "queued",
        "paused" => "paused",
        "downloading" => "downloading",
        "seeding" => "completed",
        "importing" => "importing",
        _ => "failed",
    };
    palantarr_sdk::Download {
        id: d.id.to_string(),
        title: d.title.or(d.web_title).unwrap_or_default(),
        media_type: Some(COMIC.into()),
        status: status.into(),
        progress: d.progress.clamp(0.0, 100.0),
        size_bytes: u64::try_from(d.size).ok().filter(|&s| s > 0),
        client: d.source_name.or(d.download_service).filter(|s| !s.is_empty()),
        ..Default::default()
    }
}

fn map_downloaded(d: Downloaded) -> Option<HistoryEntry> {
    let at: DateTime<Utc> = Utc.timestamp_opt(d.downloaded_at, 0).single()?;
    let event_type = match d.success {
        Some(false) => "failed",
        _ => "imported",
    };
    let title = d.file_title.or(d.web_title).unwrap_or_default();
    Some(HistoryEntry {
        id: format!("{}-{}-{}", d.downloaded_at, d.volume_id.unwrap_or(0), d.issue_id.unwrap_or(0)),
        title,
        media_type: Some(COMIC.into()),
        event_type: event_type.into(),
        at,
        quality: None,
        details: [d.web_sub_title, d.source.map(|s| format!("via {s}"))]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .reduce(|a, b| format!("{a} · {b}")),
        disagrees: vec![],
    })
}

fn pick_folder<'a>(folders: &'a [RootFolder], wanted: Option<&str>) -> Result<&'a RootFolder, PluginError> {
    match wanted {
        None => folders.first().ok_or_else(|| PluginError::Upstream("Kapowarr has no root folder set up".into())),
        Some(w) => folders
            .iter()
            .find(|f| f.id.to_string() == w || f.folder.trim_end_matches('/') == w.trim_end_matches('/'))
            .ok_or_else(|| PluginError::Upstream(format!("Kapowarr has no root folder {w}"))),
    }
}

fn comicvine_id(r: &ItemRef) -> Result<i64, PluginError> {
    if r.media_type != COMIC {
        return Err(PluginError::BadRequest(format!("Kapowarr has comics, not {}", r.media_type)));
    }
    r.item_id
        .trim()
        .trim_start_matches("4050-")
        .parse()
        .map_err(|_| PluginError::BadRequest(format!("{} is not a ComicVine volume id", r.item_id)))
}

impl Kapowarr {
    async fn call<T: DeserializeOwned>(
        &self,
        c: &Config,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<T, PluginError> {
        let mut q: Vec<(&str, &str)> = vec![("api_key", c.up.key.as_str())];
        q.extend_from_slice(query);
        let mut req = self.http.request(method, format!("{}/api{path}", c.up.url)).query_pairs(&q);
        if let Some(b) = body {
            req = req.json(b).map_err(|e| PluginError::Upstream(e.to_string()))?;
        }
        let res = req.send().await.map_err(|e| PluginError::Upstream(format!("can't reach Kapowarr: {e}")))?;
        let status = res.status();
        let body: Value = res.json().unwrap_or(Value::Null);
        serde_json::from_value(unwrap(status, body)?)
            .map_err(|e| PluginError::Upstream(format!("unexpected answer from Kapowarr {path}: {e}")))
    }

    async fn volumes(&self, c: &Config) -> Result<Vec<Volume>, PluginError> {
        self.call(c, Method::Get, "/volumes", &[], None).await
    }

    /// ComicVine's volume `cv`, if Kapowarr has it: asked for alone, by
    /// the query Kapowarr reads as a ComicVine id.
    async fn volume(&self, c: &Config, cv: i64) -> Result<Option<Volume>, PluginError> {
        let query = format!("4050-{cv}");
        let found: Vec<Volume> = self.call(c, Method::Get, "/volumes", &[("query", &query)], None).await?;
        Ok(found.into_iter().find(|v| v.comicvine_id == cv))
    }

    async fn issues(&self, c: &Config, id: i64) -> Result<Vec<Issue>, PluginError> {
        let d: VolumeDetail = self.call(c, Method::Get, &format!("/volumes/{id}"), &[], None).await?;
        Ok(d.issues)
    }
}

/// Kapowarr's brokered capabilities: its queue and history, removing a
/// volume, and searching again for a volume or an issue (its `auto_search`
/// and `auto_search_issue` tasks).
#[async_trait]
impl Manager for Kapowarr {
    const PLUGIN: &'static str = PLUGIN_ID;
    const NAME: &'static str = "Kapowarr";
    const QUEUES: bool = true;

    async fn downloads(&self, c: &Config) -> Result<Vec<palantarr_sdk::Download>, PluginError> {
        let downloads: Vec<Download> = self.call(c, Method::Get, "/activity/queue", &[], None).await?;
        Ok(downloads.into_iter().map(map_download).collect())
    }

    async fn history(&self, c: &Config, asked: HistoryRequest) -> Result<HistoryPage, PluginError> {
        // Kapowarr pages its history by 50; one page covers what's asked
        // for unless the offset goes past it.
        let (offset, limit) = asked.page();
        let page = (offset / 50) * 50;
        let page_offset = page.to_string();
        let rows: Vec<Downloaded> =
            self.call(c, Method::Get, "/activity/history", &[("offset", page_offset.as_str())], None).await?;
        let items = rows
            .into_iter()
            .filter_map(map_downloaded)
            .filter(|i| asked.wants(i))
            .skip(offset - page)
            .take(limit.min(50))
            .collect();
        Ok(HistoryPage { items })
    }

    async fn held(&self, c: &Config, item_id: &str) -> Result<Option<Held>, PluginError> {
        let cv = comicvine_id(&ItemRef::new(COMIC, item_id))?;
        Ok(self.volume(c, cv).await?.map(|v| Held { id: v.id.to_string(), title: v.title }))
    }

    async fn delete(&self, c: &Config, held: &Held, delete_files: bool) -> Result<(), PluginError> {
        let flag = if delete_files { "true" } else { "false" };
        let path = format!("/volumes/{}", held.id);
        self.call::<Value>(c, Method::Delete, &path, &[("delete_folder", flag)], None).await.map(drop)
    }

    async fn search_again(&self, c: &Config, held: &Held, issue: Option<&str>) -> Result<Option<String>, PluginError> {
        let volume: i64 = held.id.parse().map_err(PluginError::upstream)?;
        let (task, what) = match issue {
            None => (json!({ "cmd": "auto_search", "volume_id": volume }), held.title.clone()),
            Some(i) => {
                let issue: i64 =
                    i.parse().map_err(|_| PluginError::BadRequest(format!("{i} is not a Kapowarr issue id")))?;
                let task = json!({ "cmd": "auto_search_issue", "issue_id": issue, "volume_id": volume });
                (task, format!("{} (issue {issue})", held.title))
            }
        };
        self.call::<Value>(c, Method::Post, "/system/tasks", &[], Some(&task)).await?;
        Ok(Some(what))
    }
}

#[async_trait]
impl Datasets for Kapowarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "volumes" {
            return Err(PluginError::Unsupported);
        }
        let rows = self
            .volumes(c)
            .await?
            .iter()
            .map(|v| {
                let mut row = v.series().row();
                row.insert("monitored".into(), palantarr_sdk::monitored_field(v.monitored));
                row.insert("size_bytes".into(), json!(v.total_size.unwrap_or(0.0).max(0.0).round() as u64));
                if let Some(y) = v.year.filter(|y| *y > 0) {
                    row.insert("year".into(), json!(y));
                }
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for Kapowarr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let cv = comicvine_id(&r)?;
        if let Some(v) = self.volume(c, cv).await? {
            let status = v.status();
            let message =
                if status == RequestStatus::Available { "Already in Kapowarr" } else { "Already wanted in Kapowarr" };
            return Ok(RequestOutcome { status, message: Some(message.into()) });
        }
        let folders: Vec<RootFolder> = self.call(c, Method::Get, "/rootfolder", &[], None).await?;
        let folder = pick_folder(&folders, c.root_folder.as_deref())?;
        let body = json!({
            "comicvine_id": cv,
            "root_folder_id": folder.id,
            "monitor": true,
            "monitoring_scheme": "all",
            "monitor_new_issues": true,
            "auto_search": true,
        });
        let _: Value = self.call(c, Method::Post, "/volumes", &[], Some(&body)).await?;
        palantarr_sdk::log::info!(volume = cv; "added to Kapowarr");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Kapowarr; searching".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let volumes = match items.as_slice() {
            [one] => match comicvine_id(one) {
                Ok(cv) => self.volume(c, cv).await?.into_iter().collect(),
                Err(_) => vec![],
            },
            _ => self.volumes(c).await?,
        };
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let cv = comicvine_id(&item).ok()?;
                let v = volumes.iter().find(|v| v.comicvine_id == cv)?;
                Some(ItemStatus { status: v.status(), item, ..Default::default() })
            })
            .collect())
    }
}

#[async_trait]
impl Views for Kapowarr {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(COMIC) {
            return Ok(vec![]);
        }
        Ok(self.volumes(c).await?.iter().map(|v| item(v, c.up.public_url.as_deref())).collect())
    }

    /// Releases in range: each monitored volume's issues, a few at a time.
    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let monitored: Vec<Volume> = self.volumes(c).await?.into_iter().filter(|v| v.monitored).collect();
        let all = read_each(monitored.into_iter().map(|v| async move { Ok((self.issues(c, v.id).await?, v)) })).await?;
        Ok(all.iter().flat_map(|(i, v)| entries(v, i, q.start, q.end, c.up.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let Some(typed) = q.typed_for(COMIC) else {
            return Ok(vec![]);
        };
        let found: Vec<Found> = self.call(c, Method::Get, "/volumes/search", &[("query", typed)], None).await?;
        Ok(found.iter().map(|f| found_result(f, c.up.public_url.as_deref())).collect())
    }

    /// One volume, with its issues as parts and their files.
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Ok(cv) = comicvine_id(&ItemRef::new(media_type, id)) else {
            return Ok(None);
        };
        let Some(v) = self.volume(c, cv).await? else {
            return Ok(None);
        };
        let mut it = item(&v, c.up.public_url.as_deref());
        let issues = self.issues(c, v.id).await?;
        it.parts = issues.iter().map(Issue::part).collect();
        it.files = volume_files(v.folder.as_deref(), &issues);
        Ok(Some(it))
    }

    /// A volume's cover, fetched with the key, for `plugin-image:volume/<id>`.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("volume/").and_then(|i| i.trim().parse::<i64>().ok()) else {
            return Ok(None);
        };
        let res = self
            .http
            .get(format!("{}/api/volumes/{id}/cover", c.up.url))
            .query_pairs(&[("api_key", c.up.key.as_str())])
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("can't reach Kapowarr: {e}")))?;
        ImageResponse::passed_on(res, "image/jpeg")
    }
}

impl Configured for Kapowarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Kapowarr {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Kapowarr reachable".into() }],
            datasets: vec![Dataset {
                id: "volumes".into(),
                label: "Kapowarr volumes".into(),
                description: Some("Comic volumes in Kapowarr with publisher, issues on hand and disk size.".into()),
                fields: dataset_fields("Volume", [Field::monitored()]).into_iter().chain([Field::size()]).collect(),
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "kapowarr-missing-by-publisher".into(),
                name: "Missing comic issues by publisher (Kapowarr)".into(),
                description: Some("Issues Kapowarr doesn't have yet, per publisher.".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Missing issues",
                        "source": "dataset:kapowarr-integration:volumes",
                        "metric": { "kind": "sum", "field": "issues_missing" },
                        "group_by": "publisher",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(
                    "Kapowarr",
                    "Kapowarr adds your comic volumes to palantarr and lets you request new ones.",
                ),
                Doc::administering("Kapowarr", "Comics in palantarr, from Kapowarr."),
            ],
            offers: [palantarr_comic_series::offers(), brokered::offers::<Kapowarr>()].concat(),
            ..Manifest::manager(
                PLUGIN_ID,
                "Kapowarr",
                env!("CARGO_PKG_VERSION"),
                series_type(COMIC, "Comics", palantarr_sdk::icon::SPEECH, fields()),
            )
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.call::<Value>(c, Method::Get, "/system/about", &[], None).await, |v| {
            match v["version"].as_str().filter(|s| !s.is_empty()) {
                Some(version) => format!("Kapowarr {version}"),
                None => "Kapowarr answers".into(),
            }
        })
    }
}

#[async_trait]
impl Brokered for Kapowarr {
    async fn capability(&self, c: &Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        brokered::answer(self, c, capability, payload).await
    }
}

palantarr_sdk::lacks!(Kapowarr: Artwork, Assets, Watching, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Kapowarr>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{
        Json, Router,
        extract::{Path, Query},
        http::StatusCode,
        response::IntoResponse,
        routing::get,
    };

    use palantarr_sdk::{service, sync::Locked as _};

    use super::*;
    use palantarr_sdk::testing::everyones_library;

    type Q = Query<BTreeMap<String, String>>;

    #[test]
    fn an_issue_between_two_others_keeps_its_place() {
        let half: Issue = serde_json::from_value(json!({ "id": 9, "issue_number": "1.5" })).unwrap();
        let p = half.part();
        assert_eq!((p.label.as_str(), p.number, p.position), ("#1.5", None, Some(1.5)));
    }

    #[test]
    fn its_issue_files_are_held_to_its_file_corpus() {
        palantarr_arr_client::testing::hold_cases(include_str!("../tests/files.json"), |c| {
            let issues: Vec<Issue> = serde_json::from_value(c["issues"].clone()).unwrap();
            volume_files(c["folder"].as_str(), &issues)
        });
    }

    fn volumes() -> Value {
        json!([
            { "id": 1, "comicvine_id": 49901, "title": "Saga", "year": 2012, "publisher": "Image", "volume_number": 1,
              "description": "Star-crossed.", "monitored": true, "monitor_new_issues": true, "folder": "/comics/Saga",
              "issue_count": 3, "issue_count_monitored": 3, "issues_downloaded": 2, "issues_downloaded_monitored": 2,
              "total_size": 2097152 },
            { "id": 2, "comicvine_id": 85000, "title": "Paper Girls", "year": 2015, "publisher": "Image", "volume_number": 1,
              "description": "", "monitored": false, "issue_count": 2, "issues_downloaded": 2, "total_size": null }
        ])
    }

    fn saga() -> Value {
        json!({ "id": 1, "comicvine_id": 49901, "title": "Saga", "issues": [
            { "id": 11, "volume_id": 1, "comicvine_id": 1, "issue_number": "1", "calculated_issue_number": 1.0,
              "title": "Chapter One", "date": "2012-03-14", "description": "", "site_url": null, "monitored": true,
              "files": [{"id": 5, "filepath": "/comics/Saga/Saga 001.cbz", "size": 1048576}] },
            { "id": 12, "volume_id": 1, "comicvine_id": 2, "issue_number": "2", "calculated_issue_number": 2.0,
              "title": null, "date": "2012-04-11", "description": "", "site_url": null, "monitored": true, "files": [{"id": 6}] },
            { "id": 13, "volume_id": 1, "comicvine_id": 3, "issue_number": "66", "calculated_issue_number": 66.0,
              "title": "Chapter Sixty-Six", "date": "2026-12-09", "description": "", "site_url": null, "monitored": true, "files": [] }
        ]})
    }

    fn api(v: Value) -> axum::response::Response {
        let mut envelope = json!({ "error": null });
        envelope["result"] = v;
        Json(envelope).into_response()
    }

    /// A Kapowarr: answers in its envelope, refuses a wrong key with 401,
    /// records adds and deletes.
    async fn fake(calls: Arc<Mutex<Vec<String>>>) -> String {
        let keyed = |q: &Q| q.get("api_key").map(String::as_str) == Some("k");
        let denied =
            || (StatusCode::UNAUTHORIZED, Json(json!({ "error": "ApiKeyInvalid", "result": {} }))).into_response();
        let (add, del, task) = (calls.clone(), calls.clone(), calls.clone());
        let app = Router::new()
            .route(
                "/api/volumes",
                get(move |q: Q| async move { if keyed(&q) { api(volumes()) } else { denied() } }).post(
                    move |q: Q, Json(b): Json<Value>| async move {
                        if !keyed(&q) {
                            return denied();
                        }
                        add.locked().push(format!("add {} to {}", b["comicvine_id"], b["root_folder_id"]));
                        (StatusCode::CREATED, Json(json!({ "error": null, "result": { "id": 3 } }))).into_response()
                    },
                ),
            )
            .route(
                "/api/volumes/{id}",
                get(move |Path(id): Path<i64>, q: Q| async move {
                    if !keyed(&q) {
                        denied()
                    } else if id == 1 {
                        api(saga())
                    } else {
                        api(json!({ "id": id, "issues": [] }))
                    }
                })
                .delete(move |Path(id): Path<i64>, q: Q| async move {
                    del.locked().push(format!("del {id} {}", q.get("delete_folder").cloned().unwrap_or_default()));
                    api(json!({}))
                }),
            )
            .route(
                "/api/volumes/{id}/cover",
                get(move |Path(id): Path<i64>, q: Q| async move {
                    if !keyed(&q) {
                        denied()
                    } else if id == 1 {
                        ([("content-type", "image/jpeg")], vec![0xff_u8, 0xd8, 0xff]).into_response()
                    } else {
                        StatusCode::NOT_FOUND.into_response()
                    }
                }),
            )
            .route(
                "/api/volumes/search",
                get(move |q: Q| async move {
                    api(json!([
                        { "comicvine_id": 49901, "title": "Saga", "year": 2012, "volume_number": 1, "cover_link": "https://cv/saga.jpg",
                          "description": "Star-crossed.", "site_url": "https://cv/49901", "aliases": [], "publisher": "Image",
                          "issue_count": 66, "translated": false, "already_added": 1 },
                        { "comicvine_id": 120000, "title": "Saga of the Swamp Thing", "year": 1982, "volume_number": 1,
                          "cover_link": "https://cv/swamp.jpg", "description": "", "publisher": "DC Comics",
                          "issue_count": 64, "translated": false, "already_added": null, "query": q.get("query") }
                    ]))
                }),
            )
            .route("/api/rootfolder", get(|| async { api(json!([{ "id": 4, "folder": "/comics/", "size": {} }])) }))
            .route(
                "/api/activity/queue",
                get(|| async {
                    api(json!([
                        { "id": 7, "volume_id": 1, "issue_id": 13, "title": "Saga #66", "web_title": "Saga 066 (2026)",
                          "download_service": "getcomics", "source_name": "GetComics", "type": "direct", "size": 41943040,
                          "status": "downloading", "progress": 42.5, "speed": 1000 },
                        { "id": 8, "title": "Old", "status": "canceled", "progress": 0.0, "size": -1 }
                    ]))
                }),
            )
            .route(
                "/api/activity/history",
                get(|q: Q| async move {
                    let rows = if q.get("offset").map(String::as_str) == Some("0") {
                        json!([
                            { "web_link": "https://x", "web_title": "Saga 002", "web_sub_title": "Saga #2", "file_title": "Saga 002.cbz",
                              "volume_id": 1, "issue_id": 12, "source": "GetComics", "downloaded_at": 1765000000, "success": true },
                            { "web_title": "Broken", "file_title": null, "volume_id": 1, "issue_id": 13, "source": "Mega",
                              "downloaded_at": 1764000000, "success": false }
                        ])
                    } else {
                        json!([])
                    };
                    api(rows)
                }),
            )
            .route(
                "/api/system/tasks",
                axum::routing::post(move |q: Q, Json(b): Json<Value>| async move {
                    if !keyed(&q) {
                        return denied();
                    }
                    task.locked().push(format!("task {}", b));
                    (StatusCode::CREATED, Json(json!({ "error": null, "result": { "id": 1 } }))).into_response()
                }),
            )
            .route("/api/system/about", get(move |q: Q| async move { if keyed(&q) { api(json!({ "version": "v1.2.0" })) } else { denied() } }));
        palantarr_sdk::testing::serve(app).await
    }

    fn cfg(url: &str, key: &str) -> Config {
        Config {
            up: Upstream { url: url.into(), key: key.into(), public_url: Some("https://kapowarr.example".into()) },
            root_folder: None,
        }
    }

    #[test]
    fn answers_are_the_result_or_the_error() {
        assert_eq!(unwrap(200, json!({"error": null, "result": [1]})).unwrap(), json!([1]));
        let e = unwrap(401, json!({"error": "ApiKeyInvalid", "result": {}})).unwrap_err();
        assert!(e.to_string().contains("ApiKeyInvalid"), "{e}");
        let e =
            unwrap(404, json!({"error": "VolumeNotFound", "result": {"description": "no such volume"}})).unwrap_err();
        assert!(e.to_string().contains("no such volume"), "{e}");
        assert!(unwrap(502, Value::Null).is_err());
    }

    #[test]
    fn a_volume_is_available_once_an_issue_is_on_hand_and_complete_when_all_are() {
        let vs: Vec<Volume> = serde_json::from_value(volumes()).unwrap();
        let i = item(&vs[0], Some("https://kapowarr.example"));
        assert_eq!((i.id.as_str(), i.media_type.as_str()), ("49901", "comic"));
        assert!(i.available);
        assert_eq!(i.image.as_deref(), Some("plugin-image:volume/1"));
        assert_eq!(i.link.as_deref(), Some("https://kapowarr.example/volumes/1"));
        assert_eq!(i.external_ids["comicvine"], "49901");
        assert_eq!((i.fields["issues_total"].as_u64(), i.fields["issues_have"].as_u64()), (Some(3), Some(2)));
        assert_eq!(i.fields["publisher"], json!(["Image"]), "a tag");
        let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
        assert_eq!(vs[0].status(), RequestStatus::Approved);
        assert_eq!(vs[1].status(), RequestStatus::Available);
        assert!(item(&vs[1], None).overview.is_none());
    }

    #[test]
    fn queue_and_history_rows_map_to_their_capabilities() {
        let d: Download =
            serde_json::from_value(json!({"id": 1, "status": "seeding", "progress": 140.0, "size": -1})).unwrap();
        let q = map_download(d);
        assert_eq!((q.status.as_str(), q.progress, q.size_bytes), ("completed", 100.0, None));
        let h: Downloaded =
            serde_json::from_value(json!({"downloaded_at": 0, "success": null, "file_title": "x.cbz"})).unwrap();
        assert_eq!(map_downloaded(h).unwrap().event_type, "imported");
    }

    #[test]
    fn its_manifest_is_valid() {
        palantarr_sdk::testing::requires(&Kapowarr::default().manifest(), &["url", "apiKey"]);
    }

    #[tokio::test]
    async fn library_lookup_calendar_search_and_covers() {
        let url = fake(Arc::default()).await;
        let p = Kapowarr::default();
        let c = cfg(&url, "k");

        let lib = everyones_library(&p.manifest(), || p.library(&c, LibraryQuery::default())).await;
        assert_eq!(lib.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["49901", "85000"]);
        assert!(p.library(&c, LibraryQuery::of("book")).await.unwrap().is_empty());

        let one = p.item(&c, "comic", "49901").await.unwrap().unwrap();
        assert_eq!(one.parts.len(), 3);
        assert_eq!((one.parts[2].label.as_str(), one.parts[2].available), ("#66 Chapter Sixty-Six", false));
        // Its issues' files, named within its folder.
        assert_eq!(
            (one.files[0].name.as_str(), one.files[0].parts.as_slice()),
            ("Saga 001.cbz", &["issue-11".to_owned()][..])
        );
        assert!(p.item(&c, "comic", "1").await.unwrap().is_none());
        assert!(p.item(&c, "book", "49901").await.unwrap().is_none());

        // Only monitored volumes' releases, within the range.
        let cal = p.calendar(&c, CalendarQuery::month(2026, 12).unwrap()).await.unwrap();
        assert_eq!(cal.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Saga #66"]);

        let found = p.search(&c, SearchQuery::new("saga")).await.unwrap();
        let got: Vec<(&str, bool)> = found.iter().map(|r| (r.item.id.as_str(), r.in_library)).collect();
        assert_eq!(got, [("49901", true), ("120000", false)]);
        assert_eq!(found[0].item.image.as_deref(), Some("plugin-image:volume/1"), "Kapowarr's, once it's there");
        assert_eq!(found[1].item.image, None, "ComicVine's cover is ComicVine's to give, by its id");
        assert!(found[1].item.link.is_none() && found[0].item.link.is_some());

        let cover = p.image(&c, "volume/1", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((cover.content_type.as_str(), cover.body.len()), ("image/jpeg", 3));
        assert!(p.image(&c, "volume/2", ImageSize::Card).await.unwrap().is_none());
        assert!(p.image(&c, "elsewhere", ImageSize::Card).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_volume_whose_issues_cant_be_read_fails_the_calendar() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| match asked.path.as_str() {
            "/api/volumes" => Answer::json(json!({ "error": null, "result": volumes() })),
            "/api/volumes/1" => Answer::json(json!({ "error": "Internal", "result": {} })).with_status(500),
            _ => Answer::json(json!({ "error": null, "result": { "issues": [] } })),
        })
        .await;
        let got = Kapowarr::default().calendar(&cfg(up.url(), "k"), CalendarQuery::month(2026, 12).unwrap()).await;
        assert!(got.is_err(), "a volume's issues unread is a failure, not a volume of none: {got:?}");
    }

    /// Kapowarr's own answer to a query: `4050-<id>` finds a ComicVine
    /// volume; none asked, it's the library.
    #[tokio::test]
    async fn one_volume_is_asked_for_by_its_id_never_with_the_library() {
        use palantarr_sdk::testing::{Answer, Asked, Upstream};
        let query = |asked: &Asked| asked.query_value("query");
        let up = Upstream::start(move |asked| {
            let mut found = volumes();
            if let Some(q) = query(asked) {
                found.as_array_mut().unwrap().retain(|v| q == format!("4050-{}", v["comicvine_id"]));
            }
            let result = match asked.path.as_str() {
                "/api/volumes" if asked.method == "GET" => found,
                "/api/volumes/1" => saga(),
                "/api/rootfolder" => json!([{ "id": 4, "folder": "/comics/" }]),
                _ => json!({}),
            };
            Answer::json(json!({ "error": null, "result": result }))
        })
        .await;
        let (p, c) = (Kapowarr::default(), cfg(up.url(), "k"));
        let saga = || ItemRef::new("comic", "49901");

        assert_eq!(p.item(&c, "comic", "49901").await.unwrap().unwrap().title, "Saga");
        assert!(p.item(&c, "comic", "1").await.unwrap().is_none());
        assert_eq!(p.held(&c, "49901").await.unwrap().unwrap().title, "Saga");
        assert_eq!(p.request(&c, saga()).await.unwrap().status, RequestStatus::Approved);
        assert_eq!(p.request(&c, ItemRef::new("comic", "777")).await.unwrap().status, RequestStatus::Approved);
        assert_eq!(p.request_status(&c, vec![saga()]).await.unwrap().len(), 1);
        let lists = || up.asked().iter().filter(|a| a.path == "/api/volumes" && a.method == "GET").map(query).collect();
        let asked: Vec<Option<String>> = lists();
        let one = |id: &str| Some(format!("4050-{id}"));
        assert_eq!(asked, [one("49901"), one("1"), one("49901"), one("49901"), one("777"), one("49901")]);

        // Of several, the library once.
        let several = vec![saga(), ItemRef::new("comic", "85000"), ItemRef::new("comic", "1")];
        assert_eq!(p.request_status(&c, several).await.unwrap().len(), 2);
        assert_eq!(lists()[asked.len()..], [None]);
    }

    #[tokio::test]
    async fn requests_add_only_whats_new_into_the_root_folder() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Kapowarr::default();
        let c = cfg(&url, "k");

        assert_eq!(p.request(&c, ItemRef::new("comic", "49901")).await.unwrap().status, RequestStatus::Approved);
        assert_eq!(p.request(&c, ItemRef::new("comic", "85000")).await.unwrap().status, RequestStatus::Available);
        let added = p.request(&c, ItemRef::new("comic", "4050-120000")).await.unwrap();
        assert_eq!(added.status, RequestStatus::Approved);
        assert_eq!(calls.lock().unwrap().as_slice(), ["add 120000 to 4"]);
        assert!(p.request(&c, ItemRef::new("comic", "saga")).await.is_err());

        let elsewhere = Config { root_folder: Some("/nowhere".into()), ..cfg(&url, "k") };
        assert!(p.request(&elsewhere, ItemRef::new("comic", "777")).await.is_err());
        let by_path = Config { root_folder: Some("/comics".into()), ..cfg(&url, "k") };
        p.request(&by_path, ItemRef::new("comic", "778")).await.unwrap();

        let st = p.request_status(&c, vec![ItemRef::new("comic", "85000"), ItemRef::new("comic", "1")]).await.unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].status, RequestStatus::Available);
    }

    #[tokio::test]
    async fn a_problem_searches_again_for_the_volume_or_its_issue() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Kapowarr::default();
        let c = cfg(&url, "k");
        let report = |part: Option<&str>| json!({ "media_type": "comic", "item_id": "49901", "part": part, "message": "bad scan" });

        let volume = p.capability(&c, service::PROBLEM_REPORT, report(None)).await.unwrap();
        assert_eq!((volume["handled"].clone(), volume["action"].clone()), (json!(true), json!("search_triggered")));
        assert_eq!(volume["message"], "Triggered a Kapowarr search for Saga");
        let issue = p.capability(&c, service::PROBLEM_REPORT, report(Some("issue-13"))).await.unwrap();
        assert_eq!(issue["message"], "Triggered a Kapowarr search for Saga (issue 13)");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [
                r#"task {"cmd":"auto_search","volume_id":1}"#,
                r#"task {"cmd":"auto_search_issue","issue_id":13,"volume_id":1}"#
            ]
        );
        let unknown = json!({ "media_type": "comic", "item_id": "1", "message": "x" });
        assert_eq!(p.capability(&c, service::PROBLEM_REPORT, unknown).await.unwrap()["handled"], false);
        let names: Vec<_> = p.manifest().offers.into_iter().map(|o| o.capability).collect();
        assert!(names.contains(&service::PROBLEM_REPORT.to_owned()) && names.contains(&service::QUEUE.to_owned()));
    }

    #[tokio::test]
    async fn queue_history_removal_dataset_and_the_check() {
        let calls = Arc::new(Mutex::new(vec![]));
        let url = fake(calls.clone()).await;
        let p = Kapowarr::default();
        let c = cfg(&url, "k");

        let ask = async |capability, payload| p.capability(&c, capability, payload).await;
        let q = ask(service::QUEUE, json!({})).await.unwrap();
        assert_eq!(q["items"][0]["status"], "downloading");
        assert_eq!(q["items"][0]["progress"], 42.5);
        assert_eq!(q["items"][0]["client"], "GetComics");
        assert_eq!(q["items"][1]["status"], "failed");
        assert_eq!(ask(service::QUEUE, json!({"media_type": "book"})).await.unwrap()["items"], json!([]));

        let h = ask(service::HISTORY, json!({})).await.unwrap();
        assert_eq!(h["items"].as_array().unwrap().len(), 2);
        assert_eq!(h["items"][0]["title"], "Saga 002.cbz");
        assert_eq!(h["items"][0]["details"], "Saga #2 · via GetComics");
        let failed = ask(service::HISTORY, json!({"event_type": "failed"})).await.unwrap();
        assert_eq!(failed["items"][0]["title"], "Broken");
        // Kapowarr records no grabs: none, not an error.
        assert_eq!(ask(service::HISTORY, json!({"event_type": "grabbed"})).await.unwrap()["items"], json!([]));
        assert!(ask(service::HISTORY, json!({"event_type": "renamed"})).await.is_err());

        let rem = ask(service::MEDIA_REMOVE, json!({"media_type": "comic", "item_id": "85000", "delete_files": false}))
            .await
            .unwrap();
        assert_eq!(rem["deleted_files"], false);
        assert_eq!(calls.lock().unwrap().as_slice(), ["del 2 false"]);
        assert!(ask(service::MEDIA_REMOVE, json!({"media_type": "comic", "item_id": "1"})).await.is_err());

        let ds = p.dataset(&c, "volumes").await.unwrap();
        assert_eq!(
            (ds.rows[0]["issues_missing"].as_u64(), ds.rows[0]["size_bytes"].as_u64()),
            (Some(1), Some(2_097_152))
        );

        let ok = p.check_upstream(&c).await;
        assert!(ok.ok && ok.message == "Kapowarr v1.2.0", "{ok:?}");
        let bad = p.check_upstream(&cfg(&url, "wrong")).await;
        assert!(!bad.ok && bad.message.contains("ApiKeyInvalid"), "{bad:?}");
    }
}
