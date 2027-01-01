//! palantarr-plugin-igdb-integration: IGDB API v4 games catalogue provider
//! offering brokered `catalogue.search`, `catalogue.lookup`,
//! `catalogue.tagged`, `discover`, `calendar`, `artwork` proxying, and
//! store-backed metadata caching for upstream outage resilience.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use palantarr_catalogue::{Catalogue, image_kept, manifest, tag_names};
use palantarr_sdk::integration::{Configured, Integration};
use palantarr_sdk::sync::Locked as _;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery, CatalogueLookupRequest,
    CatalogueTaggedRequest, CatalogueTitle, CheckOutcome, DiscoverList, DiscoverRequest, Discovered, Doc, Field,
    FieldKind, ImageSize, Item, Manifest, MediaType, PluginCheck, Setting, SettingKind, TitleAlias,
    catalogue_cache::{self, CatalogueCache},
    http, image_ref, parse_image_ref,
    runtime::{self, ImageResponse, PluginError},
};
use palantarr_titles::media_type::GAME;
use serde::Deserialize;
use serde_json::{Value, json};

mod tagged;

pub const ID: &str = "igdb-integration";

const DEFAULT_AUTH_URL: &str = "https://id.twitch.tv/oauth2/token";
const DEFAULT_API_URL: &str = "https://api.igdb.com/v4";
const DEFAULT_IMAGE_BASE_URL: &str = "https://images.igdb.com/igdb/image/upload";

/// What a game is asked with, in every query: its companies (who
/// developed and published it), collections and franchises with it.
const GAME_FIELDS: &str = "id,name,alternative_names.name,summary,first_release_date,rating,url,cover.image_id,screenshots.image_id,platforms.name,genres.name,involved_companies.company.name,involved_companies.developer,involved_companies.publisher,collections.name,franchises.name";

const GAME_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='6' width='20' height='12' rx='4'/%3E%3Cpath d='M6 12h4M8 10v4M15 11h.01M18 13h.01'/%3E%3C/svg%3E";

/// Resolved runtime configuration for IGDB integration.
#[derive(Clone, Debug)]
pub struct IgdbConfig {
    pub client_id: String,
    pub client_secret: String,
    pub auth_url: String,
    pub api_url: String,
    pub image_base_url: String,
    pub cache_ttl_hours: u64,
}

impl IgdbConfig {
    pub fn now() -> Result<Self, PluginError> {
        let s = runtime::settings();
        let client_id = s.need("clientId")?.to_owned();
        let client_secret = s.need("clientSecret")?.to_owned();
        let auth_url = s.url("authUrl").map(str::to_owned).unwrap_or_else(|| DEFAULT_AUTH_URL.into());
        let api_url = s.url("apiUrl").map(str::to_owned).unwrap_or_else(|| DEFAULT_API_URL.into());
        let image_base_url = s.url("imageBaseUrl").map(str::to_owned).unwrap_or_else(|| DEFAULT_IMAGE_BASE_URL.into());
        let cache_ttl_hours = catalogue_cache::ttl_hours(&s);
        Ok(Self { client_id, client_secret, auth_url, api_url, image_base_url, cache_ttl_hours })
    }
}

#[derive(Clone, Debug)]
struct CachedToken {
    access_token: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default = "default_expires_in")]
    expires_in: i64,
}

fn default_expires_in() -> i64 {
    3600
}

