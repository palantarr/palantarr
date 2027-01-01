//! palantarr-plugin-tmdb-integration: native TMDB API v3 film & TV catalogue
//! provider offering brokered `catalogue.search`, `catalogue.lookup` (with
//! `external_ids` and hierarchical TV season/episode `parts`),
//! `catalogue.tagged`, `discover`, `calendar`, `artwork` proxying, and
//! store-backed TTL metadata caching with stale outage fallback.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use futures::{StreamExt, future, stream};
use palantarr_catalogue::{Catalogue, image_kept, manifest, tag_names};
use palantarr_sdk::integration::{Configured, Integration};
use palantarr_sdk::sync::Locked as _;
use palantarr_sdk::{
    ArtworkLookup, ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery,
    CatalogueLookupRequest, CatalogueTaggedRequest, CatalogueTitle, CheckOutcome, DiscoverList, DiscoverRequest,
    Discovered, Doc, Field, FieldKind, ImageSize, Item, ItemPart, Manifest, MediaType, PluginCheck, Setting,
    SettingKind, TitleAlias,
    catalogue_cache::{self, CatalogueCache},
    http, image_ref, parse_image_ref,
    runtime::{self, ImageResponse, PluginError},
};
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::Deserialize;
use serde_json::{Value, json};

mod tagged;

pub const ID: &str = "tmdb-integration";

const DEFAULT_API_URL: &str = "https://api.themoviedb.org/3";
const DEFAULT_IMAGE_BASE_URL: &str = "https://image.tmdb.org/t/p";
const DEFAULT_LANGUAGE: &str = "en-US";
/// What a film's details are asked with.
const MOVIE_APPENDED: &str = "alternative_titles,credits,external_ids,images";
/// What a show's details are asked with: its credits over every season.
const SERIES_APPENDED: &str = "aggregate_credits,alternative_titles,episode_groups,external_ids,images";

const MOVIE_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='2' width='20' height='20' rx='2.18'/%3E%3Cline x1='7' y1='2' x2='7' y2='22'/%3E%3Cline x1='17' y1='2' x2='17' y2='22'/%3E%3Cline x1='2' y1='12' x2='22' y2='12'/%3E%3C/svg%3E";
const TV_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='7' width='20' height='15' rx='2'/%3E%3Cpolyline points='17 2 12 7 7 2'/%3E%3C/svg%3E";

/// Resolved runtime configuration for TMDB integration.
#[derive(Clone, Debug)]
pub struct TmdbConfig {
    /// Either a TMDB v4 Bearer Read Access Token (JWT) or a TMDB v3 API key.
    pub api_token: String,
    pub api_url: String,
    pub image_base_url: String,
    pub language: String,
    pub region: Option<String>,
    pub cache_ttl_hours: u64,
}

impl TmdbConfig {
    pub fn now() -> Result<Self, PluginError> {
        let s = runtime::settings();
        let api_token = s
            .text("apiToken")
            .ok_or_else(|| PluginError::Upstream("tmdb-integration apiToken isn't set".into()))?
            .to_owned();
        let api_url = s.url("apiUrl").map(str::to_owned).unwrap_or_else(|| DEFAULT_API_URL.into());
        let image_base_url = s.url("imageBaseUrl").map(str::to_owned).unwrap_or_else(|| DEFAULT_IMAGE_BASE_URL.into());
        let language = s.text("language").unwrap_or(DEFAULT_LANGUAGE).to_owned();
        let region = s.text("region").map(str::to_owned);
        let cache_ttl_hours = catalogue_cache::ttl_hours(&s);
        Ok(Self { api_token, api_url, image_base_url, language, region, cache_ttl_hours })
    }

    /// TMDB Read Access Tokens are JWTs (contain `.` or are > 48 chars);
    /// classic v3 API keys are 32-character hex strings passed via `api_key`.
    pub fn is_bearer_token(&self) -> bool {
        self.api_token.contains('.') || self.api_token.len() > 48
    }
}

