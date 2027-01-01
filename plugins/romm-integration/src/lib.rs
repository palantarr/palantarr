//! palantarr-plugin-romm-integration: connects palantarr to RomM for the `game`
//! media type — library across platforms, recently added Calendar & Home widget,
//! search, covers, direct links and reporting datasets.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_media_server::{basic_auth, prelude::*};
use palantarr_sdk::{
    OfferedCapability,
    events::{MEDIA_AVAILABLE, MediaAvailable},
};
use palantarr_titles::media_type::GAME;
use serde::Deserialize;

/// The `external_ids` schemes of a game's MobyGames and ScreenScraper ids:
/// only this plugin names them.
const MOBYGAMES: &str = "mobygames";
const SCREENSCRAPER: &str = "screenscraper";

const GAME_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='6' width='20' height='12' rx='4'/%3E%3Cpath d='M6 12h4M8 10v4'/%3E%3Ccircle cx='15.5' cy='11' r='1'/%3E%3Ccircle cx='17.5' cy='13' r='1'/%3E%3C/svg%3E";

#[derive(Clone, Default)]
pub struct RomM {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "RomM URL", SettingKind::Url)
            .example("http://romm:8080")
            .required()
            .describe("RomM as the plugin reaches it, e.g. http://romm:8080"),
        Setting::new("username", "Username", SettingKind::Text)
            .example("admin")
            .describe("RomM username (HTTP Basic Auth)"),
        Setting::new("password", "Password", SettingKind::Secret).describe("RomM password"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://romm.example")
            .describe("RomM as your browser reaches it, for Play links"),
    ]
}

pub struct Config {
    url: String,
    auth: Option<String>,
    public_url: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let url = s.need_url("url")?.to_owned();
        let auth = basic_auth(&s);
        Ok(Config { url, auth, public_url: s.url("publicUrl").map(str::to_owned) })
    }
}

#[derive(Deserialize)]
struct RomDto {
    id: i64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    fs_name: Option<String>,
    #[serde(default)]
    platform_display_name: Option<String>,
    #[serde(default)]
    platform_slug: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    path_cover_small: Option<String>,
    #[serde(default)]
    fs_size_bytes: u64,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    /// Gone from RomM's disk: kept by it until a person removes it there.
    #[serde(default)]
    missing_from_fs: bool,
    #[serde(default)]
    metadatum: Option<RomMeta>,
    /// The catalogues RomM matched it in.
    igdb_id: Option<i64>,
    moby_id: Option<i64>,
    ss_id: Option<i64>,
}

impl RomDto {
    /// Its ids in the catalogues RomM matched it in, by scheme.
    fn external_ids(&self) -> BTreeMap<String, String> {
        [(palantarr_titles::scheme::IGDB, self.igdb_id), (MOBYGAMES, self.moby_id), (SCREENSCRAPER, self.ss_id)]
            .into_iter()
            .filter_map(|(scheme, id)| Some((scheme.to_owned(), id.filter(|id| *id > 0)?.to_string())))
            .collect()
    }
}

#[derive(Deserialize, Default)]
struct RomMeta {
    #[serde(default)]
    genres: Vec<String>,
    /// The catalogues' groupings it's in, either kind a collection here.
    #[serde(default)]
    franchises: Vec<String>,
    #[serde(default)]
    collections: Vec<String>,
    #[serde(default)]
    first_release_date: Option<i64>,
    #[serde(default)]
    average_rating: Option<f64>,
}

/// The ROMs `val` lists, without those gone from RomM's disk.
fn deserialize_roms(val: Value) -> Result<Vec<RomDto>, PluginError> {
    let arr = if val.is_array() {
        val
    } else if let Some(items) = val.get("items").cloned() {
        items
    } else {
        json!([])
    };
    let mut roms: Vec<RomDto> =
        serde_json::from_value(arr).map_err(|e| PluginError::Upstream(format!("unexpected RomM roms payload: {e}")))?;
    roms.retain(|r| !r.missing_from_fs);
    Ok(roms)
}