#[derive(Debug, Default, Deserialize)]
struct IgdbNamed {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct IgdbImage {
    #[serde(default)]
    image_id: String,
}

/// A company's part in a game: whether it developed or published it.
#[derive(Debug, Default, Deserialize)]
struct IgdbInvolvedCompany {
    #[serde(default)]
    company: Option<IgdbNamed>,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    publisher: bool,
}

#[derive(Debug, Default, Deserialize)]
struct IgdbGameDto {
    id: u64,
    #[serde(default)]
    name: String,
    /// Its other titles (an original, another region's), as IGDB lists them.
    #[serde(default)]
    alternative_names: Vec<IgdbNamed>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    first_release_date: Option<i64>,
    #[serde(default)]
    rating: Option<f64>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    cover: Option<IgdbImage>,
    #[serde(default)]
    screenshots: Vec<IgdbImage>,
    #[serde(default)]
    platforms: Vec<IgdbNamed>,
    #[serde(default)]
    genres: Vec<IgdbNamed>,
    #[serde(default)]
    involved_companies: Vec<IgdbInvolvedCompany>,
    #[serde(default)]
    collections: Vec<IgdbNamed>,
    #[serde(default)]
    franchises: Vec<IgdbNamed>,
}

#[derive(Debug, Default, Deserialize)]
struct IgdbReleaseDateDto {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    date: Option<i64>,
    #[serde(default)]
    human: Option<String>,
    #[serde(default)]
    game: Option<IgdbGameDto>,
}

/// Sanitizes an untrusted string for IGDB Apicalypse quoted literals:
/// strips control characters and semicolons, escapes `\` and `"`, and caps length.
pub fn escape_apicalypse(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.trim().chars().take(160) {
        if c.is_control() || c == ';' {
            continue;
        }
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out
}

fn is_safe_image_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

fn normalize_game(dto: IgdbGameDto) -> CatalogueTitle {
    let id = dto.id.to_string();
    let release_dt = dto.first_release_date.and_then(|ts| Utc.timestamp_opt(ts, 0).single());
    let release_date = release_dt.map(|d| d.format("%Y-%m-%d").to_string());
    let year = release_dt.and_then(|d| d.format("%Y").to_string().parse::<i32>().ok());
    let platforms: Vec<String> =
        dto.platforms.into_iter().map(|p| p.name.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    let genres: Vec<String> =
        dto.genres.into_iter().map(|g| g.name.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    let subtitle_parts: Vec<String> = [
        (!platforms.is_empty()).then(|| platforms.iter().take(2).cloned().collect::<Vec<_>>().join(", ")),
        year.map(|y| y.to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let subtitle = (!subtitle_parts.is_empty()).then(|| subtitle_parts.join(" · "));
    let image = dto.cover.map(|c| c.image_id).filter(|i| is_safe_image_id(i)).map(|i| image_ref(format!("cover/{i}")));
    let backdrop = dto
        .screenshots
        .into_iter()
        .map(|s| s.image_id)
        .find(|i| is_safe_image_id(i))
        .map(|i| image_ref(format!("screenshot/{i}")));
    let rating = dto.rating.filter(|r| r.is_finite() && *r > 0.0).map(|r| palantarr_sdk::rounded(r / 10.0, 1));
    let mut external_ids = BTreeMap::new();
    external_ids.insert(palantarr_titles::scheme::IGDB.into(), id.clone());
    let aliases = aliases_of(&dto.name, dto.alternative_names);
    let fields = game_tags(&dto.involved_companies, &dto.collections, &dto.franchises, platforms);
    CatalogueTitle {
        id,
        media_type: GAME.into(),
        title: dto.name,
        subtitle,
        year,
        release_date,
        overview: dto.summary.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
        image,
        backdrop,
        link: dto.url.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()),
        genres,
        rating,
        external_ids,
        aliases,
        fields,
        ..Default::default()
    }
}

/// A game's tags: the platforms it came out on, its developers as its
/// studios, its publishers, and its collections then franchises as its
/// collections.
fn game_tags(
    companies: &[IgdbInvolvedCompany],
    collections: &[IgdbNamed],
    franchises: &[IgdbNamed],
    platforms: Vec<String>,
) -> BTreeMap<String, Value> {
    let companies_that = |did: fn(&IgdbInvolvedCompany) -> bool| {
        tag_names(companies.iter().filter(|c| did(c)).filter_map(|c| c.company.as_ref()).map(|c| c.name.as_str()))
    };
    [
        (RELEASED_ON, platforms),
        ("studio", companies_that(|c| c.developer)),
        ("publisher", companies_that(|c| c.publisher)),
        ("collection", tag_names(collections.iter().chain(franchises).map(|n| n.name.as_str()))),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(prefix, names)| (prefix.into(), json!(names)))
    .collect()
}

/// A game's alternative names as its aliases: each once, none its `name`.
fn aliases_of(name: &str, alternative: Vec<IgdbNamed>) -> Vec<TitleAlias> {
    let mut aliases: Vec<TitleAlias> = vec![];
    for alt in alternative {
        let title = alt.name.trim();
        if !title.is_empty() && title != name.trim() && !aliases.iter().any(|a| a.title == title) {
            aliases.push(TitleAlias::new(title));
        }
    }
    aliases
}

/// A game's cover and backdrop, as the references this plugin serves them
/// by.
fn artwork_of(g: CatalogueTitle) -> ArtworkMatch {
    let served = |path: Option<String>| path.and_then(|p| parse_image_ref(&p).map(str::to_owned));
    let roles = [(ArtworkRole::Cover, served(g.image)), (ArtworkRole::Backdrop, served(g.backdrop))]
        .into_iter()
        .filter_map(|(role, reference)| Some((role, reference?)))
        .collect::<std::collections::BTreeMap<_, _>>();
    ArtworkMatch::from(roles)
}

/// The field of the platforms a game was released on: a list, its own id
/// beside a held copy's one `platform`.
const RELEASED_ON: &str = "released_on";

fn game_fields() -> Vec<Field> {
    vec![
        Field::new(RELEASED_ON, "Released on", FieldKind::Tags),
        Field::genre(),
        Field::year(),
        Field::rating(),
        Field::new("release_date", "Release date", FieldKind::Text),
        Field::studio(),
        Field::publisher(),
        Field::collection(),
    ]
}

/// IGDB integration plugin.
#[derive(Clone, Default)]
pub struct Igdb {
    http: http::Client,
    token: Arc<Mutex<Option<CachedToken>>>,
    cache: CatalogueCache,
}

impl Igdb {
    /// Seeds a cached game entry with a custom timestamp (for testing fresh vs stale fallback).
    pub fn seed_cache_entry(&self, game: CatalogueTitle, cached_at: DateTime<Utc>) {
        let key = game.id.clone();
        self.cache.seed(&key, game, cached_at);
    }

    async fn fetch_token(&self, cfg: &IgdbConfig) -> Result<String, PluginError> {
        let resp = self
            .http
            .post(&cfg.auth_url)
            .query_pair("client_id", &cfg.client_id)
            .query_pair("client_secret", &cfg.client_secret)
            .query_pair("grant_type", "client_credentials")
            .send()
            .await
            .map_err(|e| e.failed("Twitch OAuth request"))?
            .answered("Twitch OAuth")?;
        let body: TokenResponse =
            resp.json().map_err(|e| PluginError::Upstream(format!("bad Twitch OAuth response: {e}")))?;
        let ttl = (body.expires_in - 60).max(30);
        let expires_at = Utc::now() + ChronoDuration::seconds(ttl);
        *self.token.locked() = Some(CachedToken { access_token: body.access_token.clone(), expires_at });
        Ok(body.access_token)
    }

    async fn bearer_token(&self, cfg: &IgdbConfig, force_refresh: bool) -> Result<String, PluginError> {
        if !force_refresh {
            let guard = self.token.locked();
            if let Some(t) = guard.as_ref()
                && t.expires_at > Utc::now()
            {
                return Ok(t.access_token.clone());
            }
        }
        self.fetch_token(cfg).await
    }

    async fn apicalypse_post<T: serde::de::DeserializeOwned>(
        &self,
        cfg: &IgdbConfig,
        endpoint: &str,
        params: &[(String, String)],
    ) -> Result<T, PluginError> {
        let url = format!("{}/{endpoint}", cfg.api_url.trim_end_matches('/'));
        // Apicalypse, in the body: IGDB reads no query from the URL.
        let query: String = params.iter().map(|(k, v)| format!("{k} {v}; ")).collect();
        for attempt in 0..2 {
            let token = self.bearer_token(cfg, attempt == 1).await?;
            let resp = self
                .http
                .post(&url)
                .body(query.trim_end().as_bytes().to_vec())
                .header("content-type", "text/plain")
                .header("client-id", &cfg.client_id)
                .bearer_auth(&token)
                .header("accept", "application/json")
                .send()
                .await
                .map_err(|e| e.failed(&format!("IGDB {endpoint} request")))?;
            if resp.status() == 401 && attempt == 0 {
                *self.token.locked() = None;
                continue;
            }
            let resp = resp.answered(&format!("IGDB {endpoint}"))?;
            self.cache.reached();
            return resp.json().map_err(|e| PluginError::Upstream(format!("bad IGDB {endpoint} JSON: {e}")));
        }
        Err(PluginError::refused(format!("IGDB {endpoint} returned HTTP 401 after token refresh")))
    }

    pub async fn search_games_with(
        &self,
        cfg: &IgdbConfig,
        query: &str,
        platform: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let escaped = escape_apicalypse(query);
        let limit = limit.clamp(1, 50);
        let mut params = vec![("fields".into(), GAME_FIELDS.into()), ("limit".into(), limit.to_string())];
        if !escaped.is_empty() {
            params.push(("search".into(), format!("\"{escaped}\"")));
        }
        if let Some(plat) = platform.map(escape_apicalypse).filter(|s| !s.is_empty()) {
            params.push(("where".into(), format!("platforms.name ~ *\"{plat}\"*")));
        }
        let dtos: Vec<IgdbGameDto> = self.apicalypse_post(cfg, "games", &params).await?;
        let mut out = Vec::with_capacity(dtos.len());
        for dto in dtos {
            let g = normalize_game(dto);
            self.cache.found(&g.id, &g);
            out.push(g);
        }
        Ok(out)
    }

    pub async fn lookup_game_with(
        &self,
        cfg: &IgdbConfig,
        raw_id: &str,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        let id = raw_id.trim();
        // An id that can't be IGDB's names no game of it.
        let Ok(num_id) = id.parse::<u64>() else {
            return Ok(None);
        };
        let id_str = num_id.to_string();

        let params = vec![
            ("fields".into(), GAME_FIELDS.into()),
            ("where".into(), format!("id = {num_id}")),
            ("limit".into(), "1".into()),
        ];
        let fetched = async {
            let mut dtos: Vec<IgdbGameDto> = self.apicalypse_post(cfg, "games", &params).await?;
            Ok(dtos.pop().map(normalize_game))
        };
        self.cache.lookup(&id_str, cfg.cache_ttl_hours, fetched).await
    }

    /// Discover as of `now` (upcoming is the 90 days after it).
    pub async fn discover_at(
        &self,
        cfg: &IgdbConfig,
        payload: Value,
        now: DateTime<Utc>,
    ) -> Result<Value, PluginError> {
        let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        if !req.wants_media(GAME) {
            return Ok(json!(Discovered::default()));
        }
        let limit = req.limit_or(12, 30);
        let (now_ts, future_ts) = (now.timestamp(), (now + ChronoDuration::days(90)).timestamp());
        let wanted = [
            // The most rated, not the best rated: a game rated by one person
            // at 100 isn't popular.
            ("popular", "Popular games", "total_rating_count != null".to_owned(), "total_rating_count desc"),
            (
                "upcoming",
                "Upcoming games",
                format!("first_release_date >= {now_ts} & first_release_date <= {future_ts}"),
                "first_release_date asc",
            ),
        ];
        let mut lists = Vec::new();
        for (id, label, filter, sort) in wanted {
            if !req.wants_list(id) {
                continue;
            }
            let params = vec![
                ("fields".into(), GAME_FIELDS.into()),
                ("where".into(), filter),
                ("sort".into(), sort.into()),
                ("limit".into(), limit.to_string()),
            ];
            let dtos: Vec<IgdbGameDto> = self.apicalypse_post(cfg, "games", &params).await?;
            let items = dtos.into_iter().map(|d| Item::from(normalize_game(d)).into()).collect();
            lists.push(DiscoverList { id: id.into(), label: label.into(), items });
        }

        Ok(json!(Discovered { lists, ..Default::default() }))
    }
}

impl Configured for Igdb {
    type Config = IgdbConfig;

    fn config() -> Result<IgdbConfig, PluginError> {
        IgdbConfig::now()
    }
}

#[async_trait]
impl Integration for Igdb {
    fn manifest(&self) -> Manifest {
        let mut game = MediaType::new(GAME, "Games").icon(GAME_ICON);
        game.fields = game_fields();
        Manifest {
            allowed_hosts: vec!["id.twitch.tv".into(), "api.igdb.com".into(), "images.igdb.com".into()],
            settings: vec![
                Setting::new("clientId", "Twitch Client ID", SettingKind::Text)
                    .required()
                    .describe("Twitch Developer application Client ID used to authenticate with IGDB v4"),
                Setting::new("clientSecret", "Twitch Client Secret", SettingKind::Secret)
                    .required()
                    .describe("Twitch Developer application Client Secret"),
                Setting::new("authUrl", "OAuth token URL", SettingKind::Url)
                    .default_value(DEFAULT_AUTH_URL)
                    .describe("Twitch OAuth2 token endpoint (override for proxies or testing)"),
                Setting::new("apiUrl", "IGDB API URL", SettingKind::Url)
                    .default_value(DEFAULT_API_URL)
                    .describe("IGDB API v4 base URL"),
                Setting::new("imageBaseUrl", "IGDB Image URL", SettingKind::Url)
                    .default_value(DEFAULT_IMAGE_BASE_URL)
                    .describe("IGDB image CDN base URL"),
                catalogue_cache::ttl_setting("game", "IGDB"),
            ],
            checks: vec![PluginCheck { id: "upstream".into(), label: "IGDB & Twitch OAuth".into() }],
            docs: vec![
                Doc::operating("IGDB", "IGDB supplies game information and artwork."),
                Doc::administering("IGDB", "Twitch OAuth2 setup, metadata caching, and brokered catalogue search"),
            ],
            ..manifest::<Self>(
                ID,
                "IGDB",
                env!("CARGO_PKG_VERSION"),
                vec![game],
                vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
                &[palantarr_titles::scheme::IGDB],
            )
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, cfg: &IgdbConfig) -> CheckOutcome {
        let params = vec![("fields".into(), "id".into()), ("limit".into(), "1".into())];
        match self.apicalypse_post::<Vec<Value>>(cfg, "games", &params).await {
            Ok(_) => CheckOutcome {
                ok: true,
                message: format!("Authenticated with Twitch OAuth and reached {}", cfg.api_url),
            },
            Err(e) => CheckOutcome { ok: false, message: self.cache.checked(&e) },
        }
    }
}

#[async_trait]
impl Catalogue for Igdb {
    const CALENDAR: bool = true;
    const DISCOVER: bool = true;
    const TAGGED: bool = true;

    async fn search(
        &self,
        cfg: &IgdbConfig,
        query: &str,
        media_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        if media_type.is_some_and(|mt| mt != GAME) {
            return Ok(vec![]);
        }
        self.search_games_with(cfg, query, None, limit).await
    }

    async fn lookup(
        &self,
        cfg: &IgdbConfig,
        req: CatalogueLookupRequest,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        if !req.wants_media(GAME) {
            return Ok(None);
        }
        let target_id = req.external_ids.get(palantarr_titles::scheme::IGDB).map(String::as_str).or(req.id.as_deref());
        let Some(id) = target_id.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        self.lookup_game_with(cfg, id).await
    }

    async fn title(&self, cfg: &IgdbConfig, media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, PluginError> {
        if media_type != GAME {
            return Ok(None);
        }
        self.lookup_game_with(cfg, id).await
    }

    async fn calendar(&self, cfg: &IgdbConfig, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let start_ts = q.start.and_hms_opt(0, 0, 0).expect("midnight is a time of day").and_utc().timestamp();
        let end_ts = q.end.and_hms_opt(23, 59, 59).expect("23:59:59 is a time of day").and_utc().timestamp();
        let params = vec![
            (
                "fields".into(),
                "id,date,human,game.id,game.name,game.summary,game.first_release_date,game.rating,game.url,game.cover.image_id,game.platforms.name,game.genres.name"
                    .into(),
            ),
            ("where".into(), format!("date >= {start_ts} & date <= {end_ts} & game != null")),
            ("sort".into(), "date asc".into()),
            ("limit".into(), "50".into()),
        ];
        let releases: Vec<IgdbReleaseDateDto> = self.apicalypse_post(cfg, "release_dates", &params).await?;
        let mut out = Vec::new();
        // A release date per platform: a game is listed once a day.
        let mut seen = std::collections::HashSet::new();
        for r in releases {
            let (Some(ts), Some(game_dto)) = (r.date, r.game) else { continue };
            let Some(at) = Utc.timestamp_opt(ts, 0).single() else { continue };
            let g = normalize_game(game_dto);
            if !seen.insert((g.id.clone(), at.date_naive())) {
                continue;
            }
            self.cache.found(&g.id, &g);
            out.push(CalendarEntry {
                id: format!("rel-{}", if r.id > 0 { r.id.to_string() } else { g.id.clone() }),
                media_type: GAME.into(),
                title: g.title,
                subtitle: g.subtitle.or(r.human),
                label: "Release".into(),
                at,
                all_day: true,
                available: false,
                image: g.image,
                link: g.link,
                ..Default::default()
            });
        }
        Ok(out)
    }

    async fn discover(&self, cfg: &IgdbConfig, payload: Value) -> Result<Value, PluginError> {
        self.discover_at(cfg, payload, Utc::now()).await
    }

    async fn tagged(&self, cfg: &IgdbConfig, req: CatalogueTaggedRequest) -> Result<Vec<CatalogueTitle>, PluginError> {
        self.tagged_with(cfg, &req).await
    }

    async fn artwork_resolve(
        &self,
        cfg: &IgdbConfig,
        req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        let mut out = Vec::with_capacity(req.items.len());
        for item in req.items {
            let igdb_id = item.external_ids.get(palantarr_titles::scheme::IGDB).filter(|_| item.media_type == GAME);
            // No record, or an id that isn't one, is no art; IGDB failing is
            // that item's error, reported rather than taken for none.
            out.push(match igdb_id {
                Some(id) => match self.lookup_game_with(cfg, id).await {
                    Ok(game) => game.map(artwork_of).unwrap_or_default(),
                    Err(e) => ArtworkMatch::failed(e.to_string()),
                },
                None => ArtworkMatch::default(),
            });
        }
        Ok(out)
    }

    async fn image(&self, cfg: &IgdbConfig, path: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some((kind, image_id)) = path.split_once('/') else {
            return Ok(None);
        };
        if !is_safe_image_id(image_id) {
            return Err(PluginError::BadRequest("invalid IGDB image id".into()));
        }
        let preset = match (kind, size) {
            ("cover", ImageSize::Thumb) => "t_cover_small",
            ("cover", _) => "t_cover_big",
            ("screenshot", ImageSize::Thumb) => "t_screenshot_med",
            ("screenshot", ImageSize::Full) => "t_1080p",
            ("screenshot", _) => "t_720p",
            _ => return Ok(None),
        };
        let url = format!("{}/{preset}/{image_id}.jpg", cfg.image_base_url.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("IGDB image fetch failed: {e}")))?;
        image_kept(resp, "image/jpeg")
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_catalogue::Provider<Igdb>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_games_developers_are_its_studios_its_publishers_and_its_collections_and_franchises() {
        let dto: IgdbGameDto = serde_json::from_value(json!({
            "id": 7,
            "name": "Orbit Line",
            "involved_companies": [
                { "company": { "name": "Northlight" }, "developer": true, "publisher": true },
                { "company": { "name": "Harbour Works" }, "developer": true },
                { "company": { "name": "Channel Nine" }, "publisher": true },
                { "company": { "name": "Porting House" }, "porting": true },
                { "company": { "name": " " }, "developer": true },
                { "developer": true }
            ],
            "collections": [{ "name": "Orbit Line" }],
            "franchises": [{ "name": "Orbit" }, { "name": "Orbit Line" }]
        }))
        .unwrap();
        let fields = Item::from(normalize_game(dto)).fields;
        assert_eq!(fields.get("studio"), Some(&json!(["Northlight", "Harbour Works"])));
        assert_eq!(fields.get("publisher"), Some(&json!(["Northlight", "Channel Nine"])));
        assert_eq!(fields.get("collection"), Some(&json!(["Orbit Line", "Orbit"])), "each once");
        let declared: Vec<String> = game_fields().into_iter().map(|f| f.id).collect();
        assert!(fields.keys().all(|k| declared.contains(k)), "{fields:?}");
    }

    #[test]
    fn a_game_without_companies_or_collections_has_none() {
        let dto: IgdbGameDto = serde_json::from_value(json!({ "id": 7, "name": "Orbit Line" })).unwrap();
        let fields = Item::from(normalize_game(dto)).fields;
        assert!(["studio", "publisher", "collection"].iter().all(|p| !fields.contains_key(*p)), "{fields:?}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_catalogue::brokered;
    use palantarr_corpus::{Case, Upstream, outcome};
    use palantarr_sdk::testing::{self, Answer};

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(g: &Igdb, c: &IgdbConfig, case: &Case) -> Value {
        match case.call.as_str() {
            "check.upstream" => json!(g.check_upstream(c).await),
            "catalogue.search" => outcome(brokered(g, c, "catalogue.search", case.input.clone()).await),
            "catalogue.lookup" => outcome(brokered(g, c, "catalogue.lookup", case.input.clone()).await),
            "catalogue.tagged" => outcome(brokered(g, c, "catalogue.tagged", case.input.clone()).await),
            // As of the day it was recorded: upcoming is relative to it.
            "discover" => {
                outcome(g.discover_at(c, case.input.clone(), "2026-12-03T00:00:00Z".parse().expect("a time")).await)
            }
            "calendar" => outcome(g.calendar(c, case.args()).await),
            other => panic!("{}: no call {other}", case.case),
        }
    }

    /// IGDB is recorded; Twitch's token exchange isn't IGDB's, so it is
    /// answered here with the corpus's secret (recording, a live token the
    /// recorder fetched; the app's own secret never reaches the test).
    #[tokio::test]
    async fn held_to_what_igdb_answers() {
        // Every query is a POST to one place, told apart by its body.
        let up = Upstream::start(DIR).await;
        let token = up.secret().to_owned();
        let auth =
            testing::Upstream::start(move |_| Answer::json(json!({ "access_token": token, "expires_in": 3600 }))).await;
        let c = IgdbConfig {
            client_id: up.value("client_id"),
            client_secret: "unused".into(),
            auth_url: auth.url().into(),
            api_url: up.url().into(),
            image_base_url: DEFAULT_IMAGE_BASE_URL.into(),
            cache_ttl_hours: catalogue_cache::DEFAULT_TTL_HOURS,
        };
        let g = Igdb::default();
        up.hold(async |case| call(&g, &c, case).await).await;
    }
}
