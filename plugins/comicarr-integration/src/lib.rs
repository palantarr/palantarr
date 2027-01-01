//! palantarr-plugin-comicarr-integration: offers Comicarr's series as the `comic` and
//! `manga` media types: its upcoming issues, its library, search through
//! ComicVine, and requests that add a comic series to Comicarr.
//!
//! A series' item id is its ComicVine volume id (Comicarr's `ComicID`),
//! the same in the library, search and requests. Its cover is Comicarr's
//! copy (`/api/metadata/art/<id>`, for a signed-in user), streamed through
//! `/v1/images` (`series/<id>`).
//!
//! Comicarr's API key reads the library; its upcoming list, search and adds
//! need a signed-in session, so the plugin also takes a username and
//! password and signs in when it has to (again when the session lapses).
//!
//! Its settings are declared in its manifest (see [`settings`]), set in its
//! environment (`PALANTARR_COMICARR_INTEGRATION_URL`, ...) or by an admin in palantarr,
//! and read on each call.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use chrono::{Datelike, Days, NaiveDate, NaiveTime};
use palantarr_comic_series::prelude::*;
use palantarr_sdk::{ImageSize, image_ref, runtime::ImageResponse, sync::Locked as _};
use palantarr_titles::media_type::{COMIC, MANGA};
use serde::Deserialize;
#[cfg(not(target_arch = "wasm32"))]
use tokio::{sync::Semaphore, task::JoinSet};

/// Comicarr's own UI marks its requests this way; mutating calls need it.
const FRONTEND: &str = "ComicarrFrontend";
const SESSION_COOKIE: &str = "comicarr_session";
/// The image reference a series' cover is named by: `series/<id>`.
const COVER_REF: &str = "series/";
/// The most weeks one calendar call asks for, a request each.
const MAX_WEEKS: u64 = 26;
/// Maximum concurrent week requests during a calendar call.
#[cfg(not(target_arch = "wasm32"))]
const CALENDAR_CONCURRENCY: usize = 6;

/// A speech bubble and a book, as `data:` URLs, in a grey that reads on
/// light and dark.
const MANGA_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M2 4h7a3 3 0 0 1 3 3v13a2 2 0 0 0-2-2H2zM22 4h-7a3 3 0 0 0-3 3v13a2 2 0 0 1 2-2h8z'/%3E%3C/svg%3E";

#[derive(Clone, Default)]
pub struct Comicarr {
    http: http::Client,
    /// The signed-in session's cookie, once signed in.
    session: Arc<Mutex<Option<String>>>,
    /// What its searches found lately.
    found: palantarr_comic_series::Found,
}

/// What the plugin needs set.
fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Comicarr URL", SettingKind::Url)
            .example("http://comicarr:8090")
            .required()
            .describe("Comicarr as the plugin reaches it, e.g. http://comicarr:8090"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Comicarr: Settings, the API key; reads the library"),
        Setting::new("username", "Username", SettingKind::Text)
            .example("palantarr")
            .describe("A Comicarr login, for upcoming issues, search and requests"),
        Setting::new("password", "Password", SettingKind::Secret).describe("That login's password"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .describe("Comicarr as a browser reaches it, for links"),
    ]
}

/// The settings, as one call uses them.
#[derive(Clone)]
pub struct Config {
    url: String,
    api_key: String,
    login: Option<(String, String)>,
    public_url: Option<String>,
}

impl Config {
    /// From the plugin's settings now. The server doesn't call a plugin
    /// that's missing a required one, but a call can race a change.
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let login = match (s.str("username"), s.str("password")) {
            (Some(u), Some(p)) => Some((u.to_owned(), p.to_owned())),
            _ => None,
        };
        Ok(Config {
            url: s.need("url")?.to_owned(),
            api_key: s.need("apiKey")?.to_owned(),
            login,
            public_url: s.str("publicUrl").map(str::to_owned),
        })
    }
}

/// A series row from `GET /api/comics`.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Comic {
    #[serde(rename = "ComicID", deserialize_with = "text")]
    comic_id: String,
    comic_name: String,
    comic_publisher: Option<String>,
    #[serde(default, deserialize_with = "text")]
    comic_year: String,
    /// Where Comicarr found its cover, and where it keeps its copy.
    #[serde(rename = "ComicImageURL")]
    comic_image_url: Option<String>,
    comic_image: Option<String>,
    #[serde(default, deserialize_with = "number")]
    total: i64,
    #[serde(default, deserialize_with = "number")]
    have: i64,
    status: Option<String>,
    content_type: Option<String>,
}

/// An issue from `GET /api/upcoming`.
#[derive(Deserialize)]
struct Upcoming {
    #[serde(rename = "ComicName")]
    comic_name: String,
    #[serde(rename = "IssueNumber", default, deserialize_with = "text")]
    issue_number: String,
    #[serde(rename = "ComicID", default, deserialize_with = "text")]
    comic_id: String,
    #[serde(rename = "IssueID", default, deserialize_with = "text")]
    issue_id: String,
    #[serde(rename = "IssueDate", default, deserialize_with = "text")]
    issue_date: String,
    #[serde(rename = "Status")]
    status: Option<String>,
    #[serde(rename = "ContentType")]
    content_type: Option<String>,
}

/// A ComicVine result from `POST /api/search/comics`.
#[derive(Deserialize)]
struct Found {
    #[serde(deserialize_with = "text")]
    comicid: String,
    name: String,
    #[serde(default, deserialize_with = "text")]
    comicyear: String,
    publisher: Option<String>,
    #[serde(default, deserialize_with = "number")]
    issues: i64,
    description: Option<String>,
    #[serde(default)]
    in_library: bool,
    #[serde(default)]
    haveit: Value,
}