fn fields() -> Vec<Field> {
    vec![Field::platform(), Field::genre(), Field::collection(), Field::year(), Field::rating()]
}

fn title_of(r: &RomDto) -> String {
    r.name.as_deref().or(r.fs_name.as_deref()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Untitled").to_owned()
}

fn platform_of(r: &RomDto) -> &str {
    r.platform_display_name
        .as_deref()
        .or(r.platform_slug.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
}

/// Its cover: RomM's copy, streamed through the plugin (`rom/<id>`). A
/// catalogue's is the catalogue's to give, by the ids it names.
fn cover_of(r: &RomDto) -> Option<String> {
    r.path_cover_small.as_deref().filter(|s| !s.is_empty())?;
    Some(palantarr_sdk::image_ref(format!("rom/{}", r.id)))
}

fn rom_link(r: &RomDto, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/rom/{}", r.id))
}

fn release_year(r: &RomDto) -> Option<i32> {
    use chrono::Datelike;
    let ts = r.metadatum.as_ref()?.first_release_date?;
    let dt =
        if ts > 1_000_000_000_000 { DateTime::from_timestamp_millis(ts)? } else { DateTime::from_timestamp(ts, 0)? };
    Some(dt.year())
}

fn to_item(r: &RomDto, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    let plat = platform_of(r);
    f.insert("platform".into(), json!(plat));
    if let Some(m) = &r.metadatum {
        if !m.genres.is_empty() {
            f.insert("genre".into(), json!(m.genres));
        }
        let collections = palantarr_sdk::distinct(m.franchises.iter().chain(&m.collections).map(String::as_str));
        if !collections.is_empty() {
            f.insert("collection".into(), json!(collections));
        }
        if let Some(rating) = m.average_rating.filter(|v| *v > 0.0) {
            let ten = if rating > 10.0 { rating / 10.0 } else { rating };
            f.insert("rating".into(), json!(palantarr_sdk::rounded(ten, 1)));
        }
    }
    if let Some(y) = release_year(r) {
        f.insert("year".into(), json!(y));
    }
    Item {
        id: r.id.to_string(),
        media_type: GAME.into(),
        title: title_of(r),
        subtitle: Some(plat.to_owned()),
        overview: r.summary.clone().filter(|s| !s.trim().is_empty()),
        image: cover_of(r),
        link: rom_link(r, public_url),
        available: true,
        added_at: r.created_at,
        content_rating: None,
        fields: f,
        external_ids: r.external_ids(),
        ..Default::default()
    }
}

fn to_calendar(r: &RomDto, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = r.created_at?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    Some(CalendarEntry {
        id: format!("added:{}", r.id),
        media_type: GAME.into(),
        title: title_of(r),
        subtitle: Some(platform_of(r).to_owned()),
        label: "Added to RomM".into(),
        at,
        all_day: true,
        available: true,
        image: cover_of(r),
        link: rom_link(r, public_url),
        content_rating: None,
        external_ids: r.external_ids(),
    })
}

impl Api for RomM {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: "RomM refused the credentials", http: &self.http, url: &c.url, path: "api/" }
    }

    fn sign(c: &Config, req: http::RequestBuilder) -> http::RequestBuilder {
        match &c.auth {
            Some(auth) => req.header("Authorization", auth),
            None => req,
        }
    }
}

impl RomM {
    async fn fetch_roms(&self, c: &Config, search: Option<&str>, limit: usize) -> Result<Vec<RomDto>, PluginError> {
        let mut q = vec![("limit", limit.to_string())];
        if let Some(s) = search {
            q.push(("search_term", s.to_owned()));
        }
        let val: Value = self.get(c, "roms", &q).await?;
        deserialize_roms(val)
    }
}

