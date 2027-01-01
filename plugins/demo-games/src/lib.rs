//! palantarr-plugin-demo-games: open-source and homebrew games metadata demo
//! showcasing plugin-declared collapsible sidebar groups using real
//! open-source/homebrew metadata only (never ROM binaries).

use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};

use async_trait::async_trait;
use chrono::Utc;
use palantarr_demo_catalogue::{Arrival, Cover, Demo, Event, Showcase, Shown, Title};
use palantarr_sdk::integration::{Configured, Integrated, Integration, Requests, Views};
use palantarr_sdk::sync::Locked as _;
use palantarr_sdk::{
    AppRequest, CheckOutcome, Doc, Field, FieldKind, Fill, FillContent, FillContext, FillData, Item, ItemRef, ListItem,
    Manifest, MediaType, RequestOutcome, RequestStatus, Section, SidebarGroup, Ui, UserCollection, View,
    runtime::{self, PluginError, UiFile},
};
use palantarr_titles::media_type::GAME;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const PLAY_LOG_COLLECTION: &str = "play-log";
const PLAY_LOG_KEY: &str = "entries";

/// A gamepad icon as a `data:` SVG URL.
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='6' width='20' height='12' rx='4'/%3E%3Cpath d='M6 12h4M8 10v4M15 11h.01M18 13h.01'/%3E%3C/svg%3E";

#[derive(Deserialize)]
struct Catalogue {
    games: Vec<Game>,
    events: Vec<Event>,
}

#[derive(Deserialize, Serialize)]
pub struct Game {
    id: String,
    title: String,
    platform: String,
    players: u32,
    genre: Vec<String>,
    year: i64,
    licence: String,
    owned: bool,
    /// When it came into the library.
    #[serde(default)]
    added: Option<Arrival>,
    link: String,
    overview: String,
    #[serde(default, skip_serializing)]
    cover: Option<Cover>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlayLogEntry {
    game_id: String,
    title: String,
    minutes: u32,
    #[serde(default)]
    note: String,
    played_at: String,
}

#[derive(Deserialize)]
struct LogInput {
    game_id: String,
    #[serde(default = "default_minutes")]
    minutes: u32,
    #[serde(default)]
    note: String,
}

fn default_minutes() -> u32 {
    30
}

static DATA: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/catalogue.json")).expect("valid demo-games catalogue.json")
});

fn fields() -> Vec<Field> {
    vec![
        Field::platform(),
        Field::new("players", "Players", FieldKind::Number),
        Field::genre(),
        Field::year(),
        Field::new("licence", "Licence", FieldKind::Text),
    ]
}

impl Title for Game {
    fn id(&self) -> &str {
        &self.id
    }
    fn media_type(&self) -> &str {
        GAME
    }
    fn owned(&self) -> bool {
        self.owned
    }
    fn added(&self) -> Option<Arrival> {
        self.added
    }
    fn cover(&self) -> Option<&Cover> {
        self.cover.as_ref()
    }
    fn searched_by(&self) -> Vec<&str> {
        [&self.title, &self.platform].into_iter().chain(&self.genre).map(String::as_str).collect()
    }
    fn item(&self) -> Item {
        to_item(self)
    }
}

fn to_item(g: &Game) -> Item {
    let fields: BTreeMap<String, Value> = [
        ("platform".to_owned(), json!(g.platform)),
        ("players".to_owned(), json!(g.players)),
        ("genre".to_owned(), json!(g.genre)),
        ("year".to_owned(), json!(g.year)),
        ("licence".to_owned(), json!(g.licence)),
    ]
    .into_iter()
    .collect();
    Item {
        id: g.id.clone(),
        media_type: GAME.into(),
        title: g.title.clone(),
        subtitle: Some(format!("{} · {}", g.platform, g.year)),
        overview: Some(g.overview.clone()),
        image: palantarr_demo_catalogue::cover_image(g),
        link: Some(g.link.clone()),
        available: g.owned,
        fields,
        ..Default::default()
    }
}

/// The plugin: [`Games`] shown.
pub type DemoGames = Integrated<Shown<Games>>;

/// The demo's catalogue, fills and app.
pub struct Games {
    demo: Demo<Game>,
    /// The play log of calls for no one (unit tests): never a user's.
    fallback_log: Mutex<Vec<PlayLogEntry>>,
}