/// What's read of `GET /api/config`: whether it has a ComicVine key, never
/// the key.
#[derive(Deserialize)]
struct Keys {
    /// `None` from a Comicarr that doesn't say.
    comicvine_api_set: Option<bool>,
}

/// A value Comicarr sends as a string or a number, as text.
fn text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Null => String::new(),
        v => v.to_string(),
    })
}

/// A count Comicarr sends as a number or a numeric string.
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_i64().unwrap_or_default(),
        Value::String(s) => s.trim().parse().unwrap_or_default(),
        _ => 0,
    })
}

/// Which media type a row is: manga, or a comic. Magazines aren't offered.
fn media_type(content_type: Option<&str>) -> Option<&'static str> {
    match content_type.map(str::to_ascii_lowercase).as_deref() {
        Some("manga") => Some(MANGA),
        Some("magazine") => None,
        _ => Some(COMIC),
    }
}

/// A series' cover, as its own image reference: Comicarr's copy, streamed.
fn cover_ref(comic_id: &str) -> String {
    image_ref(format!("{COVER_REF}{comic_id}"))
}

/// The series a cover reference names, by an id as Comicarr keys one
/// (letters, digits, `-` and `_`); `None` for another reference.
fn covered(reference: &str) -> Option<&str> {
    let id = reference.strip_prefix(COVER_REF)?;
    (!id.is_empty() && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))).then_some(id)
}

fn link(public_url: Option<&str>, comic_id: &str) -> Option<String> {
    public_url.map(|base| format!("{base}/series/{comic_id}"))
}

impl Comic {
    /// What a comic series shows of it.
    fn series(&self) -> Series<'_> {
        Series {
            title: &self.comic_name,
            publisher: self.comic_publisher.as_deref(),
            year: palantarr_sdk::year_of(&self.comic_year).map(i64::from),
            issues: (self.total > 0).then_some(self.total),
            have: Some(self.have),
            monitored: palantarr_comic_series::watched(self.status.as_deref()),
        }
    }

    fn available(&self) -> bool {
        self.have > 0
    }

    /// Where a request for it stands: every issue on hand, or on its way.
    fn status(&self) -> RequestStatus {
        if self.total > 0 && self.have >= self.total { RequestStatus::Available } else { RequestStatus::Approved }
    }
}

/// A library series as an item of its media type, with its cover when it
/// has one and `cfg` signs in to stream it.
fn item(c: &Comic, cfg: &Config) -> Option<Item> {
    let media_type = media_type(c.content_type.as_deref())?;
    let has_cover = [&c.comic_image_url, &c.comic_image].into_iter().flatten().any(|i| !i.trim().is_empty());
    let series = c.series();
    Some(Item {
        content_rating: None,
        id: c.comic_id.clone(),
        media_type: media_type.into(),
        title: c.comic_name.clone(),
        subtitle: series.subtitle(),
        overview: None,
        image: (has_cover && cfg.login.is_some()).then(|| cover_ref(&c.comic_id)),
        link: link(cfg.public_url.as_deref(), &c.comic_id),
        available: c.available(),
        fields: series.fields(),
        external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), c.comic_id.clone())]),
        ..Default::default()
    })
}

/// A ComicVine result as a comic: with Comicarr's cover once it has it
/// (ComicVine's is ComicVine's to give, by its id).
fn found_item(f: &Found) -> Item {
    let id = palantarr_comic_series::volume_id(&f.comicid);
    let series = Series {
        title: &f.name,
        publisher: f.publisher.as_deref(),
        year: palantarr_sdk::year_of(&f.comicyear).map(i64::from),
        issues: (f.issues > 0).then_some(f.issues),
        ..Series::default()
    };
    Item {
        content_rating: None,
        id: id.to_owned(),
        media_type: COMIC.into(),
        title: f.name.clone(),
        subtitle: series.subtitle(),
        overview: f.description.clone().filter(|d| !d.is_empty()),
        image: in_library(f).then(|| cover_ref(id)),
        link: None,
        available: false,
        fields: series.fields(),
        external_ids: BTreeMap::from([(palantarr_titles::scheme::COMICVINE.into(), id.to_owned())]),
        ..Default::default()
    }
}

fn in_library(f: &Found) -> bool {
    f.in_library
        || matches!(&f.haveit, Value::Bool(true))
        || matches!(&f.haveit, Value::String(s) if !s.is_empty() && s != "No")
}

/// An upcoming issue as a calendar entry, if it's on sale within the range.
fn entry(u: &Upcoming, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let day = NaiveDate::parse_from_str(u.issue_date.get(..10)?, "%Y-%m-%d").ok()?;
    if !(start..=end).contains(&day) {
        return None;
    }
    let media_type = media_type(u.content_type.as_deref())?;
    let have = matches!(u.status.as_deref(), Some("Downloaded" | "Archived"));
    Some(CalendarEntry {
        content_rating: None,
        id: if u.issue_id.is_empty() { format!("{}:{}", u.comic_id, u.issue_number) } else { u.issue_id.clone() },
        media_type: media_type.into(),
        title: u.comic_name.clone(),
        subtitle: (!u.issue_number.is_empty()).then(|| format!("#{}", u.issue_number)),
        label: "On sale".into(),
        at: day.and_time(NaiveTime::MIN).and_utc(),
        all_day: true,
        available: have,
        image: (!u.comic_id.is_empty()).then(|| cover_ref(&u.comic_id)),
        link: (!u.comic_id.is_empty()).then(|| link(public_url, &u.comic_id)).flatten(),
        ..Default::default()
    })
}