#[derive(Debug, Default, Deserialize)]
struct PagedResults<T> {
    #[serde(default)]
    results: Vec<T>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbNamed {
    #[serde(default)]
    name: String,
}

/// Who made a title: a film's `credits`, a show's `aggregate_credits`.
#[derive(Debug, Default, Deserialize)]
struct TmdbCredits {
    #[serde(default)]
    cast: Vec<TmdbCastMember>,
    #[serde(default)]
    crew: Vec<TmdbCrewMember>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbCastMember {
    #[serde(default)]
    name: String,
    /// Its billing, from 0.
    #[serde(default)]
    order: u32,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbCrewMember {
    #[serde(default)]
    name: String,
    #[serde(default)]
    job: String,
    #[serde(default)]
    department: String,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbExternalIds {
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    tvdb_id: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbImages {
    #[serde(default)]
    logos: Vec<TmdbImageFile>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbImageFile {
    #[serde(default)]
    file_path: String,
    #[serde(default)]
    iso_639_1: Option<String>,
}

/// TMDB's other names for a title: a film's `titles`, a show's `results`.
#[derive(Debug, Default, Deserialize)]
struct TmdbAlternativeTitles {
    #[serde(default, alias = "results")]
    titles: Vec<TmdbNamedTitle>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbNamedTitle {
    #[serde(default)]
    title: String,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbSearchDto {
    id: u64,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default)]
    genre_ids: Vec<u32>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbMovieDetailDto {
    id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    alternative_titles: Option<TmdbAlternativeTitles>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    genres: Vec<TmdbNamed>,
    #[serde(default)]
    credits: Option<TmdbCredits>,
    #[serde(default)]
    production_companies: Vec<TmdbNamed>,
    #[serde(default)]
    belongs_to_collection: Option<TmdbNamed>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    images: Option<TmdbImages>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbSeasonSummary {
    #[serde(default)]
    season_number: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    air_date: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbTvDetailDto {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    alternative_titles: Option<TmdbAlternativeTitles>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    genres: Vec<TmdbNamed>,
    #[serde(default)]
    aggregate_credits: Option<TmdbCredits>,
    #[serde(default)]
    created_by: Vec<TmdbNamed>,
    #[serde(default)]
    networks: Vec<TmdbNamed>,
    #[serde(default)]
    production_companies: Vec<TmdbNamed>,
    #[serde(default)]
    seasons: Vec<TmdbSeasonSummary>,
    #[serde(default)]
    episode_groups: Option<PagedResults<TmdbEpisodeGroupSummary>>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    images: Option<TmdbImages>,
}

/// One of a show's episode groups: another order of its episodes.
#[derive(Debug, Default, Deserialize)]
struct TmdbEpisodeGroupSummary {
    #[serde(default)]
    id: String,
    /// 2 is an absolute order.
    #[serde(default, rename = "type")]
    kind: u32,
    #[serde(default)]
    episode_count: u32,
    #[serde(default)]
    group_count: u32,
}

/// An episode group's lists, each of episodes in its order.
#[derive(Debug, Default, Deserialize)]
struct TmdbEpisodeGroupDto {
    #[serde(default)]
    groups: Vec<TmdbEpisodeList>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbEpisodeList {
    #[serde(default)]
    episodes: Vec<TmdbGroupedEpisode>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbGroupedEpisode {
    #[serde(default)]
    season_number: u32,
    #[serde(default)]
    episode_number: u32,
    #[serde(default)]
    order: u32,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbEpisodeDto {
    #[serde(default)]
    episode_number: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    air_date: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbSeasonDetailDto {
    #[serde(default)]
    episodes: Vec<TmdbEpisodeDto>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbFindResponse {
    #[serde(default)]
    movie_results: Vec<TmdbSearchDto>,
    #[serde(default)]
    tv_results: Vec<TmdbSearchDto>,
}

fn is_safe_image_file(file: &str) -> bool {
    !file.is_empty()
        && file.len() <= 128
        && !file.contains("..")
        && file.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn proxy_image_ref(kind: &str, raw_path: Option<&str>) -> Option<String> {
    let trimmed = raw_path?.trim().trim_start_matches('/');
    is_safe_image_file(trimmed).then(|| image_ref(format!("{kind}/{trimmed}")))
}

fn round_rating(r: Option<f64>) -> Option<f64> {
    r.filter(|v| v.is_finite() && *v > 0.0).map(|v| palantarr_sdk::rounded(v, 1))
}

fn pick_logo(images: Option<&TmdbImages>) -> Option<String> {
    let logos = &images?.logos;
    let chosen = logos.iter().find(|l| l.iso_639_1.as_deref() == Some("en")).or_else(|| logos.first())?;
    proxy_image_ref("logo", Some(&chosen.file_path))
}

/// TMDB's genres: each id, its name, and whether films and shows have it.
const GENRES: [(u32, &str, bool, bool); 27] = [
    (28, "Action", true, false),
    (12, "Adventure", true, false),
    (16, "Animation", true, true),
    (35, "Comedy", true, true),
    (80, "Crime", true, true),
    (99, "Documentary", true, true),
    (18, "Drama", true, true),
    (10751, "Family", true, true),
    (14, "Fantasy", true, false),
    (36, "History", true, false),
    (27, "Horror", true, false),
    (10402, "Music", true, false),
    (9648, "Mystery", true, true),
    (10749, "Romance", true, false),
    (878, "Science Fiction", true, false),
    (10770, "TV Movie", true, false),
    (53, "Thriller", true, false),
    (10752, "War", true, false),
    (37, "Western", true, true),
    (10759, "Action & Adventure", false, true),
    (10762, "Kids", false, true),
    (10763, "News", false, true),
    (10764, "Reality", false, true),
    (10765, "Sci-Fi & Fantasy", false, true),
    (10766, "Soap", false, true),
    (10767, "Talk", false, true),
    (10768, "War & Politics", false, true),
];

fn genre_name(id: u32) -> Option<&'static str> {
    GENRES.iter().find(|g| g.0 == id).map(|g| g.1)
}

/// What each of TMDB's answers says of a title alike.
struct Basics<'a> {
    id: u64,
    media_type: &'a str,
    title: String,
    release_date: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    vote_average: Option<f64>,
    genres: Vec<String>,
    imdb: Option<String>,
    tvdb: Option<u64>,
}

/// `s` trimmed, if anything's left.
fn trimmed(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// A title as `b` has it: the rest is filled in over it.
fn title_of(b: Basics<'_>) -> CatalogueTitle {
    let id = b.id.to_string();
    let release_date = trimmed(b.release_date);
    let year = release_date.as_deref().and_then(palantarr_sdk::year_of);
    let mut external_ids = BTreeMap::from([(palantarr_titles::scheme::TMDB.into(), id.clone())]);
    if let Some(imdb) = trimmed(b.imdb) {
        external_ids.insert(palantarr_titles::scheme::IMDB.into(), imdb);
    }
    if let Some(tvdb) = b.tvdb {
        external_ids.insert(palantarr_titles::scheme::TVDB.into(), tvdb.to_string());
    }
    let tmdb_kind = if b.media_type == MOVIE { "movie" } else { "tv" };
    CatalogueTitle {
        link: Some(format!("https://www.themoviedb.org/{tmdb_kind}/{id}")),
        id,
        media_type: b.media_type.into(),
        title: b.title,
        subtitle: year.map(|y| y.to_string()),
        year,
        release_date,
        overview: trimmed(b.overview),
        image: proxy_image_ref("poster", b.poster_path.as_deref()),
        backdrop: proxy_image_ref("backdrop", b.backdrop_path.as_deref()),
        genres: b.genres,
        rating: round_rating(b.vote_average),
        external_ids,
        ..Default::default()
    }
}

/// A title's other names than `title`: its original (in its `language`),
/// then TMDB's alternative titles, each once.
fn aliases_of(
    title: &str,
    original: Option<String>,
    language: Option<String>,
    alternative: Option<TmdbAlternativeTitles>,
) -> Vec<TitleAlias> {
    let original = trimmed(original).map(|t| match trimmed(language) {
        Some(lang) => TitleAlias::new(t).lang(lang),
        None => TitleAlias::new(t),
    });
    let others = alternative.unwrap_or_default().titles.into_iter().filter_map(|t| trimmed(Some(t.title)));
    let mut aliases: Vec<TitleAlias> = vec![];
    for alias in original.into_iter().chain(others.map(TitleAlias::new)) {
        if alias.title != title.trim() && !aliases.iter().any(|a| a.title == alias.title) {
            aliases.push(alias);
        }
    }
    aliases
}

/// The names of `genres`, any blank left out.
fn genre_names(genres: Vec<TmdbNamed>) -> Vec<String> {
    genres.into_iter().map(|g| g.name).filter(|s| !s.trim().is_empty()).collect()
}

/// `credits`' cast, by billing.
fn cast_of(credits: Option<&TmdbCredits>) -> Vec<String> {
    let mut cast: Vec<&TmdbCastMember> = credits.map(|c| c.cast.iter().collect()).unwrap_or_default();
    cast.sort_by_key(|m| m.order);
    tag_names(cast.into_iter().map(|m| m.name.clone()))
}

/// `credits`' crew that `takes` takes.
fn crew_of(credits: Option<&TmdbCredits>, takes: impl Fn(&TmdbCrewMember) -> bool) -> Vec<String> {
    let crew = credits.map(|c| c.crew.as_slice()).unwrap_or_default();
    tag_names(crew.iter().filter(|m| takes(m)).map(|m| m.name.clone()))
}

/// `tags` as an item's fields: each prefix with names.
fn tag_fields<const N: usize>(tags: [(&str, Vec<String>); N]) -> BTreeMap<String, Value> {
    tags.into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(prefix, names)| (prefix.into(), json!(names)))
        .collect()
}

/// A film's tags: its directors, top-billed cast, writers (its
/// authors), production companies and collection.
fn movie_tags(dto: &TmdbMovieDetailDto) -> BTreeMap<String, Value> {
    let credits = dto.credits.as_ref();
    let names = |named: &[TmdbNamed]| tag_names(named.iter().map(|n| n.name.clone()));
    tag_fields([
        ("director", crew_of(credits, |m| m.job == "Director")),
        ("cast", cast_of(credits)),
        ("author", crew_of(credits, |m| m.department == "Writing")),
        ("studio", names(&dto.production_companies)),
        ("collection", names(dto.belongs_to_collection.as_slice())),
    ])
}

/// A show's tags: its top-billed cast over every season, its creators as
/// its authors, and its networks then production companies as its studios.
fn series_tags(dto: &TmdbTvDetailDto) -> BTreeMap<String, Value> {
    let studios = dto.networks.iter().chain(&dto.production_companies).map(|n| n.name.clone());
    tag_fields([
        ("cast", cast_of(dto.aggregate_credits.as_ref())),
        ("author", tag_names(dto.created_by.iter().map(|n| n.name.clone()))),
        ("studio", tag_names(studios)),
    ])
}

fn normalize_search_dto(dto: TmdbSearchDto, fallback_type: &str) -> Option<CatalogueTitle> {
    let media_type = match dto.media_type.as_deref() {
        Some("movie") => MOVIE,
        Some("tv") => SERIES,
        Some(_) => return None,
        None => fallback_type,
    };
    Some(title_of(Basics {
        id: dto.id,
        media_type,
        title: trimmed(dto.title.or(dto.name))?,
        release_date: dto.release_date.or(dto.first_air_date),
        overview: dto.overview,
        poster_path: dto.poster_path,
        backdrop_path: dto.backdrop_path,
        vote_average: dto.vote_average,
        genres: dto.genre_ids.into_iter().filter_map(genre_name).map(str::to_owned).collect(),
        imdb: None,
        tvdb: None,
    }))
}

fn normalize_movie_detail(dto: TmdbMovieDetailDto) -> CatalogueTitle {
    let ids = dto.external_ids.as_ref();
    CatalogueTitle {
        fields: movie_tags(&dto),
        logo: pick_logo(dto.images.as_ref()),
        aliases: aliases_of(&dto.title, dto.original_title, dto.original_language, dto.alternative_titles),
        runtime: dto.runtime.filter(|r| *r > 0),
        status: dto.status.filter(|s| !s.trim().is_empty()),
        ..title_of(Basics {
            id: dto.id,
            media_type: MOVIE,
            title: dto.title,
            release_date: dto.release_date,
            overview: dto.overview,
            poster_path: dto.poster_path,
            backdrop_path: dto.backdrop_path,
            vote_average: dto.vote_average,
            genres: genre_names(dto.genres),
            imdb: ids.and_then(|e| e.imdb_id.clone()).or(dto.imdb_id),
            tvdb: ids.and_then(|e| e.tvdb_id),
        })
    }
}

fn normalize_tv_detail(dto: TmdbTvDetailDto, parts: Vec<ItemPart>) -> CatalogueTitle {
    let ids = dto.external_ids.as_ref();
    let mut fields = series_tags(&dto);
    if !parts.is_empty() {
        fields.insert("seasons".into(), json!(parts.len()));
    }
    CatalogueTitle {
        logo: pick_logo(dto.images.as_ref()),
        aliases: aliases_of(&dto.name, dto.original_name, dto.original_language, dto.alternative_titles),
        status: dto.status.filter(|s| !s.trim().is_empty()),
        fields,
        parts,
        ..title_of(Basics {
            id: dto.id,
            media_type: SERIES,
            title: dto.name,
            release_date: dto.first_air_date,
            overview: dto.overview,
            poster_path: dto.poster_path,
            backdrop_path: dto.backdrop_path,
            vote_average: dto.vote_average,
            genres: genre_names(dto.genres),
            imdb: ids.and_then(|e| e.imdb_id.clone()),
            tvdb: ids.and_then(|e| e.tvdb_id),
        })
    }
}

/// Of a show's episode `groups`, the absolute order it's numbered through:
/// of those that are one list, the one of fewest episodes (leaving out
/// specials and extras that others add).
fn absolute_order(groups: &[TmdbEpisodeGroupSummary]) -> Option<&str> {
    const ABSOLUTE: u32 = 2;
    groups
        .iter()
        .filter(|g| g.kind == ABSOLUTE && g.group_count == 1 && !g.id.is_empty())
        .min_by_key(|g| g.episode_count)
        .map(|g| g.id.as_str())
}

/// Each episode's (season, number) to its place in `group`'s order,
/// counted from 1.
fn absolute_numbers(group: TmdbEpisodeGroupDto) -> HashMap<(u32, u32), u32> {
    let mut episodes: Vec<TmdbGroupedEpisode> = group.groups.into_iter().flat_map(|g| g.episodes).collect();
    episodes.sort_by_key(|e| e.order);
    (1..).zip(episodes).map(|(n, e)| ((e.season_number, e.episode_number), n)).collect()
}

fn movie_fields() -> Vec<Field> {
    vec![
        Field::genre(),
        Field::year(),
        Field::rating(),
        Field::new("release_date", "Release date", FieldKind::Text),
        Field::runtime(),
        Field::director(),
        Field::cast(),
        Field::author(),
        Field::studio(),
        Field::collection(),
    ]
}

fn series_fields() -> Vec<Field> {
    vec![
        Field::genre(),
        Field::year(),
        Field::rating(),
        Field::new("release_date", "First aired", FieldKind::Text),
        Field::new("seasons", "Seasons", FieldKind::Number),
        Field::status(),
        Field::cast(),
        Field::author(),
        Field::studio(),
    ]
}

fn cache_key(media_type: &str, id: &str) -> String {
    format!("{media_type}:{id}")
}

/// TMDB integration plugin.
#[derive(Clone, Default)]
pub struct Tmdb {
    http: http::Client,
    cache: CatalogueCache,
    /// What `find` answered for each outside id.
    found: Arc<Mutex<HashMap<String, Found>>>,
}

/// What `find` answered for an outside id: its film and its show.
type Found = (Option<u64>, Option<u64>);

/// TMDB is asked at most this many things at once for one request.
const AT_ONCE: usize = 8;
/// The outside ids remembered; past it, they're forgotten and asked again.
const FOUND_MAX: usize = 10_000;

impl Tmdb {
    /// Seeds a cached media entry with a custom timestamp (for testing fresh vs stale fallback).
    pub fn seed_cache_entry(&self, item: CatalogueTitle, cached_at: DateTime<Utc>) {
        self.cache.seed(&cache_key(&item.media_type, &item.id), item, cached_at);
    }

    async fn tmdb_get<T: serde::de::DeserializeOwned>(
        &self,
        cfg: &TmdbConfig,
        path: &str,
        params: &[(String, String)],
    ) -> Result<T, PluginError> {
        let url = format!("{}/{}", cfg.api_url.trim_end_matches('/'), path.trim_start_matches('/'));
        let mut req = self.http.get(&url).header("accept", "application/json");
        if cfg.is_bearer_token() {
            req = req.bearer_auth(&cfg.api_token);
        } else {
            req = req.query_pair("api_key", &cfg.api_token);
        }
        req = req.query_pair("language", &cfg.language);
        if let Some(region) = &cfg.region {
            req = req.query_pair("region", region);
        }
        req = req.query_pairs(params);
        let what = format!("TMDB {path}");
        let resp = req.send().await.map_err(|e| e.failed(&what))?.answered(&what)?;
        self.cache.reached();
        resp.json().map_err(|e| PluginError::Upstream(format!("bad TMDB {path} JSON: {e}")))
    }

    async fn find_tmdb_id(
        &self,
        cfg: &TmdbConfig,
        media_type: Option<&str>,
        external_ids: &BTreeMap<String, String>,
    ) -> Result<Option<(String, String)>, PluginError> {
        if let Some(tmdb) = external_ids.get(palantarr_titles::scheme::TMDB).map(|s| s.trim()).filter(|s| !s.is_empty())
        {
            return Ok(Some((media_type.unwrap_or(MOVIE).to_owned(), tmdb.to_owned())));
        }
        let (ext_id, source) = if let Some(imdb) =
            external_ids.get(palantarr_titles::scheme::IMDB).map(|s| s.trim()).filter(|s| !s.is_empty())
        {
            (imdb, "imdb_id")
        } else if let Some(tvdb) =
            external_ids.get(palantarr_titles::scheme::TVDB).map(|s| s.trim()).filter(|s| !s.is_empty())
        {
            (tvdb, "tvdb_id")
        } else {
            return Ok(None);
        };
        let key = format!("{source}:{ext_id}");
        let remembered = self.found.locked().get(&key).copied();
        let (film, show) = match remembered {
            Some(found) => found,
            None => {
                let path = format!("find/{}", http::encode_component(ext_id));
                let found: TmdbFindResponse =
                    self.tmdb_get(cfg, &path, &[("external_source".into(), source.into())]).await?;
                let pair = (found.movie_results.first().map(|m| m.id), found.tv_results.first().map(|t| t.id));
                let mut memo = self.found.locked();
                if memo.len() >= FOUND_MAX {
                    memo.clear();
                }
                memo.insert(key, pair);
                pair
            }
        };
        if media_type != Some(SERIES)
            && let Some(id) = film
        {
            return Ok(Some((MOVIE.into(), id.to_string())));
        }
        if media_type != Some(MOVIE)
            && let Some(id) = show
        {
            return Ok(Some((SERIES.into(), id.to_string())));
        }
        Ok(None)
    }

    pub async fn search_with(
        &self,
        cfg: &TmdbConfig,
        query: &str,
        media_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(vec![]);
        }
        let (path, fallback) = match media_type {
            Some(MOVIE) => ("search/movie", MOVIE),
            Some(SERIES) => ("search/tv", SERIES),
            Some(_) => return Ok(vec![]),
            None => ("search/multi", MOVIE),
        };
        let page: PagedResults<TmdbSearchDto> =
            self.tmdb_get(cfg, path, &[("query".into(), q.into()), ("include_adult".into(), "false".into())]).await?;
        let out: Vec<CatalogueTitle> = page
            .results
            .into_iter()
            .filter_map(|dto| normalize_search_dto(dto, fallback))
            .take(limit.clamp(1, 50))
            .collect();
        Ok(out)
    }

    pub async fn lookup_with(
        &self,
        cfg: &TmdbConfig,
        media_type: &str,
        raw_id: &str,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        if media_type != MOVIE && media_type != SERIES {
            return Ok(None);
        }
        let Ok(num_id) = raw_id.trim().parse::<u64>() else {
            return Err(PluginError::BadRequest(format!("invalid TMDB id {raw_id:?}")));
        };
        let id_str = num_id.to_string();
        let key = cache_key(media_type, &id_str);

        let fetched = async {
            if media_type == MOVIE {
                self.fetch_movie_detail(cfg, num_id).await
            } else {
                self.fetch_tv_detail(cfg, num_id).await
            }
            .map(Some)
        };
        self.cache.lookup(&key, cfg.cache_ttl_hours, fetched).await
    }

    async fn fetch_movie_detail(&self, cfg: &TmdbConfig, id: u64) -> Result<CatalogueTitle, PluginError> {
        let dto: TmdbMovieDetailDto =
            self.tmdb_get(cfg, &format!("movie/{id}"), &[("append_to_response".into(), MOVIE_APPENDED.into())]).await?;
        Ok(normalize_movie_detail(dto))
    }

    async fn fetch_tv_detail(&self, cfg: &TmdbConfig, id: u64) -> Result<CatalogueTitle, PluginError> {
        let dto: TmdbTvDetailDto =
            self.tmdb_get(cfg, &format!("tv/{id}"), &[("append_to_response".into(), SERIES_APPENDED.into())]).await?;
        let seasons: Vec<_> = dto.seasons.iter().filter(|s| s.season_number > 0).take(50).collect();
        let paths: Vec<String> = seasons.iter().map(|s| format!("tv/{id}/season/{}", s.season_number)).collect();
        // A season or the episode order TMDB didn't give fails the lookup,
        // rather than keeping a show with a season of no episodes.
        let details: Vec<TmdbSeasonDetailDto> = stream::iter(paths)
            .map(|path| async move { self.tmdb_get(cfg, &path, &[]).await })
            .buffered(AT_ONCE)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<_, _>>()?;
        let absolute = match absolute_order(dto.episode_groups.as_ref().map_or(&[], |g| &g.results)) {
            Some(group) => absolute_numbers(self.tmdb_get(cfg, &format!("tv/episode_group/{group}"), &[]).await?),
            None => HashMap::new(),
        };
        let mut parts = Vec::new();
        for (s, season_detail) in seasons.into_iter().zip(details) {
            let episodes: Vec<ItemPart> = season_detail
                .episodes
                .into_iter()
                .map(|ep| ItemPart {
                    id: format!("s{:02}e{:02}", s.season_number, ep.episode_number),
                    label: if ep.name.trim().is_empty() {
                        format!("Episode {}", ep.episode_number)
                    } else {
                        ep.name.trim().to_owned()
                    },
                    kind: Some("episode".into()),
                    number: Some(ep.episode_number),
                    absolute: absolute.get(&(s.season_number, ep.episode_number)).copied(),
                    available: false,
                    released: ep.air_date.filter(|d| !d.trim().is_empty()),
                    parts: vec![],
                    ..Default::default()
                })
                .collect();
            parts.push(ItemPart {
                id: format!("s{:02}", s.season_number),
                label: if s.name.trim().is_empty() { format!("Season {}", s.season_number) } else { s.name.clone() },
                kind: Some("season".into()),
                number: Some(s.season_number),
                available: false,
                released: s.air_date.clone().filter(|d| !d.trim().is_empty()),
                parts: episodes,
                ..Default::default()
            });
        }
        Ok(normalize_tv_detail(dto, parts))
    }

    /// `artwork.resolve`: each title's artwork, as far as TMDB knows them.
    pub async fn artwork_resolve_with(&self, cfg: &TmdbConfig, req: ArtworkResolveRequest) -> Vec<ArtworkMatch> {
        stream::iter(req.items).map(|item| self.artwork_for(cfg, item)).buffered(AT_ONCE).collect().await
    }

    /// One title's artwork, if TMDB knows it.
    async fn artwork_for(&self, cfg: &TmdbConfig, item: ArtworkLookup) -> ArtworkMatch {
        if item.media_type != MOVIE && item.media_type != SERIES {
            return ArtworkMatch::default();
        }
        let media = match self.find_tmdb_id(cfg, Some(&item.media_type), &item.external_ids).await {
            Ok(Some((mt, id))) => self.lookup_with(cfg, &mt, &id).await,
            Ok(None) => Ok(None),
            Err(e) => Err(e),
        };
        let media = media.unwrap_or_else(|e| {
            palantarr_sdk::log::warn!(media_type = item.media_type, error = e; "a title's artwork can't be looked up");
            None
        });
        let Some(m) = media else {
            return ArtworkMatch::default();
        };
        let roles = [(ArtworkRole::Cover, m.image), (ArtworkRole::Backdrop, m.backdrop), (ArtworkRole::Logo, m.logo)]
            .into_iter()
            .filter_map(|(role, path)| Some((role, parse_image_ref(&path?)?.to_owned())))
            .collect::<std::collections::BTreeMap<_, _>>();
        ArtworkMatch::from(roles)
    }

    pub async fn discover_with(&self, cfg: &TmdbConfig, payload: Value) -> Result<Value, PluginError> {
        let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        let limit = req.limit_or(12, 30);
        let include_movies = req.wants_media(MOVIE);
        let include_tv = req.wants_media(SERIES);

        let specs: &[(&str, &str, &str, &str, bool)] = &[
            ("trending", "Trending movies", "trending/movie/week", MOVIE, include_movies),
            ("trending", "Trending TV", "trending/tv/week", SERIES, include_tv),
            ("popular", "Popular movies", "movie/popular", MOVIE, include_movies),
            ("popular", "Popular TV", "tv/popular", SERIES, include_tv),
            ("upcoming", "Upcoming movies", "movie/upcoming", MOVIE, include_movies),
            ("upcoming", "On the air TV", "tv/on_the_air", SERIES, include_tv),
        ];

        let asked: Vec<_> = specs.iter().filter(|(list_id, .., active)| *active && req.wants_list(list_id)).collect();
        let pages = future::join_all(asked.iter().map(|&&(list_id, label, path, mt, _)| async move {
            let page: PagedResults<TmdbSearchDto> = self.tmdb_get(cfg, path, &[]).await?;
            let items = page
                .results
                .into_iter()
                .filter_map(|dto| normalize_search_dto(dto, mt))
                .take(limit)
                .map(|m| Item::from(m).into())
                .collect();
            Ok::<_, PluginError>(DiscoverList { id: list_id.into(), label: label.into(), items })
        }))
        .await;
        // A list TMDB fails is said beside the others; every list failing is a failure.
        let labels = asked.iter().map(|(_, label, ..)| *label);
        Ok(json!(Discovered::read(labels.zip(pages))?))
    }
}

impl Configured for Tmdb {
    type Config = TmdbConfig;

    fn config() -> Result<TmdbConfig, PluginError> {
        TmdbConfig::now()
    }
}

#[async_trait]
impl Integration for Tmdb {
    fn manifest(&self) -> Manifest {
        let mut movie = MediaType::new(MOVIE, "Movies").icon(MOVIE_ICON);
        movie.fields = movie_fields();
        let mut series = MediaType::new(SERIES, "TV").icon(TV_ICON);
        series.fields = series_fields();
        Manifest {
            allowed_hosts: vec!["api.themoviedb.org".into(), "image.tmdb.org".into()],
            settings: vec![
                Setting::new("apiToken", "TMDB API Token / Key", SettingKind::Secret)
                    .required()
                    .describe("TMDB API Read Access Token (Bearer) or v3 API key"),
                Setting::new("apiUrl", "TMDB API URL", SettingKind::Url)
                    .default_value(DEFAULT_API_URL)
                    .describe("TMDB API v3 base URL (override for proxies or testing)"),
                Setting::new("imageBaseUrl", "TMDB Image URL", SettingKind::Url)
                    .default_value(DEFAULT_IMAGE_BASE_URL)
                    .describe("TMDB image CDN base URL"),
                Setting::new("language", "Language", SettingKind::Text)
                    .default_value(DEFAULT_LANGUAGE)
                    .describe("BCP-47 language tag for localized titles and overviews (e.g. en-US)"),
                Setting::new("region", "Region", SettingKind::Text)
                    .describe("Optional ISO 3166-1 country code for regional release dates (e.g. US, GB)"),
                catalogue_cache::ttl_setting("film/TV", "TMDB"),
            ],
            checks: vec![PluginCheck { id: "upstream".into(), label: "TMDB API".into() }],
            docs: vec![
                Doc::operating("TMDB", "Film and TV information for Movies and TV."),
                Doc::administering("TMDB", "API token setup, metadata caching, and film/TV catalogue search"),
            ],
            ..manifest::<Self>(
                ID,
                "TMDB",
                env!("CARGO_PKG_VERSION"),
                vec![palantarr_titles::table::logged(movie), series],
                vec![ArtworkRole::Cover, ArtworkRole::Backdrop, ArtworkRole::Logo],
                &[palantarr_titles::scheme::TMDB, palantarr_titles::scheme::IMDB, palantarr_titles::scheme::TVDB],
            )
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, cfg: &TmdbConfig) -> CheckOutcome {
        match self.tmdb_get::<Value>(cfg, "configuration", &[]).await {
            Ok(_) => CheckOutcome { ok: true, message: format!("Authenticated with TMDB at {}", cfg.api_url) },
            Err(e) => CheckOutcome { ok: false, message: self.cache.checked(&e) },
        }
    }
}

#[async_trait]
impl Catalogue for Tmdb {
    const CALENDAR: bool = true;
    const DISCOVER: bool = true;
    const TAGGED: bool = true;

    async fn search(
        &self,
        cfg: &TmdbConfig,
        query: &str,
        media_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        self.search_with(cfg, query, media_type, limit).await
    }

    async fn lookup(
        &self,
        cfg: &TmdbConfig,
        req: CatalogueLookupRequest,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        if !req.wants_media(MOVIE) && !req.wants_media(SERIES) {
            return Ok(None);
        }
        let resolved = if let Some(id) = req.id.as_deref() {
            Some((req.media_type.clone().unwrap_or_else(|| MOVIE.into()), id.to_owned()))
        } else {
            self.find_tmdb_id(cfg, req.media_type.as_deref(), &req.external_ids).await?
        };
        let Some((mt, id)) = resolved else {
            return Ok(None);
        };
        self.lookup_with(cfg, &mt, &id).await
    }

    async fn title(&self, cfg: &TmdbConfig, media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, PluginError> {
        self.lookup_with(cfg, media_type, id).await
    }

    async fn calendar(&self, cfg: &TmdbConfig, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let start_s = q.start.format("%Y-%m-%d").to_string();
        let end_s = q.end.format("%Y-%m-%d").to_string();
        let mut entries = Vec::new();

        let movies: PagedResults<TmdbSearchDto> = self
            .tmdb_get(
                cfg,
                "discover/movie",
                &[
                    ("primary_release_date.gte".into(), start_s.clone()),
                    ("primary_release_date.lte".into(), end_s.clone()),
                    ("sort_by".into(), "popularity.desc".into()),
                ],
            )
            .await?;
        for dto in movies.results.into_iter().take(25) {
            let Some(m) = normalize_search_dto(dto, MOVIE) else { continue };
            let Some(rd) = m.release_date.as_deref().and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()) else {
                continue;
            };
            entries.push(CalendarEntry {
                id: format!("movie-{}", m.id),
                media_type: MOVIE.into(),
                title: m.title,
                subtitle: m.subtitle,
                label: "Release".into(),
                available: false,
                image: m.image,
                link: m.link,
                ..CalendarEntry::all_day(rd)
            });
        }

        let tv: PagedResults<TmdbSearchDto> = self
            .tmdb_get(
                cfg,
                "discover/tv",
                &[
                    ("air_date.gte".into(), start_s),
                    ("air_date.lte".into(), end_s),
                    ("sort_by".into(), "popularity.desc".into()),
                ],
            )
            .await?;
        for dto in tv.results.into_iter().take(25) {
            let Some(m) = normalize_search_dto(dto, SERIES) else { continue };
            let Some(rd) = m.release_date.as_deref().and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()) else {
                continue;
            };
            entries.push(CalendarEntry {
                id: format!("series-{}", m.id),
                media_type: SERIES.into(),
                title: m.title,
                subtitle: m.subtitle,
                label: "Airing".into(),
                available: false,
                image: m.image,
                link: m.link,
                ..CalendarEntry::all_day(rd)
            });
        }

        Ok(entries)
    }

    async fn discover(&self, cfg: &TmdbConfig, payload: Value) -> Result<Value, PluginError> {
        self.discover_with(cfg, payload).await
    }

    async fn tagged(&self, cfg: &TmdbConfig, req: CatalogueTaggedRequest) -> Result<Vec<CatalogueTitle>, PluginError> {
        self.tagged_with(cfg, &req).await
    }

    async fn artwork_resolve(
        &self,
        cfg: &TmdbConfig,
        req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(self.artwork_resolve_with(cfg, req).await)
    }

    async fn image(&self, cfg: &TmdbConfig, path: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some((kind, file)) = path.split_once('/') else {
            return Ok(None);
        };
        if !is_safe_image_file(file) {
            return Err(PluginError::BadRequest("invalid TMDB image path".into()));
        }
        let preset = match (kind, size) {
            ("poster", ImageSize::Thumb) => "w185",
            ("poster", ImageSize::Full) => "w780",
            ("poster", _) => "w500",
            ("backdrop", ImageSize::Thumb) => "w300",
            ("backdrop", ImageSize::Full) => "w1280",
            ("backdrop", _) => "w780",
            ("logo", ImageSize::Thumb) => "w185",
            ("logo", _) => "w500",
            _ => return Ok(None),
        };
        let url = format!("{}/{preset}/{file}", cfg.image_base_url.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("TMDB image fetch failed: {e}")))?;
        image_kept(resp, "image/jpeg")
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_catalogue::Provider<Tmdb>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_catalogue::brokered;
    use palantarr_corpus::{Case, Upstream, outcome};

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(t: &Tmdb, c: &TmdbConfig, case: &Case) -> Value {
        match case.call.as_str() {
            "check.upstream" => json!(t.check_upstream(c).await),
            "catalogue.search" => outcome(brokered(t, c, "catalogue.search", case.input.clone()).await),
            "catalogue.lookup" => outcome(brokered(t, c, "catalogue.lookup", case.input.clone()).await),
            "catalogue.tagged" => outcome(brokered(t, c, "catalogue.tagged", case.input.clone()).await),
            "discover" => outcome(t.discover_with(c, case.input.clone()).await),
            "calendar" => outcome(t.calendar(c, case.args()).await),
            "artwork_resolve" => json!(t.artwork_resolve_with(c, case.args()).await),
            other => panic!("{}: no call {other}", case.case),
        }
    }

    /// Among the first billed, as many as the mapping could read.
    fn billed(m: &Value) -> bool {
        m["order"].as_u64().is_some_and(|o| o < 2 * palantarr_catalogue::TAG_NAMES_KEPT as u64)
    }

    #[tokio::test]
    async fn held_to_what_tmdb_answers() {
        // Only the people the mapping reads are kept: a film's directors and
        // writers, the top-billed cast (with room for a repeated name), and
        // none of a show's crew, nor an episode's guests or crew. The rest
        // name people it has no need to keep. Of a person's credits, only
        // those a tag reads: no case asks for a person's cast.
        let up = Upstream::start(DIR)
            .await
            .hiding(&["aggregate_credits.crew", "episodes.guest_stars", "episodes.crew"])
            .keeping("credits.crew", |m| m["job"] == "Director" || m["department"] == "Writing")
            .keeping("credits.cast", billed)
            .keeping("aggregate_credits.cast", billed)
            .keeping("crew", tagged::crew_read)
            .keeping("cast", |_| false);
        let c = TmdbConfig {
            api_token: up.secret().into(),
            api_url: up.url().into(),
            image_base_url: DEFAULT_IMAGE_BASE_URL.into(),
            language: DEFAULT_LANGUAGE.into(),
            region: None,
            cache_ttl_hours: catalogue_cache::DEFAULT_TTL_HOURS,
        };
        let t = Tmdb::default();
        up.hold(async |case| call(&t, &c, case).await).await;
    }
}

#[cfg(test)]
mod tests {
    use palantarr_catalogue::TAG_NAMES_KEPT;

    use super::*;

    fn tags_of(title: &CatalogueTitle, prefix: &str) -> Value {
        title.fields.get(prefix).cloned().unwrap_or(Value::Null)
    }

    #[test]
    fn a_films_tags_are_its_directors_top_billed_cast_writers_studios_and_collection() {
        let cast: Vec<Value> = (0..12).rev().map(|i| json!({ "name": format!("Player {i}"), "order": i })).collect();
        let dto: TmdbMovieDetailDto = serde_json::from_value(json!({
            "id": 7,
            "title": "Orbit Line",
            "credits": {
                "cast": cast,
                "crew": [
                    { "name": "Ada Vance", "job": "Director", "department": "Directing" },
                    { "name": "Bo Lund", "job": "Screenplay", "department": "Writing" },
                    { "name": "Ada Vance", "job": "Story", "department": "Writing" },
                    { "name": "Bo Lund", "job": "Writer", "department": "Writing" },
                    { "name": "Cy Marr", "job": "Producer", "department": "Production" }
                ]
            },
            "production_companies": [{ "name": "Northlight" }, { "name": " " }],
            "belongs_to_collection": { "name": "Orbit Line Collection" }
        }))
        .unwrap();
        let t = normalize_movie_detail(dto);
        assert_eq!(tags_of(&t, "director"), json!(["Ada Vance"]));
        let billed: Vec<String> = (0..TAG_NAMES_KEPT).map(|i| format!("Player {i}")).collect();
        assert_eq!(tags_of(&t, "cast"), json!(billed), "the top-billed {TAG_NAMES_KEPT}, by billing");
        assert_eq!(tags_of(&t, "author"), json!(["Bo Lund", "Ada Vance"]), "each once");
        assert_eq!(tags_of(&t, "studio"), json!(["Northlight"]));
        assert_eq!(tags_of(&t, "collection"), json!(["Orbit Line Collection"]));
        let declared: Vec<String> = movie_fields().into_iter().map(|f| f.id).collect();
        assert!(Item::from(t).fields.keys().all(|k| declared.contains(k)));
    }

    #[test]
    fn a_shows_tags_are_its_cast_its_creators_and_its_networks_then_studios() {
        let dto: TmdbTvDetailDto = serde_json::from_value(json!({
            "id": 9,
            "name": "Harbour Watch",
            "aggregate_credits": { "cast": [{ "name": "Dee Holt", "order": 1 }, { "name": "Eli Park", "order": 0 }] },
            "created_by": [{ "name": "Fay Moss" }],
            "networks": [{ "name": "Channel Nine" }],
            "production_companies": [{ "name": "Northlight" }, { "name": "Channel Nine" }]
        }))
        .unwrap();
        let t = normalize_tv_detail(dto, vec![]);
        assert_eq!(tags_of(&t, "cast"), json!(["Eli Park", "Dee Holt"]));
        assert_eq!(tags_of(&t, "author"), json!(["Fay Moss"]));
        assert_eq!(tags_of(&t, "studio"), json!(["Channel Nine", "Northlight"]));
        assert_eq!((tags_of(&t, "director"), tags_of(&t, "collection")), (Value::Null, Value::Null));
        let declared: Vec<String> = series_fields().into_iter().map(|f| f.id).collect();
        assert!(Item::from(t).fields.keys().all(|k| declared.contains(k)));
    }
}