impl Default for Games {
    fn default() -> Self {
        let covers = palantarr_demo_catalogue::covers![
            "game/super-tilt-bro",
            "game/tobu-tobu-girl",
            "game/ucity",
            "game/mindustry",
            "game/openttd",
        ];
        Games { demo: Demo::new(&DATA.games, &DATA.events).with_covers(covers), fallback_log: Mutex::default() }
    }
}

impl Games {
    /// The caller's play log, kept for them: none saved, empty. With no
    /// caller (a unit test), the plugin's own.
    async fn load_play_log(&self) -> Result<Vec<PlayLogEntry>, PluginError> {
        let Some(host) = runtime::host().filter(|_| runtime::caller().is_some()) else {
            return Ok(self.fallback_log.locked().clone());
        };
        let doc = host
            .user_store()
            .get::<Vec<PlayLogEntry>>(PLAY_LOG_COLLECTION, PLAY_LOG_KEY)
            .await
            .map_err(|e| PluginError::Upstream(e.to_string()))?;
        Ok(doc.map(|d| d.value).unwrap_or_default())
    }

    async fn save_play_log(&self, entries: &[PlayLogEntry]) -> Result<(), PluginError> {
        if let Some(host) = runtime::host().filter(|_| runtime::caller().is_some()) {
            host.user_store()
                .put(PLAY_LOG_COLLECTION, PLAY_LOG_KEY, &entries, runtime::Expect::Any)
                .await
                .map_err(|e| PluginError::Upstream(e.to_string()))?
                .map_err(|c| PluginError::Upstream(c.error))?;
            return Ok(());
        }
        *self.fallback_log.locked() = entries.to_vec();
        Ok(())
    }
}

impl Configured for Games {
    type Config = ();

    fn config() -> Result<(), PluginError> {
        Ok(())
    }
}

#[async_trait]
impl Integration for Games {
    fn manifest(&self) -> Manifest {
        let mut games = MediaType::new(GAME, "Games (demo)").icon(ICON).browsed_by(Field::platform().id);
        games.fields = fields();
        Manifest {
            sidebar_groups: vec![SidebarGroup {
                id: "arcade".into(),
                label: "Arcade (demo)".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: 60,
                collapsible: true,
                shareable: false,
                views: vec!["consoles".into(), "play-log".into()],
            }],
            views: vec![
                View {
                    id: "consoles".into(),
                    label: "Consoles (demo)".into(),
                    icon: Some(ICON.into()),
                    section: Section::Main,
                    order: 10,
                    ui: Ui { module: "demo-games.js".into(), element: "palantarr-demo-games-consoles".into() },
                    needs: None,
                    by_media_type: false,
                    unlisted: false,
                    search_results: false,
                    plugins_page: false,
                    reads: vec![],
                },
                View {
                    id: "play-log".into(),
                    label: "Play log (demo)".into(),
                    icon: Some(ICON.into()),
                    section: Section::Main,
                    order: 20,
                    ui: Ui { module: "demo-games.js".into(), element: "palantarr-demo-games-play-log".into() },
                    needs: None,
                    by_media_type: false,
                    unlisted: false,
                    search_results: false,
                    plugins_page: false,
                    reads: vec![],
                },
            ],
            fills: vec![Fill {
                id: "recently-played".into(),
                slot: "home.widget".into(),
                label: "Recently played (demo)".into(),
                order: 45,
                content: FillContent::List,
                ..Default::default()
            }],
            user_collections: vec![UserCollection::new(PLAY_LOG_COLLECTION).labelled("What you played")],
            checks: vec![palantarr_demo_catalogue::catalogue_check()],
            docs: vec![
                Doc::operating("Demo games", "Open-source and homebrew games metadata with sidebar groups"),
                Doc::administering("Demo games", "Sample games metadata with sidebar groups and a play log."),
            ],
            ..Manifest::manager("demo-games", "Demo games", env!("CARGO_PKG_VERSION"), games)
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "demo-games.js").then_some(UiFile::module(include_str!("../ui/demo-games.js")))
    }

    palantarr_sdk::guides!();

    /// Its catalogue, read.
    async fn check_upstream(&self, _c: &()) -> CheckOutcome {
        self.demo.counted(Self::TITLES)
    }
}

impl Showcase for Games {
    type Title = Game;

    const TITLES: &'static str = "open-source / homebrew games loaded";

    fn demo(&self) -> &Demo<Game> {
        &self.demo
    }
}