/// The Sunday-based weeks (`%U`, as Comicarr numbers them) covering
/// `[start, end]`, at most [`MAX_WEEKS`].
fn weeks(start: NaiveDate, end: NaiveDate) -> Vec<(i32, u32)> {
    let mut sunday = start - Days::new(u64::from(start.weekday().num_days_from_sunday()));
    let mut out = vec![];
    while sunday <= end && (out.len() as u64) < MAX_WEEKS {
        let week: u32 = sunday.format("%U").to_string().parse().unwrap_or_default();
        out.push((sunday.year(), week));
        sunday = sunday + Days::new(7);
    }
    out
}

/// The session cookie's value, from a list of `Set-Cookie` header values.
fn session_from_cookies<'a>(values: impl IntoIterator<Item = &'a str>) -> Option<String> {
    values.into_iter().find_map(|v| {
        let (pair, _) = v.split_once(';').unwrap_or((v, ""));
        let (name, value) = pair.split_once('=')?;
        (name.trim() == SESSION_COOKIE && !value.is_empty()).then(|| value.trim().to_owned())
    })
}

/// The session cookie's value, from a login's `Set-Cookie` headers.
fn session_from(resp: &http::Response) -> Option<String> {
    session_from_cookies(resp.headers_all("set-cookie"))
}

/// How Comicarr refuses a search that finds nothing, with a 400.
const NOTHING_FOUND: &str = "Search returned no results";

/// Why Comicarr refused a call, as it says it.
fn detail(r: &http::Response) -> Value {
    // told: one with no reason is said by its status.
    r.json::<Value>().ok().and_then(|v| v.get("detail").cloned()).unwrap_or_default()
}

/// `r` read as JSON: an error unless Comicarr took the call.
fn taken<T: DeserializeOwned>(r: &http::Response) -> Result<T, PluginError> {
    if !r.is_success() {
        return Err(PluginError::Upstream(format!("Comicarr: HTTP {} {}", r.status(), detail(r))));
    }
    r.json().map_err(|e| PluginError::Upstream(format!("unexpected response: {e}")))
}

impl Comicarr {
    /// A library read, with the API key.
    async fn get<T: DeserializeOwned>(&self, c: &Config, path: &str) -> Result<T, PluginError> {
        self.http
            .get(format!("{}/api/{path}", c.url))
            .header("X-Api-Key", &c.api_key)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected response: {e}")))
    }

    /// Signs in, keeping the session.
    async fn sign_in(&self, c: &Config) -> Result<String, PluginError> {
        let (user, password) = c.login.as_ref().ok_or_else(|| {
            PluginError::Upstream(
                "set a Comicarr username and password (Settings): upcoming issues, search and requests need them"
                    .into(),
            )
        })?;
        let r = self
            .http
            .post(format!("{}/api/auth/login", c.url))
            .header("X-Requested-With", FRONTEND)
            .json(&json!({ "username": user, "password": password, "remember": true }))
            .map_err(PluginError::upstream)?
            .send()
            .await
            .map_err(PluginError::upstream)?;
        if !r.is_success() {
            return Err(PluginError::Upstream(format!("Comicarr refused the login: HTTP {}", r.status())));
        }
        let cookie = session_from(&r).ok_or_else(|| PluginError::upstream("Comicarr's login set no session"))?;
        *self.session.locked() = Some(cookie.clone());
        Ok(cookie)
    }