impl Configured for RomM {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Views for RomM {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(GAME) {
            return Ok(vec![]);
        }
        let roms = self.fetch_roms(c, None, 500).await?;
        Ok(roms.iter().map(|r| to_item(r, c.public_url.as_deref())).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let roms = self.fetch_roms(c, None, 200).await?;
        Ok(roms.iter().filter_map(|r| to_calendar(r, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(GAME) {
            return Ok(vec![]);
        }
        let roms = self.fetch_roms(c, Some(&q.q), 30).await?;
        Ok(held(roms.iter().map(|r| to_item(r, c.public_url.as_deref()))))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let mut roms = self.fetch_roms(c, None, 50).await?;
        roms.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(roms
            .iter()
            .take(n)
            .map(|r| ListItem {
                title: title_of(r),
                subtitle: Some(platform_of(r).to_owned()),
                image: cover_of(r),
                link: rom_link(r, c.public_url.as_deref()),
                at: r.created_at,
                item: Some(to_item(r, c.public_url.as_deref()).into()),
            })
            .collect())
    }

    /// A ROM's cover, for `rom/<id>`: RomM's copy, where the ROM says it
    /// is. `None` for another ref, or a ROM without one.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("rom/").and_then(|id| id.parse::<u64>().ok()) else {
            return Ok(None);
        };
        let resp = self.send(c, self.http.get(self.api_url(c, &format!("roms/{id}")))).await?;
        if resp.status() == 404 {
            return Ok(None);
        }
        let rom: RomDto = body(resp, "RomM response")?;
        let Some(path) = rom.path_cover_small.as_deref().filter(|p| p.starts_with('/') && !p.contains("..")) else {
            return Ok(None);
        };
        let resp = self.send(c, self.http.get(format!("{}{path}", c.url))).await?;
        ImageResponse::passed_on(resp, "image/png")
    }

    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        link_viewer(viewer, &["launch"], c.public_url.as_deref(), item, |id| format!("/rom/{id}"))
    }
}

#[async_trait]
impl Datasets for RomM {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "roms" {
            return Err(PluginError::Unsupported);
        }
        let roms = self.fetch_roms(c, None, 500).await?;
        let rows = roms
            .iter()
            .map(|r| {
                let genres: Vec<&str> =
                    r.metadatum.as_ref().map(|m| m.genres.iter().map(String::as_str).collect()).unwrap_or_default();
                let mut row = BTreeMap::from([
                    ("title".into(), json!(title_of(r))),
                    ("platform".into(), json!(platform_of(r))),
                    ("genre".into(), json!(genres)),
                    ("size_bytes".into(), json!(r.fs_size_bytes)),
                ]);
                if let Some(y) = release_year(r) {
                    row.insert("year".into(), json!(y));
                }
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(RomM: Artwork, Watching, Assets, Requests, Brokered, Jobs);

#[async_trait]
impl Arrivals for RomM {
    /// Has RomM pick up a game that arrived: its quick scan, of the whole
    /// library (it scans no one folder).
    async fn arrived(&self, c: &Config, _: &MediaAvailable, _: &str) -> Result<(), PluginError> {
        let resp = self.send(c, self.http.post(self.api_url(c, "tasks/scan"))).await?;
        resp.error_for_status().map(drop).map_err(PluginError::upstream)
    }
}

#[async_trait]
impl Integration for RomM {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(&[(GAME, "Games", GAME_ICON, Field::platform())], &fields()),
            offers: OfferedCapability::everyones_library(offers(
                &[service::LIBRARY, service::CALENDAR, service::SEARCH],
                &[],
            )),
            fills: vec![recent_fill("Recently added (RomM)", 27)],
            viewers: vec![Viewer::link("launch", "Launch in RomM", ViewerVerb::Launch, ["*/*"])],
            settings: settings(),
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("RomM")],
            datasets: vec![Dataset {
                id: "roms".into(),
                label: "RomM games".into(),
                description: Some("All games in RomM with platform, genres, release year and ROM size.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::platform(),
                    Field::genre(),
                    Field::year(),
                    Field::size(),
                ],
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "romm-by-platform".into(),
                    name: "Games by platform".into(),
                    description: Some("Number of ROMs per gaming platform in RomM.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Games",
                            "source": "dataset:romm-integration:roms",
                            "metric": { "kind": "count" },
                            "group_by": "platform",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "romm-storage-by-platform".into(),
                    name: "ROM storage by platform".into(),
                    description: Some("Disk space used by ROMs grouped by platform.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Size",
                            "source": "dataset:romm-integration:roms",
                            "metric": { "kind": "sum", "field": "size_bytes" },
                            "group_by": "platform",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("RomM", "RomM adds your RomM game collection to palantarr as Games."),
                Doc::administering("RomM", "Game ROM library across platforms with Play links."),
            ],
            ..manifest("romm-integration", "RomM", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.get::<Vec<serde::de::IgnoredAny>>(c, "platforms", &[]).await, |plats| {
            format!("RomM reachable ({} platforms)", plats.len())
        })
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<RomM>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::testing::everyones_library;

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = RomM::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
    }

    /// RomM launches every game it holds: its viewer takes any type, and a
    /// link viewer is offered for its own plugin's items only.
    #[test]
    fn the_launch_viewer_takes_every_rom() {
        assert_eq!(RomM::default().manifest().viewers[0].accepts, ["*/*"]);
    }

    /// RomM keeps a ROM deleted from its disk, saying so, until a person
    /// removes it there: it isn't held.
    #[tokio::test]
    async fn a_rom_gone_from_romms_disk_isnt_had() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let rom = |id: u64, gone: bool| json!({"id":id,"name":format!("Rom {id}"),"created_at":"2026-11-10T00:00:00Z","missing_from_fs":gone});
        let up = Upstream::start(move |_| Answer::json(json!({"items":[rom(7, true), rom(8, false)]}))).await;
        let plugin = RomM::default();
        let cfg = Config { url: up.url().to_owned(), auth: None, public_url: None };
        let had = |what: Value| {
            let said = what.to_string();
            assert!(said.contains("Rom 8") && !said.contains("Rom 7"), "{said}");
        };
        had(json!(plugin.library(&cfg, LibraryQuery::default()).await.unwrap()));
        had(json!(plugin.calendar(&cfg, CalendarQuery::month(2026, 11).unwrap()).await.unwrap()));
        had(json!(plugin.search(&cfg, SearchQuery::new("rom")).await.unwrap()));
        had(json!(plugin.recent(&cfg, 5).await.unwrap()));
        had(json!(plugin.dataset(&cfg, "roms").await.unwrap()));
    }

    #[tokio::test]
    async fn romm_library_search_calendar_and_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/api/platforms") {
                Answer::json(json!([{"id":1,"name":"SNES"}]))
            } else if asked.is("GET", "/api/roms") {
                Answer::json(json!({"items":[{
                    "id":7,"name":"Chrono Trigger","platform_display_name":"SNES","summary":"Time travel RPG",
                    "igdb_id":1124,"moby_id":4278,"ss_id":null,
                    "fs_size_bytes":4194304,"created_at":"2026-11-10T00:00:00Z",
                    "metadatum":{"genres":["RPG"],"first_release_date":794880000,"average_rating":96.0,
                        "franchises":["Lantern Saga"],"collections":["Lantern Saga","Roads"],"companies":["Hollow Soft"]}
                }]}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = RomM::default();
        let cfg = Config { url, auth: None, public_url: Some("https://romm.example".into()) };
        assert!(plugin.check_upstream(&cfg).await.ok);
        let (item, _) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, "game", CalendarQuery::month(2026, 11).unwrap()).await;
        assert_eq!(item.fields["rating"], 9.6);
        assert_eq!(item.fields["year"], 1995);
        assert_eq!(item.fields["genre"], json!(["RPG"]));
        assert_eq!(item.fields["collection"], json!(["Lantern Saga", "Roads"]), "its franchises and collections, once");
        assert!(!item.fields.contains_key("developer"), "RomM's companies don't say which made it");
        assert!(fields().contains(&Field::collection()) && fields().contains(&Field::genre()));
        let ids = BTreeMap::from([("igdb".into(), "1124".into()), ("mobygames".into(), "4278".into())]);
        assert_eq!(item.external_ids, ids, "the catalogues RomM matched it in");
        let ds = plugin.dataset(&cfg, "roms").await.unwrap();
        assert_eq!(ds.rows[0]["size_bytes"], 4_194_304);
    }

    #[tokio::test]
    async fn a_game_that_arrived_starts_a_scan_and_anything_else_doesnt() {
        use palantarr_sdk::{
            EmitEvent,
            testing::{Answer, Upstream},
        };
        let up = Upstream::start(|asked| {
            if asked.is("POST", "/api/tasks/scan") && asked.header("authorization") == Some("Basic dTpw") {
                Answer::json(json!({"task_id": "t1", "status": "queued"})).with_status(202)
            } else {
                Answer::status(409)
            }
        })
        .await;
        let cfg = Config { url: up.url().into(), auth: Some("Basic dTpw".into()), public_url: None };
        let arrived =
            MediaAvailable { title: "Chrono Trigger".into(), dir: Some("games/snes".into()), ..Default::default() };
        let event = |media_type| EmitEvent::of(MEDIA_AVAILABLE, media_type, "1", &arrived).stamped("1".into(), "a");
        let plugin = RomM::default();
        assert_eq!(plugin.manifest().subscriptions, [MEDIA_AVAILABLE]);
        assert!(event("music").arrived(&plugin.manifest()).is_none(), "not a game");
        let (game, _) = event(GAME).arrived(&plugin.manifest()).unwrap();
        plugin.arrived(&cfg, &game, GAME).await.unwrap();
        assert_eq!(up.asked().len(), 1);
        // A scan already queued or running: RomM's 409, said.
        let busy = Config { auth: None, ..cfg };
        assert!(matches!(plugin.arrived(&busy, &game, GAME).await, Err(PluginError::Upstream(_))));
    }

    #[tokio::test]
    async fn romms_own_cover_is_streamed_through_the_plugin_signed_in() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let rom = json!({"id":7,"name":"Chrono Trigger","created_at":"2026-03-01T12:00:00Z","path_cover_small":"/assets/romm/resources/roms/1/7/cover/small.png?ts=1"});
        let up = Upstream::start(move |asked| {
            if asked.header("authorization") != Some("Basic dTpw") {
                Answer::status(401)
            } else if asked.is("GET", "/assets/romm/resources/roms/1/7/cover/small.png") && asked.query == "ts=1" {
                Answer::text("image/png", "COVER").with_header("etag", "\"r7\"")
            } else if asked.path == "/api/roms/7" {
                Answer::json(&rom)
            } else if asked.path == "/api/roms" {
                Answer::json(
                    json!({"items":[rom, {"id":8,"name":"Catalogued","url_cover":"https://img.example/8.jpg"}]}),
                )
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = RomM::default();
        let cfg = Config { url: up.url().into(), auth: Some("Basic dTpw".into()), public_url: None };
        let lib = everyones_library(&plugin.manifest(), || plugin.library(&cfg, LibraryQuery::default())).await;
        assert_eq!(lib[0].image.as_deref(), Some("plugin-image:rom/7"));
        assert!(lib[0].added_at.is_some(), "when it came in");
        assert_eq!(lib[1].image, None, "the catalogue's cover is the catalogue's to give");

        let img = plugin.image(&cfg, "rom/7", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/png", b"COVER".as_slice()));
        assert_eq!(img.etag.as_deref(), Some("\"r7\""));
        assert!(plugin.image(&cfg, "rom/9", ImageSize::Card).await.unwrap().is_none(), "no such ROM");
        assert!(plugin.image(&cfg, "rom/../7", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "platform/7", ImageSize::Card).await.unwrap().is_none());
    }
}