#[async_trait]
impl Requests for Games {
    async fn request(&self, _c: &(), r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let Some(g) = self.demo.find(&r) else {
            return Err(PluginError::BadRequest(format!("unknown game {}", r.item_id)));
        };
        if g.owned {
            return Ok(RequestOutcome {
                status: RequestStatus::Available,
                message: Some(format!("{} is already in the demo library", g.title)),
            });
        }
        self.demo.take_request(g);
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some(format!("Queued {} (demo)", g.title)) })
    }
}

#[async_trait]
impl Views for Games {
    async fn fill(&self, _c: &(), id: &str, _: FillContext) -> Result<FillData, PluginError> {
        if id != "recently-played" {
            return Err(PluginError::BadRequest(format!("unknown fill {id}")));
        }
        let log = self.load_play_log().await?;
        let items: Vec<ListItem> = if !log.is_empty() {
            log.into_iter()
                .take(5)
                .map(|e| ListItem {
                    title: e.title,
                    subtitle: Some(if e.note.is_empty() {
                        format!("{} min", e.minutes)
                    } else {
                        format!("{} min · {}", e.minutes, e.note)
                    }),
                    image: None,
                    link: Some("#view?plugin=demo-games&id=play-log".into()),
                    at: None,
                    item: None,
                })
                .collect()
        } else {
            DATA.games
                .iter()
                .filter(|g| g.owned)
                .take(4)
                .map(|g| ListItem {
                    title: g.title.clone(),
                    subtitle: Some(format!("{} · {}", g.platform, g.licence)),
                    image: None,
                    link: Some(g.link.clone()),
                    at: None,
                    item: None,
                })
                .collect()
        };
        Ok(FillData::List { items })
    }

    async fn app(&self, _c: &(), req: AppRequest) -> Result<Value, PluginError> {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "consoles") => {
                let mut grouped: BTreeMap<&str, Vec<&Game>> = BTreeMap::new();
                for g in &DATA.games {
                    grouped.entry(g.platform.as_str()).or_default().push(g);
                }
                let platforms: Vec<Value> = grouped
                    .into_iter()
                    .map(|(platform, games)| json!({ "platform": platform, "games": games }))
                    .collect();
                Ok(json!({ "platforms": platforms }))
            }
            ("GET", "play-log") => {
                let entries = self.load_play_log().await?;
                Ok(json!({ "entries": entries }))
            }
            ("POST", "play-log") => {
                let input: LogInput = serde_json::from_value(req.body.unwrap_or(Value::Null))
                    .map_err(|e| PluginError::BadRequest(e.to_string()))?;
                let Some(game) = DATA.games.iter().find(|g| g.id == input.game_id) else {
                    return Err(PluginError::BadRequest(format!("unknown game {}", input.game_id)));
                };
                let mut entries = self.load_play_log().await?;
                let entry = PlayLogEntry {
                    game_id: game.id.clone(),
                    title: game.title.clone(),
                    minutes: input.minutes.clamp(1, 1440),
                    note: input.note.trim().chars().take(200).collect(),
                    played_at: Utc::now().to_rfc3339(),
                };
                entries.insert(0, entry.clone());
                entries.truncate(50);
                self.save_play_log(&entries).await?;
                Ok(json!({ "entry": entry, "entries": entries }))
            }
            _ => Err(PluginError::BadRequest(format!("unknown route {} {}", req.method, req.path))),
        }
    }
}