    /// A call as the signed-in user, its answer read as JSON: an error
    /// unless Comicarr took it.
    async fn as_user<T: DeserializeOwned>(
        &self,
        c: &Config,
        method: http::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<T, PluginError> {
        taken(&self.answer_as_user(c, method, path, query, body).await?)
    }

    /// Comicarr's answer to a call as the signed-in user: signs in first if
    /// need be, and again once if the session has lapsed.
    async fn answer_as_user(
        &self,
        c: &Config,
        method: http::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<http::Response, PluginError> {
        let send = |cookie: String| -> Result<_, PluginError> {
            let mut req = self
                .http
                .request(method, format!("{}/api/{path}", c.url))
                .header("cookie", format!("{SESSION_COOKIE}={cookie}"))
                .header("X-Requested-With", FRONTEND)
                .query_pairs(query);
            if let Some(b) = body {
                req = req.json(b).map_err(PluginError::upstream)?;
            }
            Ok(req)
        };
        // Taken out first: the lock is never held across a call.
        let held = self.session.locked().clone();
        let cookie = match held {
            Some(c) => c,
            None => self.sign_in(c).await?,
        };
        let mut r = send(cookie.clone())?.send().await.map_err(PluginError::upstream)?;
        if r.status() == 401 {
            // If a concurrent request already refreshed the session, reuse it.
            let current = self.session.locked().clone();
            let fresh = match current {
                Some(ref cur) if cur != &cookie => cur.clone(),
                _ => self.sign_in(c).await?,
            };
            r = send(fresh)?.send().await.map_err(PluginError::upstream)?;
        }
        Ok(r)
    }

    /// Whether Comicarr has the ComicVine key its searches need: without
    /// one it answers each as if nothing were found.
    async fn check_comicvine(&self, c: &Config) -> CheckOutcome {
        if c.login.is_none() {
            return CheckOutcome::ok("Not looked at: without a Comicarr login, nothing is searched");
        }
        match self.as_user::<Keys>(c, http::Method::Get, "config", &[], None).await.map(|k| k.comicvine_api_set) {
            Ok(Some(true)) => CheckOutcome::ok("Comicarr has a ComicVine key"),
            Ok(Some(false)) => CheckOutcome::failed(
                "Comicarr has no ComicVine key, so its searches find nothing: set it in Comicarr's Settings, \
                 Sources and keys, Comic Vine API Key",
            ),
            Ok(None) => CheckOutcome::ok("This Comicarr doesn't say whether it has a ComicVine key"),
            Err(e) => CheckOutcome::failed(format!("Could not read whether Comicarr has a ComicVine key: {e}")),
        }
    }

    async fn comics(&self, c: &Config) -> Result<Vec<Comic>, PluginError> {
        self.get(c, "comics").await
    }

    async fn fetch_calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let week_list = weeks(q.start, q.end);
        if week_list.is_empty() {
            return Ok(vec![]);
        }
        // Establish a session once before fanning out so concurrent week
        // requests don't all trigger simultaneous logins.
        if self.session.locked().is_none() {
            self.sign_in(c).await?;
        }
        let mut out = vec![];
        #[cfg(not(target_arch = "wasm32"))]
        {
            let sem = Arc::new(Semaphore::new(CALENDAR_CONCURRENCY));
            let mut join = JoinSet::new();
            for (year, week) in week_list {
                let permit = sem.clone().acquire_owned().await.expect("semaphore open");
                let client = self.clone();
                let cfg = c.clone();
                join.spawn(async move {
                    let _permit = permit;
                    client
                        .as_user::<Vec<Upcoming>>(
                            &cfg,
                            http::Method::Get,
                            "upcoming",
                            &[
                                ("week", week.to_string()),
                                ("year", year.to_string()),
                                ("include_downloaded_issues", "true".into()),
                            ],
                            None,
                        )
                        .await
                });
            }
            while let Some(res) = join.join_next().await {
                let rows = res.map_err(|e| PluginError::Upstream(format!("calendar task failed: {e}")))??;
                out.extend(rows.iter().filter_map(|u| entry(u, q.start, q.end, c.public_url.as_deref())));
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for (year, week) in week_list {
                let rows = self
                    .as_user::<Vec<Upcoming>>(
                        c,
                        http::Method::Get,
                        "upcoming",
                        &[
                            ("week", week.to_string()),
                            ("year", year.to_string()),
                            ("include_downloaded_issues", "true".into()),
                        ],
                        None,
                    )
                    .await?;
                out.extend(rows.iter().filter_map(|u| entry(u, q.start, q.end, c.public_url.as_deref())));
            }
        }
        out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        out.dedup_by(|a, b| a.id == b.id);
        Ok(out)
    }
}

#[async_trait]
impl Datasets for Comicarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "series" {
            return Err(PluginError::Unsupported);
        }
        let comics = self.comics(c).await?;
        let rows = comics
            .iter()
            .filter_map(|x| {
                let mt = media_type(x.content_type.as_deref())?;
                let mut row = x.series().row();
                row.insert("media_type".into(), json!(mt));
                row.insert("status".into(), json!(x.status.as_deref().filter(|s| !s.is_empty()).unwrap_or("Unknown")));
                Some(row)
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

impl Configured for Comicarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Comicarr {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Manager],
            id: "comicarr-integration".into(),
            name: "Comicarr".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![
                series_type(COMIC, "Comics", palantarr_sdk::icon::SPEECH, fields()),
                series_type(MANGA, "Manga", MANGA_ICON, fields()),
            ],
            offers: palantarr_comic_series::offers(),
            settings: settings(),
            checks: vec![
                PluginCheck { id: "upstream".into(), label: "Comicarr reachable".into() },
                PluginCheck { id: "comicvine".into(), label: "Comicarr can search ComicVine".into() },
            ],
            datasets: vec![Dataset {
                id: "series".into(),
                label: "Comicarr series".into(),
                description: Some(
                    "Tracked comic and manga series with publisher, total, owned and missing issue counts.".into(),
                ),
                fields: dataset_fields(
                    "Series",
                    [Field::new("media_type", "Media type", FieldKind::Enum), Field::status()],
                ),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "comicarr-by-publisher".into(),
                    name: "Comics & manga by publisher".into(),
                    description: Some("Number of tracked series per publisher in Comicarr.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Series",
                            "source": "dataset:comicarr-integration:series",
                            "metric": { "kind": "count" },
                            "group_by": "publisher",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "comicarr-missing-by-publisher".into(),
                    name: "Missing comic issues by publisher".into(),
                    description: Some("Total missing issues grouped by publisher in Comicarr.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Missing issues",
                            "source": "dataset:comicarr-integration:series",
                            "metric": { "kind": "sum", "field": "issues_missing" },
                            "group_by": "publisher",
                            "filters": [{ "field": "issues_missing", "op": "gt", "value": "0" }]
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Comicarr", "Comicarr shows your comic and manga series in palantarr."),
                Doc::administering("Comicarr", "Comics and manga in palantarr, from Comicarr."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    const CHECKS: &'static [&'static str] = &["comicvine"];

    async fn checked(&self, c: &Config, id: &str) -> CheckOutcome {
        match id {
            "comicvine" => self.check_comicvine(c).await,
            _ => self.check_upstream(c).await,
        }
    }

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let req = self.http.get(format!("{}/api/comics", c.url)).header("X-Api-Key", &c.api_key);
        let count = match http::probe(req, "Comicarr", Some("API key")).await.map(|r| r.json::<Vec<Value>>()) {
            Err(failed) => return failed,
            Ok(Ok(rows)) => rows.len(),
            Ok(Err(e)) => return CheckOutcome::failed(format!("unexpected response: {e}")),
        };
        if c.login.is_some()
            && self.session.locked().is_none()
            && let Err(e) = self.sign_in(c).await
        {
            return CheckOutcome::failed(e.to_string());
        }
        CheckOutcome::ok(format!("Connected ({count} series)"))
    }
}

#[async_trait]
impl Views for Comicarr {
    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.fetch_calendar(c, q).await
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let comics = self.comics(c).await?;
        Ok(comics.iter().filter_map(|x| item(x, c)).filter(|i| q.wants_media(&i.media_type)).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        // ComicVine's comics; manga is searched elsewhere (MangaDex) and isn't offered.
        if !q.wants_media(COMIC) {
            return Ok(vec![]);
        }
        let asked = json!({ "name": q.q, "limit": 30 });
        let r = self.answer_as_user(c, http::Method::Post, "search/comics", &[], Some(&asked)).await?;
        if r.status() == 400 && detail(&r) == NOTHING_FOUND {
            return Ok(vec![]);
        }
        let found: Value = taken(&r)?;
        let results: Vec<Found> = serde_json::from_value(found.get("results").cloned().unwrap_or_default())
            .map_err(|e| PluginError::Upstream(format!("unexpected response: {e}")))?;
        let results = results.iter().map(|f| SearchResult { item: found_item(f), in_library: in_library(f) });
        Ok(self.found.keep(results.collect()))
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let id = palantarr_comic_series::volume_id(id);
        Ok(match self.comics(c).await?.iter().find(|x| x.comic_id == id) {
            Some(x) => item(x, c).filter(|i| i.media_type == media_type),
            None => self.found.get(media_type, id),
        })
    }

    /// A series' cover, for `series/<id>`: Comicarr's copy, as the signed-in
    /// user; `None` for another reference, or when it has none.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = covered(reference) else {
            return Ok(None);
        };
        let path = format!("metadata/art/{id}");
        ImageResponse::passed_on(self.answer_as_user(c, http::Method::Get, &path, &[], None).await?, "image/jpeg")
    }
}

#[async_trait]
impl Requests for Comicarr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        if r.media_type != COMIC {
            return Err(PluginError::BadRequest(format!("Comicarr's requests take comics, not {}", r.media_type)));
        }
        let id = palantarr_comic_series::volume_id(&r.item_id).to_owned();
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(PluginError::BadRequest(format!("{} is not a ComicVine volume id", r.item_id)));
        }
        let comics = self.comics(c).await?;
        if let Some(x) = comics.iter().find(|x| x.comic_id == id) {
            let message = Some(if x.available() { "Already in Comicarr" } else { "Already wanted in Comicarr" }.into());
            return Ok(RequestOutcome { status: x.status(), message });
        }
        let added: Value = self.as_user(c, http::Method::Post, "search/add", &[], Some(&json!({ "id": id }))).await?;
        if added.get("success").and_then(Value::as_bool) != Some(true) {
            let why = added.get("message").and_then(Value::as_str).unwrap_or("not added");
            return Err(PluginError::Upstream(format!("Comicarr: {why}")));
        }
        palantarr_sdk::log::info!(comic_id = id; "added to Comicarr");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some("Added to Comicarr".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let comics = self.comics(c).await?;
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let x = comics.iter().find(|x| x.comic_id == item.item_id)?;
                Some(ItemStatus { status: x.status(), item, ..Default::default() })
            })
            .collect())
    }
}