palantarr_sdk::lacks!(Games: Datasets);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(DemoGames, DemoGames::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::Arc;

    use palantarr_demo_catalogue::day;
    use palantarr_sdk::{CalendarQuery, LibraryQuery, SearchQuery, plugin::Plugin};

    use super::*;

    #[test]
    fn manifest_sidebar_group_and_docs_are_valid() {
        let p = DemoGames::default();
        let m = p.manifest();
        assert_eq!(m.problems(), Vec::<String>::new(), "manifest must have no problems");
        assert_eq!(m.sidebar_groups.len(), 1);
        assert_eq!(m.sidebar_groups[0].id, "arcade");
        assert!(m.sidebar_groups[0].collapsible);
        assert_eq!(m.sidebar_groups[0].views, vec!["consoles", "play-log"]);
        assert_eq!(m.views.len(), 2);
        assert!(p.ui_file("demo-games.js").is_some());
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn library_calendar_search_lookup_request_and_play_log_work() {
        let p = DemoGames::default();

        // Library returns owned games with required fields.
        let lib = p.library(LibraryQuery::default()).await.unwrap();
        assert_eq!(lib.len(), 6);
        assert!(p.library(LibraryQuery::of("movie")).await.unwrap().is_empty());
        let first = &lib[0];
        assert!(first.fields.contains_key("platform"));
        assert!(first.fields.contains_key("players"));
        assert!(first.fields.contains_key("genre"));
        assert!(first.fields.contains_key("year"));
        assert!(first.fields.contains_key("licence"));

        // Calendar returns shifted demo entries inside default window.
        let cal = p.calendar(CalendarQuery { start: day(-7), end: day(28) }).await.unwrap();
        assert_eq!(cal.len(), 3);
        assert!(cal.iter().all(|e| e.label.contains("(demo)")));

        // Search & lookup.
        let hits = p.search(SearchQuery { q: "nes".into(), media_type: Some("game".into()) }).await.unwrap();
        assert_eq!(hits.len(), 2);
        let one = p.item("game", "tobu-tobu-girl").await.unwrap().unwrap();
        assert_eq!(one.title, "Tobu Tobu Girl");

        // Request & status.
        let req = ItemRef { media_type: "game".into(), item_id: "0-ad".into(), variant: None, parts: vec![] };
        let out = p.request(req.clone()).await.unwrap();
        assert_eq!(out.status, RequestStatus::Approved);
        let st = p.request_status(vec![req]).await.unwrap();
        assert_eq!(st[0].status, RequestStatus::Approved);

        // Consoles & play-log app routes + recently-played fill.
        let consoles = p
            .app(AppRequest { method: "GET".into(), path: "consoles".into(), query: Default::default(), body: None })
            .await
            .unwrap();
        assert!(consoles["platforms"].as_array().unwrap().len() >= 3);

        let saved = p
            .app(AppRequest {
                method: "POST".into(),
                path: "play-log".into(),
                query: Default::default(),
                body: Some(json!({ "game_id": "super-tilt-bro", "minutes": 45, "note": "Local 2P match" })),
            })
            .await
            .unwrap();
        assert_eq!(saved["entries"].as_array().unwrap().len(), 1);

        let FillData::List { items } = p.fill("recently-played", FillContext::default()).await.unwrap() else {
            panic!("expected list fill");
        };
        assert_eq!(items[0].title, "Super Tilt Bro.");
        assert!(items[0].subtitle.as_deref().unwrap().contains("45 min"));
    }

    #[test]
    fn a_game_with_a_cover_has_it_as_its_image_credited() {
        let readme = include_str!("../docs/README.md");
        for g in &DATA.games {
            let reference = g.cover.as_ref().map(|_| format!("plugin-image:cover/{GAME}/{}.jpg", g.id));
            assert_eq!(to_item(g).image, reference, "{}", g.title);
            if let Some(cover) = &g.cover {
                assert!(
                    readme.contains(&cover.page) && readme.contains(&cover.licence),
                    "README.md credits {}",
                    g.title
                );
            }
        }
        assert_eq!(Games::default().demo.cover_problems(), Vec::<String>::new(), "each kept in covers/");
    }

    #[tokio::test]
    async fn a_user_with_no_log_sees_none_not_another_s() {
        use palantarr_sdk::http::Method;
        let server = palantarr_sdk::testing::FakeServer::start().await;
        let served = server.serve(DemoGames::default()).await;
        let logged = json!({ "game_id": "super-tilt-bro", "minutes": 45, "note": "no one's" });
        // Logged for no one: the plugin's own fallback.
        assert_eq!(served.call(Method::Post, "/v1/app/play-log", None, Some(&logged)).await.status(), 200);

        let ada: Value = served.call(Method::Get, "/v1/app/play-log", Some("browse"), None).await.json().unwrap();
        assert_eq!(ada["entries"], json!([]), "Ada has no log of her own");
        let fill: Value =
            served.call(Method::Get, "/v1/fills/recently-played", Some("browse"), None).await.json().unwrap();
        assert!(!fill.to_string().contains("no one's"), "{fill}");
    }

    #[tokio::test]
    async fn axum_router_serves_manifest_and_ui() {
        let app: axum::Router = runtime::router(Arc::new(DemoGames::default()));
        let url = format!("{}/v1/manifest", palantarr_sdk::testing::serve(app).await);
        let resp = palantarr_sdk::http::Client::new().get(&url).send().await.unwrap();
        assert_eq!(resp.status(), 200);
        let m: Manifest = resp.json().unwrap();
        assert_eq!(m.id, "demo-games");
        assert_eq!(m.sidebar_groups[0].id, "arcade");
    }
}