palantarr_sdk::lacks!(Comicarr: Artwork, Assets, Watching, Arrivals, Jobs, Brokered);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Comicarr>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::time::Duration;

    use super::*;
    use palantarr_sdk::testing::everyones_library;

    /// Settings with a login, and `public_url` for links.
    fn config(public_url: Option<&str>) -> Config {
        Config {
            url: "http://comicarr.invalid".into(),
            api_key: "k".into(),
            login: Some(("palantarr".into(), "secret".into())),
            public_url: public_url.map(str::to_owned),
        }
    }

    fn comic(v: Value) -> Comic {
        serde_json::from_value(v).expect("a comic as the upstream sends it")
    }

    #[test]
    fn a_library_series_maps_by_its_content_type() {
        let c = comic(json!({
            "ComicID": "18166", "ComicName": "Saga", "ComicPublisher": "Image", "ComicYear": "2012",
            "ComicImageURL": "https://comicvine.example/saga.jpg", "ComicImage": "cache/18166.jpg",
            "Total": 66, "Have": "40", "Status": "Active", "ContentType": "comic"
        }));
        let i = item(&c, &config(Some("https://comicarr.example"))).unwrap();
        assert_eq!((i.id.as_str(), i.media_type.as_str()), ("18166", "comic"));
        assert_eq!(i.subtitle.as_deref(), Some("Image · 2012"));
        assert_eq!(i.image.as_deref(), Some("plugin-image:series/18166"), "Comicarr's copy, streamed");
        let no_login = Config { login: None, ..config(None) };
        assert_eq!(item(&c, &no_login).unwrap().image, None, "its covers need a login");
        assert_eq!(i.link.as_deref(), Some("https://comicarr.example/series/18166"));
        assert_eq!((i.fields["issues_total"].as_i64(), i.fields["issues_have"].as_i64()), (Some(66), Some(40)));
        assert_eq!(i.fields["publisher"], json!(["Image"]), "a tag");
        assert_eq!(
            (&i.fields["monitored"], i.fields.get("status")),
            (&json!("monitored"), None),
            "Active, to Comicarr"
        );
        assert!(i.available);
        assert_eq!(c.status(), RequestStatus::Approved);
        let declared: Vec<String> = fields().into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));

        let manga = comic(json!({"ComicID": 7, "ComicName": "M", "ContentType": "manga", "Total": 3, "Have": 3}));
        let m = item(&manga, &config(None)).unwrap();
        assert_eq!((m.id.as_str(), m.media_type.as_str()), ("7", "manga"));
        assert!(m.image.is_none() && m.link.is_none());
        assert_eq!(manga.status(), RequestStatus::Available);
        let magazine = comic(json!({"ComicID": "9", "ComicName": "Mag", "ContentType": "magazine"}));
        assert!(item(&magazine, &config(None)).is_none());
    }

    #[test]
    fn upcoming_issues_in_range_become_entries() {
        let u: Upcoming = serde_json::from_value(json!({
            "ComicName": "Saga", "IssueNumber": "67", "ComicID": "18166", "IssueID": 900,
            "IssueDate": "2026-12-02", "Status": "Wanted", "ContentType": "comic"
        }))
        .unwrap();
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let e = entry(&u, d(12, 1), d(12, 31), None).unwrap();
        assert_eq!((e.id.as_str(), e.subtitle.as_deref(), e.label.as_str()), ("900", Some("#67"), "On sale"));
        assert!(e.all_day && !e.available);
        assert_eq!(e.image.as_deref(), Some("plugin-image:series/18166"));
        assert!(entry(&u, d(12, 3), d(12, 31), None).is_none());
        let bad: Upcoming = serde_json::from_value(json!({"ComicName": "X", "IssueDate": "soon"})).unwrap();
        assert!(entry(&bad, d(12, 1), d(12, 31), None).is_none());
    }

    #[test]
    fn a_range_is_asked_for_week_by_sunday_week() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // Tue 24 Nov 2026 to Sat 5 Dec: the weeks starting Sun 22 and Sun 29 Nov.
        assert_eq!(weeks(d(2026, 11, 24), d(2026, 12, 5)), [(2026, 47), (2026, 48)]);
        assert_eq!(weeks(d(2026, 1, 1), d(2027, 12, 31)).len() as u64, MAX_WEEKS);
    }

    #[test]
    fn search_results_are_comicvine_comics() {
        let f: Found = serde_json::from_value(json!({
            "comicid": "4050-18166", "name": "Saga", "comicyear": "2012", "publisher": "Image",
            "comicimage": "https://cv/saga.jpg", "issues": "66", "description": "Space.", "haveit": "No"
        }))
        .unwrap();
        let i = found_item(&f);
        assert_eq!((i.id.as_str(), i.media_type.as_str()), ("18166", "comic"));
        assert_eq!(i.fields["issues_total"], 66);
        assert!(!in_library(&f));
        assert_eq!(i.image, None, "ComicVine's cover is ComicVine's to give, by its id");
        let have: Found = serde_json::from_value(json!({"comicid": 1, "name": "X", "in_library": true})).unwrap();
        assert!(in_library(&have));
        assert_eq!(found_item(&have).image.as_deref(), Some("plugin-image:series/1"), "Comicarr's, once it's there");
    }

    #[test]
    fn the_session_comes_from_the_logins_cookie() {
        let cookies = ["other=1; Path=/", "comicarr_session=abc.def; HttpOnly; SameSite=strict"];
        assert_eq!(session_from_cookies(cookies).as_deref(), Some("abc.def"));
        assert!(session_from_cookies(std::iter::empty()).is_none());
    }

    /// A fake Comicarr: a login that wants the frontend header, sessions it
    /// can forget, and an upcoming list that needs one.
    async fn fake() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        use axum::{
            Json, Router,
            http::{HeaderMap, StatusCode as Code, header},
            response::IntoResponse,
            routing::{get, post},
        };
        let logins = Arc::new(AtomicUsize::new(0));
        let counter = logins.clone();
        let app = Router::new()
            .route(
                "/api/auth/login",
                post(move |h: HeaderMap, Json(b): Json<Value>| {
                    let counter = counter.clone();
                    async move {
                        if h.get("x-requested-with").and_then(|v| v.to_str().ok()) != Some(FRONTEND) {
                            return (Code::FORBIDDEN, "CSRF validation failed").into_response();
                        }
                        if b["password"] != "secret" {
                            return Code::UNAUTHORIZED.into_response();
                        }
                        let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
                        let cookie = format!("comicarr_session=s{n}; HttpOnly; SameSite=strict");
                        ([(header::SET_COOKIE, cookie)], Json(json!({"success": true}))).into_response()
                    }
                }),
            )
            .route(
                "/api/upcoming",
                get(|h: HeaderMap| async move {
                    // Only the second session is current: the first has lapsed.
                    match h.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
                        Some("comicarr_session=s2") => Json(json!([{
                            "ComicName": "Saga", "IssueNumber": "67", "ComicID": "18166", "IssueID": "900",
                            "IssueDate": "2026-12-02", "Status": "Wanted", "ContentType": "comic"
                        }]))
                        .into_response(),
                        _ => Code::UNAUTHORIZED.into_response(),
                    }
                }),
            )
            .route(
                "/api/metadata/art/{id}",
                get(|h: HeaderMap, axum::extract::Path(id): axum::extract::Path<String>| async move {
                    match (h.get(header::COOKIE).and_then(|v| v.to_str().ok()), id.as_str()) {
                        (Some("comicarr_session=s2"), "18166") => {
                            ([(header::CONTENT_TYPE, "image/jpeg")], "saga.jpg").into_response()
                        }
                        (Some("comicarr_session=s2"), _) => {
                            (Code::NOT_FOUND, Json(json!({"detail": "No artwork found"}))).into_response()
                        }
                        _ => Code::UNAUTHORIZED.into_response(),
                    }
                }),
            );
        let url = palantarr_sdk::testing::serve(app).await;
        (url, logins)
    }

    #[tokio::test]
    async fn it_signs_in_and_again_when_the_session_lapses() {
        use std::sync::atomic::Ordering;
        let (url, logins) = fake().await;
        let plugin = Comicarr::default();
        let config = |password: &str| Config {
            url: url.clone(),
            api_key: "k".into(),
            login: Some(("palantarr".into(), password.into())),
            public_url: None,
        };
        let q = [("week", "48".to_owned()), ("year", "2026".to_owned())];
        // The first session lapses at once: the plugin signs in again and retries.
        let rows: Vec<Upcoming> =
            plugin.as_user(&config("secret"), http::Method::Get, "upcoming", &q, None).await.unwrap();
        assert_eq!(rows[0].issue_id, "900");
        assert_eq!(logins.load(Ordering::SeqCst), 2);
        // The current session is kept.
        let _: Vec<Upcoming> =
            plugin.as_user(&config("secret"), http::Method::Get, "upcoming", &q, None).await.unwrap();
        assert_eq!(logins.load(Ordering::SeqCst), 2);
        // A wrong password says so; no login says what to set.
        let fresh = Comicarr::default();
        let e = fresh.as_user::<Value>(&config("wrong"), http::Method::Get, "upcoming", &q, None).await.unwrap_err();
        assert!(e.to_string().contains("refused the login"), "{e}");
        let none = Config { login: None, ..config("secret") };
        let e = fresh.as_user::<Value>(&none, http::Method::Get, "upcoming", &q, None).await.unwrap_err();
        assert!(e.to_string().contains("username and password"), "{e}");
    }

    #[tokio::test]
    async fn a_series_cover_is_streamed_from_comicarrs_copy_as_the_signed_in_user() {
        let (url, _) = fake().await;
        let (p, c) = (Comicarr::default(), Config { url, ..config(None) });
        let cover = p.image(&c, "series/18166", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((cover.content_type.as_str(), cover.body.as_slice()), ("image/jpeg", b"saga.jpg".as_slice()));
        assert_eq!(p.image(&c, "series/md-onepiece", ImageSize::Card).await.unwrap(), None, "it has none");
        // A reference names a series by its id, and nothing else is asked.
        for other in ["series/../auth/login", "series/", "series/a b", "issue/900"] {
            assert_eq!(p.image(&c, other, ImageSize::Card).await.unwrap(), None, "{other}");
        }
    }

    #[tokio::test]
    async fn a_search_refused_for_another_reason_than_finding_nothing_fails() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| match asked.path.as_str() {
            "/api/auth/login" => {
                Answer::json(json!({ "success": true })).with_header("set-cookie", "comicarr_session=s; Path=/")
            }
            _ => Answer::json(json!({ "detail": "name is missing" })).with_status(400),
        })
        .await;
        let c = Config { url: up.url().into(), login: Some(("reader".into(), "made-up".into())), ..config(None) };
        let q = serde_json::from_value(json!({ "q": "x" })).unwrap();
        let failed = Comicarr::default().search(&c, q).await;
        assert!(failed.unwrap_err().to_string().contains("name is missing"));
    }

    #[tokio::test]
    async fn the_doctor_says_whether_comicarr_has_a_comicvine_key() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let checked = async |config_answer: fn() -> Answer, login: Option<(String, String)>| {
            let up = Upstream::start(move |asked| match asked.path.as_str() {
                "/api/auth/login" => {
                    Answer::json(json!({ "success": true })).with_header("set-cookie", "comicarr_session=s; Path=/")
                }
                "/api/config" => config_answer(),
                _ => Answer::status(404),
            })
            .await;
            Comicarr::default().checked(&Config { url: up.url().into(), login, ..config(None) }, "comicvine").await
        };
        let login = || Some(("reader".to_owned(), "made-up".to_owned()));

        let missing = checked(|| Answer::json(json!({ "comicvine_api_set": false })), login()).await;
        assert!(!missing.ok, "{missing:?}");
        for said in ["no ComicVine key", "find nothing", "Sources and keys"] {
            assert!(missing.message.contains(said), "{said}: {}", missing.message);
        }
        // Were a key ever in the answer, it isn't in what's said.
        let set =
            checked(|| Answer::json(json!({ "comicvine_api_set": true, "comicvine_api": "made-up-key" })), login())
                .await;
        assert!(set.ok && !set.message.contains("made-up-key"), "{set:?}");
        // One that doesn't say isn't taken for one without.
        let unsaid = checked(|| Answer::json(json!({})), login()).await;
        assert!(unsaid.ok && unsaid.message.contains("doesn't say"), "{unsaid:?}");
        let failed = checked(|| Answer::status(500), login()).await;
        assert!(!failed.ok && failed.message.contains("500"), "{failed:?}");
        // Without a login nothing is searched, so there's nothing to warn of.
        let no_login = checked(|| Answer::status(500), None).await;
        assert!(no_login.ok && no_login.message.contains("login"), "{no_login:?}");
    }

    /// What a request is checked by: a series it has, or one its search
    /// found, says what it was shown with.
    #[tokio::test]
    async fn a_series_is_looked_up_from_comicarr_or_what_its_search_found() {
        let up = palantarr_sdk::testing::Upstream::start(|asked| {
            use palantarr_sdk::testing::Answer;
            if asked.is("GET", "/api/comics") {
                Answer::json(json!([{ "ComicID": "1", "ComicName": "Saga", "ComicPublisher": "Image", "ContentType": "comic" }]))
            } else if asked.is("POST", "/api/auth/login") {
                Answer::json(json!({ "success": true })).with_header("set-cookie", "comicarr_session=s1; HttpOnly")
            } else if asked.is("POST", "/api/search/comics") {
                Answer::json(json!({ "results": [{ "comicid": "4050-2", "name": "Saga of the Swamp Thing", "publisher": "DC Comics" }] }))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let (p, c) = (Comicarr::default(), Config { url: up.url().to_owned(), ..config(None) });
        assert!(p.manifest().offers(service::LOOKUP));
        assert_eq!(p.item(&c, COMIC, "1").await.unwrap().unwrap().title, "Saga");
        let held = everyones_library(&p.manifest(), || p.library(&c, LibraryQuery::default())).await;
        assert_eq!(held[0].title, "Saga");
        assert_eq!(p.item(&c, COMIC, "2").await.unwrap(), None);
        let found = p.search(&c, SearchQuery::new("saga")).await.unwrap().remove(0).item;
        assert_eq!(p.item(&c, COMIC, "2").await.unwrap(), Some(found));
        assert_eq!(p.item(&c, MANGA, "1").await.unwrap(), None);
    }

    #[tokio::test]
    async fn calendar_fetches_weeks_concurrently_with_a_bound_and_checks_upstream() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use axum::{
            Json, Router,
            extract::Query,
            http::{HeaderMap, StatusCode as Code},
            response::IntoResponse,
            routing::{get, post},
        };

        let logins = Arc::new(AtomicUsize::new(0));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let (l_cnt, cur, peak) = (logins.clone(), in_flight.clone(), max_in_flight.clone());
        let app = Router::new()
            .route(
                "/api/comics",
                get(|h: HeaderMap| async move {
                    if h.get("x-api-key").and_then(|v| v.to_str().ok()) == Some("good-key") {
                        Json(json!([{"ComicID": "1", "ComicName": "Saga", "ComicPublisher": "Image", "Total": 66, "Have": 40, "ContentType": "comic"}])).into_response()
                    } else {
                        Code::UNAUTHORIZED.into_response()
                    }
                }),
            )
            .route(
                "/api/auth/login",
                post(move |Json(b): Json<Value>| {
                    let l_cnt = l_cnt.clone();
                    async move {
                        if b["password"] != "secret" {
                            return Code::UNAUTHORIZED.into_response();
                        }
                        l_cnt.fetch_add(1, Ordering::SeqCst);
                        (
                            [(axum::http::header::SET_COOKIE, "comicarr_session=ok; HttpOnly")],
                            Json(json!({"success": true})),
                        )
                            .into_response()
                    }
                }),
            )
            .route(
                "/api/upcoming",
                get(move |Query(q): Query<BTreeMap<String, String>>| {
                    let (cur, peak) = (cur.clone(), peak.clone());
                    async move {
                        let now = cur.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(40)).await;
                        cur.fetch_sub(1, Ordering::SeqCst);
                        let w: u32 = q.get("week").and_then(|s| s.parse().ok()).unwrap_or(1);
                        let day = NaiveDate::from_ymd_opt(2026, 1, 4).unwrap() + Days::new(u64::from(w) * 7);
                        Json(json!([{
                            "ComicName": "Saga", "IssueNumber": w.to_string(), "ComicID": "1",
                            "IssueID": format!("iss-{w}"), "IssueDate": day.to_string(),
                            "Status": "Wanted", "ContentType": "comic"
                        }]))
                    }
                }),
            );
        let url = palantarr_sdk::testing::serve(app).await;

        let plugin = Comicarr::default();
        let cfg = Config {
            url: url.clone(),
            api_key: "good-key".into(),
            login: Some(("palantarr".into(), "secret".into())),
            public_url: None,
        };
        // 12 weeks: runs in parallel (peak >= 2, <= CALENDAR_CONCURRENCY), one login.
        let start = NaiveDate::from_ymd_opt(2026, 1, 4).unwrap();
        let end = start + Days::new(7 * 11);
        let entries = plugin.fetch_calendar(&cfg, CalendarQuery { start, end }).await.unwrap();
        assert_eq!(entries.len(), 11);
        assert_eq!(logins.load(Ordering::SeqCst), 1);
        let seen_peak = max_in_flight.load(Ordering::SeqCst);
        assert!((2..=CALENDAR_CONCURRENCY).contains(&seen_peak), "peak={seen_peak}");

        // Upstream Doctor check verifies API key and optional login.
        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message.contains("1 series"), "{ok:?}");

        let ds = plugin.dataset(&cfg, "series").await.unwrap();
        assert_eq!(ds.rows.len(), 1);
        assert_eq!(ds.rows[0]["publisher"], "Image");
        assert_eq!(ds.rows[0]["issues_missing"], 26);
        assert!(matches!(plugin.dataset(&cfg, "other").await, Err(PluginError::Unsupported)));
        let bad_key = plugin.check_upstream(&Config { api_key: "nope".into(), ..cfg.clone() }).await;
        assert!(!bad_key.ok && bad_key.message.contains("API key"), "{bad_key:?}");
        let fresh = Comicarr::default();
        let bad_login =
            fresh.check_upstream(&Config { login: Some(("palantarr".into(), "wrong".into())), ..cfg }).await;
        assert!(!bad_login.ok && bad_login.message.contains("refused the login"), "{bad_login:?}");
        assert!(matches!(plugin.check("nope").await, Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn its_manifest_is_valid() {
        palantarr_sdk::testing::requires(&Comicarr::default().manifest(), &["url", "apiKey"]);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_comicarr_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            api_key: up.secret().into(),
            // The seed's (tests/e2e-integration's COMICARR_LOGIN).
            login: Some(("admin".into(), "TestPassword123!".into())),
            public_url: None,
        };
        let p = Comicarr::default();
        up.hold(async |case| palantarr_corpus::answered(&p, &c, case).await).await;
    }
}
