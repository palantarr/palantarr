//! palantarr-plugin-kavita-integration: connects Palantarr to a Kavita server
//! for ebooks (`book`), comics (`comic`), and manga (`manga`) via Kavita's
//! official Plugin JWT authentication endpoint.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use chrono::{DateTime, NaiveDateTime, Utc};
use palantarr_media_server::assets::{artwork, file, listed};
use palantarr_media_server::prelude::*;
use palantarr_media_server::watching::{discover_recent, discover_recommended, progress_of, some_or_all};
use palantarr_sdk::{
    AssetRole, AssetsResponse, ContentRating, DiscoverItem, DiscoverRequest, Fill, ProgressItem, ProgressQuery, Tone,
    events::MEDIA_AVAILABLE,
    runtime::{AssetBytes, AssetSource, asset_parts},
};
use palantarr_titles::media_type::{BOOK, COMIC, MANGA};
use serde::Serialize;

pub const ID: &str = "kavita-integration";
const SERVES: [&str; 3] = [BOOK, COMIC, MANGA];
/// The `external_ids` scheme of a comic's id in one catalogue: only this
/// plugin names it.
const METRON: &str = "metron";

const BOOK_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M4 19.5A2.5 2.5 0 0 1 6.5 17H20'/%3E%3Cpath d='M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z'/%3E%3C/svg%3E";
const COMIC_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='3' y='3' width='18' height='18' rx='2'/%3E%3Cline x1='3' y1='12' x2='21' y2='12'/%3E%3Cline x1='12' y1='3' x2='12' y2='21'/%3E%3C/svg%3E";
const MANGA_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z'/%3E%3Cpath d='M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z'/%3E%3C/svg%3E";

/// Every series, or those a filter names.
const ALL_SERIES: &str = "/api/Series/all-v2";

/// Fields its filter compares, by number: an age rating, and how much of a
/// series was read, in percent.
const AGE_RATING: u8 = 4;
const READ_PROGRESS: u8 = 20;
/// How it compares them.
const EQUAL: u8 = 0;
const GREATER_THAN: u8 = 1;

/// The settings, as one call uses them.
pub type KavitaConfig = runtime::Upstream;

fn config() -> Result<KavitaConfig, PluginError> {
    runtime::settings().upstream("apiKey")
}

/// Kavita integration plugin.
#[derive(Clone, Default)]
pub struct Kavita {
    http: http::Client,
    jwt: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, Deserialize)]
struct AuthResponse {
    token: String,
}

/// A paged answer's `Pagination` header.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Paged {
    total_items: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LibraryDto {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    lib_type: i32,
    /// Its folders, as Kavita sees them.
    #[serde(default)]
    folders: Vec<String>,
}

impl Shelf for LibraryDto {
    fn name(&self) -> &str {
        &self.name
    }

    fn folders(&self) -> Vec<&str> {
        self.folders.iter().map(String::as_str).collect()
    }

    fn serves(&self, media_type: &str) -> bool {
        map_library_type(self.lib_type) == media_type
    }
}

#[async_trait]
impl Rescans for Kavita {
    type Library = LibraryDto;

    const LIBRARIES: &str = "/api/Library/libraries";

    async fn libraries(&self, cfg: &KavitaConfig) -> Result<Vec<LibraryDto>, PluginError> {
        let mut libs: Vec<LibraryDto> = self.fetch_libraries(cfg).await?.into_values().collect();
        libs.sort_by_key(|l| l.id);
        Ok(libs)
    }

    async fn scan(&self, cfg: &KavitaConfig, library: &LibraryDto, _: Option<&str>) -> Result<(), PluginError> {
        let path = format!("/api/Library/scan?libraryId={}", library.id);
        self.authed(cfg, "POST", &path, |url| Ok(self.http.post(url))).await.map(drop)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct SeriesDto {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(rename = "originalName", default)]
    original_name: Option<String>,
    #[serde(rename = "libraryId", default)]
    library_id: i64,
    #[serde(rename = "libraryName", default)]
    library_name: Option<String>,
    #[serde(default)]
    pages: i64,
    #[serde(rename = "pagesRead", default)]
    pages_read: i64,
    #[serde(default)]
    format: i32,
    #[serde(rename = "lastChapterAdded", default)]
    last_chapter_added: Option<String>,
    #[serde(rename = "latestReadDate", default)]
    latest_read_date: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    /// Catalogue ids: 0, null or blank for none.
    #[serde(rename = "comicVineId", default)]
    comic_vine_id: Option<Value>,
    #[serde(rename = "aniListId", default)]
    ani_list_id: Option<Value>,
    #[serde(rename = "malId", default)]
    mal_id: Option<Value>,
    #[serde(rename = "hardcoverId", default)]
    hardcover_id: Option<Value>,
    #[serde(rename = "metronId", default)]
    metron_id: Option<Value>,
}

impl SeriesDto {
    /// Its catalogue ids, by scheme.
    fn external_ids(&self) -> BTreeMap<String, String> {
        use palantarr_titles::scheme;
        [
            (scheme::COMICVINE, &self.comic_vine_id),
            (scheme::ANILIST, &self.ani_list_id),
            (scheme::MYANIMELIST, &self.mal_id),
            (scheme::HARDCOVER, &self.hardcover_id),
            (METRON, &self.metron_id),
        ]
        .into_iter()
        .filter_map(|(scheme, id)| {
            let id = match id.as_ref()? {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().to_owned(),
                _ => return None,
            };
            (!id.is_empty() && id != "0").then(|| (scheme.to_owned(), id))
        })
        .collect()
    }
}

#[cfg(test)]
mod catalogue_ids {
    #[test]
    fn a_series_catalogue_ids_are_the_ones_it_has() {
        // Shaped as Kavita's `series/all-v2` (tests/upstream): 0 or null is none.
        let s: super::SeriesDto = serde_json::from_value(serde_json::json!({
            "id": 1, "comicVineId": "4050-18166", "aniListId": 30013, "malId": 0, "hardcoverId": null, "metronId": 0
        }))
        .unwrap();
        let ids = s.external_ids();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert_eq!((ids["comicvine"].as_str(), ids["anilist"].as_str()), ("4050-18166", "30013"));
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct SeriesMetadataDto {
    #[serde(default)]
    summary: Option<String>,
    #[serde(rename = "releaseYear", default)]
    release_year: i32,
    /// An [`AgeRatingDto`]'s number.
    #[serde(rename = "ageRating", default)]
    age_rating: i32,
    #[serde(default)]
    genres: Vec<NamedDto>,
    #[serde(default)]
    writers: Vec<NamedDto>,
    #[serde(default)]
    pencillers: Vec<NamedDto>,
    #[serde(default)]
    inkers: Vec<NamedDto>,
    #[serde(default)]
    publishers: Vec<NamedDto>,
}

impl SeriesMetadataDto {
    /// Its tags, by field: who wrote it (`author`) and who drew it
    /// (`artist`), its publishers and genres.
    fn tags(&self) -> [(&'static str, Vec<&str>); 4] {
        [
            ("author", names(&[&self.writers])),
            ("artist", names(&[&self.pencillers, &self.inkers])),
            ("publisher", names(&[&self.publishers])),
            ("genre", names(&[&self.genres])),
        ]
    }
}

/// An age rating, by Kavita's number and in its words (ComicInfo's).
#[derive(Debug, Deserialize)]
struct AgeRatingDto {
    value: i32,
    #[serde(default)]
    title: Option<String>,
}

impl AgeRatingDto {
    /// The rating it is; none for one of no age (`Unknown`, `Rating
    /// Pending`).
    fn rating(&self) -> Option<ContentRating> {
        let title = self.title.as_deref()?.trim();
        ContentRating::of(Some(title.to_owned()), Some(palantarr_ratings::min_age(title)?))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct NamedDto {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// The names in `of`, each once.
fn names<'a>(of: &[&'a [NamedDto]]) -> Vec<&'a str> {
    palantarr_sdk::distinct(of.iter().flat_map(|n| n.iter()).filter_map(NamedDto::label))
}

impl NamedDto {
    fn label(&self) -> Option<&str> {
        self.title.as_deref().or(self.name.as_deref()).map(str::trim).filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Default, Deserialize)]
struct SearchGroupDto {
    #[serde(default)]
    series: Vec<SearchSeriesDto>,
}

#[derive(Debug, Default, Deserialize)]
struct SearchSeriesDto {
    #[serde(rename = "seriesId", default)]
    series_id: i64,
    #[serde(default)]
    name: String,
    #[serde(rename = "libraryId", default)]
    library_id: i64,
    #[serde(rename = "libraryName", default)]
    library_name: Option<String>,
    #[serde(default)]
    format: i32,
}

/// Maps Kavita's numeric `LibraryType` enum into Palantarr's media type id.
///
/// Kavita library types: `0` = Manga, `1` = Comic, `2` = Book, `3` = LightNovel, `4` = ComicVine.
pub fn map_library_type(lib_type: i32) -> &'static str {
    match lib_type {
        0 => MANGA,
        1 | 4 => COMIC,
        _ => BOOK,
    }
}

fn format_label(fmt: i32) -> &'static str {
    match fmt {
        0 => "Image",
        1 => "Archive",
        3 => "EPUB",
        4 => "PDF",
        _ => "Unknown",
    }
}

fn fields() -> Vec<Field> {
    vec![
        Field::new("library", "Library", FieldKind::Enum),
        Field::author(),
        Field::artist(),
        Field::publisher(),
        Field::genre(),
        Field::pages(),
        Field::new("pages_read", "Pages read", FieldKind::Number),
        Field::new("format", "Format", FieldKind::Enum),
        Field::year(),
    ]
}

fn normalize_rfc3339(raw: Option<&str>) -> Option<DateTime<Utc>> {
    let s = raw?.trim();
    if s.is_empty() || s.starts_with("0001-01-01") {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(ndt.and_utc());
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return Some(ndt.and_utc());
    }
    None
}

impl Kavita {
    async fn authenticate(&self, cfg: &KavitaConfig) -> Result<String, PluginError> {
        let url = format!(
            "{}/api/Plugin/authenticate?apiKey={}&pluginName=palantarr",
            cfg.url,
            http::encode_component(&cfg.key)
        );
        let resp = self
            .http
            .post(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("Kavita auth request failed: {e}")))?;
        let status = resp.status();
        if !(200..300).contains(&status) {
            return Err(PluginError::Upstream(format!("Kavita authentication failed with HTTP {status}")));
        }
        let auth: AuthResponse =
            resp.json().map_err(|e| PluginError::Upstream(format!("invalid Kavita auth JSON: {e}")))?;
        if let Ok(mut guard) = self.jwt.lock() {
            *guard = Some(auth.token.clone());
        }
        Ok(auth.token)
    }

    async fn token(&self, cfg: &KavitaConfig) -> Result<String, PluginError> {
        if let Ok(guard) = self.jwt.lock()
            && let Some(tok) = guard.as_ref()
        {
            return Ok(tok.clone());
        }
        self.authenticate(cfg).await
    }

    fn clear_token(&self) {
        if let Ok(mut guard) = self.jwt.lock() {
            *guard = None;
        }
    }

    /// [`Self::answered`], any but a success an error.
    async fn authed(
        &self,
        cfg: &KavitaConfig,
        method: &str,
        path: &str,
        request: impl Fn(String) -> Result<http::RequestBuilder, PluginError>,
    ) -> Result<http::Response, PluginError> {
        let resp = self.answered(cfg, method, path, request).await?;
        match resp.status() {
            200..300 => Ok(resp),
            status => Err(PluginError::Upstream(format!("Kavita {method} {path} returned HTTP {status}"))),
        }
    }

    /// Sends what `request` builds for `url` with a session's token, signing
    /// in again once if Kavita turns the token away.
    async fn answered(
        &self,
        cfg: &KavitaConfig,
        method: &str,
        path: &str,
        request: impl Fn(String) -> Result<http::RequestBuilder, PluginError>,
    ) -> Result<http::Response, PluginError> {
        for attempt in 0..2 {
            let tok = self.token(cfg).await?;
            let resp = request(format!("{}{path}", cfg.url))?
                .bearer_auth(&tok)
                .send()
                .await
                .map_err(|e| PluginError::Upstream(format!("Kavita {method} {path} failed: {e}")))?;
            if resp.status() == 401 && attempt == 0 {
                self.clear_token();
                continue;
            }
            return Ok(resp);
        }
        Err(PluginError::Upstream("Kavita authentication retry exhausted".into()))
    }

    async fn authed_get_raw(
        &self,
        cfg: &KavitaConfig,
        path: &str,
        range: Option<&str>,
    ) -> Result<http::Response, PluginError> {
        self.authed(cfg, "GET", path, |url| {
            let req = self.http.get(url);
            Ok(match range {
                Some(r) => req.header("Range", r),
                None => req,
            })
        })
        .await
    }

    async fn authed_post_json<T: serde::de::DeserializeOwned>(
        &self,
        cfg: &KavitaConfig,
        path: &str,
        body: &Value,
    ) -> Result<T, PluginError> {
        let resp =
            self.authed(cfg, "POST", path, |url| self.http.post(url).json(body).map_err(PluginError::upstream)).await?;
        json_from(&resp, path)
    }

    async fn fetch_libraries(&self, cfg: &KavitaConfig) -> Result<HashMap<i64, LibraryDto>, PluginError> {
        let libs: Vec<LibraryDto> = self.get(cfg, Self::LIBRARIES, &[]).await?;
        Ok(libs.into_iter().map(|l| (l.id, l)).collect())
    }

    async fn fetch_all_series(&self, cfg: &KavitaConfig) -> Result<Vec<SeriesDto>, PluginError> {
        self.authed_post_json(cfg, ALL_SERIES, &json!({})).await
    }

    /// The series of which `field` compares so to `value`, as Kavita's
    /// filter numbers its fields and comparisons.
    async fn fetch_series_where(
        &self,
        cfg: &KavitaConfig,
        (field, comparison, value): (u8, u8, &str),
    ) -> Result<Vec<SeriesDto>, PluginError> {
        let filter = json!({
            "id": 0, "entityType": 0, "combination": 1, "limitTo": 0,
            "statements": [{ "field": field, "comparison": comparison, "value": value }],
        });
        self.authed_post_json(cfg, ALL_SERIES, &filter).await
    }

    /// The series `ids`, each read alone: none for an id that isn't
    /// Kavita's, or that it doesn't have.
    async fn fetch_series_of(&self, cfg: &KavitaConfig, ids: &[String]) -> Result<Vec<SeriesDto>, PluginError> {
        let mut found = vec![];
        for id in ids.iter().filter_map(|id| id.parse::<i64>().ok()) {
            let path = format!("/api/Series/{id}");
            let resp = self.answered(cfg, "GET", &path, |url| Ok(self.http.get(url))).await?;
            match resp.status() {
                404 => {}
                200 => found.push(json_from(&resp, &path)?),
                status => return Err(PluginError::Upstream(format!("Kavita GET {path} returned HTTP {status}"))),
            }
        }
        Ok(found)
    }

    /// The age ratings the series of `libs` have, by Kavita's number.
    async fn ratings(
        &self,
        cfg: &KavitaConfig,
        libs: &HashMap<i64, LibraryDto>,
    ) -> Result<BTreeMap<i32, ContentRating>, PluginError> {
        if libs.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut ids: Vec<i64> = libs.keys().copied().collect();
        ids.sort_unstable();
        let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let used: Vec<AgeRatingDto> = self.get(cfg, "/api/Metadata/age-ratings", &[("libraryIds", ids)]).await?;
        Ok(used.into_iter().filter_map(|r| Some((r.value, r.rating()?))).collect())
    }

    /// Each rated series' age rating, by its id: a list of series doesn't
    /// say it, so each rating in use is asked for its own.
    async fn rated(
        &self,
        cfg: &KavitaConfig,
        libs: &HashMap<i64, LibraryDto>,
    ) -> Result<HashMap<i64, ContentRating>, PluginError> {
        let mut rated = HashMap::new();
        for (value, rating) in self.ratings(cfg, libs).await? {
            let series = self.fetch_series_where(cfg, (AGE_RATING, EQUAL, &value.to_string())).await?;
            rated.extend(series.into_iter().map(|s| (s.id, rating.clone())));
        }
        Ok(rated)
    }

    async fn metadata(&self, cfg: &KavitaConfig, series_id: i64) -> Result<SeriesMetadataDto, PluginError> {
        self.get(cfg, "/api/Series/metadata", &[("seriesId", series_id.to_string())]).await
    }

    /// How many series Kavita holds: one asked for, and the total its
    /// `Pagination` header says.
    async fn series_count(&self, cfg: &KavitaConfig) -> Result<u64, PluginError> {
        let path = format!("{ALL_SERIES}?PageNumber=1&PageSize=1");
        let resp = self
            .authed(cfg, "POST", &path, |url| self.http.post(url).json(&json!({})).map_err(PluginError::upstream))
            .await?;
        resp.header("pagination")
            .and_then(|h| serde_json::from_str::<Paged>(h).ok())
            .map(|p| p.total_items)
            .ok_or_else(|| PluginError::Upstream("Kavita didn't say how many series it holds".into()))
    }

    fn series_link(cfg: &KavitaConfig, library_id: i64, series_id: i64) -> Option<String> {
        cfg.public_url.as_deref().map(|base| format!("{base}/library/{library_id}/series/{series_id}"))
    }

    fn series_to_item(
        cfg: &KavitaConfig,
        s: &SeriesDto,
        libs: &HashMap<i64, LibraryDto>,
        meta: Option<&SeriesMetadataDto>,
        content_rating: Option<ContentRating>,
    ) -> Item {
        let lib = libs.get(&s.library_id);
        let media_type = lib.map(|l| map_library_type(l.lib_type)).unwrap_or(BOOK);
        let lib_name = s.library_name.clone().or_else(|| lib.map(|l| l.name.clone())).unwrap_or_default();

        let mut fields_map = BTreeMap::new();
        fields_map.insert("library".into(), json!(lib_name));
        fields_map.insert("pages".into(), json!(s.pages));
        fields_map.insert("pages_read".into(), json!(s.pages_read));
        fields_map.insert("format".into(), json!(format_label(s.format)));
        if let Some(m) = meta {
            for (id, values) in m.tags().into_iter().filter(|(_, v)| !v.is_empty()) {
                fields_map.insert(id.into(), json!(values));
            }
            if m.release_year > 0 {
                fields_map.insert("year".into(), json!(m.release_year));
            }
        }

        let overview =
            meta.and_then(|m| m.summary.clone()).or_else(|| s.summary.clone()).filter(|t| !t.trim().is_empty());

        Item {
            id: s.id.to_string(),
            media_type: media_type.into(),
            title: s.name.clone(),
            subtitle: s.original_name.clone().filter(|o| !o.is_empty() && o != &s.name),
            overview,
            image: Some(palantarr_sdk::image_ref(format!("series/{}", s.id))),
            link: Self::series_link(cfg, s.library_id, s.id),
            available: true,
            added_at: normalize_rfc3339(s.last_chapter_added.as_deref()),
            fields: fields_map,
            external_ids: s.external_ids(),
            content_rating,
            ..Default::default()
        }
    }
}

impl Kavita {
    /// The series Kavita lists at `path`, as `discover` does.
    async fn listed(
        &self,
        cfg: &KavitaConfig,
        path: &str,
        asked: DiscoverRequest,
        limit: usize,
    ) -> Result<Vec<DiscoverItem>, PluginError> {
        let libs = self.fetch_libraries(cfg).await?;
        let series: Vec<SeriesDto> = self.authed_post_json(cfg, path, &json!({})).await?;
        let mut shown = map_discover_series(cfg, &series, &libs, &asked, limit);
        if !shown.is_empty() {
            let rated = self.rated(cfg, &libs).await?;
            for item in &mut shown {
                item.content_rating = item.id.parse().ok().and_then(|id: i64| rated.get(&id).cloned());
            }
        }
        Ok(shown)
    }
}

fn map_discover_series(
    cfg: &KavitaConfig,
    series: &[SeriesDto],
    libs: &HashMap<i64, LibraryDto>,
    asked: &DiscoverRequest,
    limit: usize,
) -> Vec<DiscoverItem> {
    series
        .iter()
        .filter_map(|s| {
            let mt = libs.get(&s.library_id).map(|l| map_library_type(l.lib_type)).unwrap_or(BOOK);
            if !asked.wants_media(mt) {
                return None;
            }
            Some(DiscoverItem {
                id: s.id.to_string(),
                media_type: mt.into(),
                title: s.name.clone(),
                image: Some(palantarr_sdk::image_ref(format!("series/{}", s.id))),
                in_library: true,
                subtitle: s.library_name.clone().filter(|v| !v.is_empty()),
                link: Kavita::series_link(cfg, s.library_id, s.id),
                ..Default::default()
            })
        })
        .take(limit)
        .collect()
}

/// `GET {path}` signed in, read as JSON.
#[async_trait]
impl Gets for Kavita {
    async fn get<T: DeserializeOwned + Send>(
        &self,
        cfg: &KavitaConfig,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError> {
        json_from(&self.authed(cfg, "GET", path, |url| Ok(self.http.get(url).query_pairs(query))).await?, path)
    }
}

/// What `resp`, from `path`, answers, read as JSON.
fn json_from<T: DeserializeOwned>(resp: &http::Response, path: &str) -> Result<T, PluginError> {
    resp.json().map_err(|e| PluginError::Upstream(format!("invalid JSON from {path}: {e}")))
}

impl Configured for Kavita {
    type Config = KavitaConfig;

    fn config() -> Result<KavitaConfig, PluginError> {
        config()
    }
}

#[async_trait]
impl Views for Kavita {
    async fn library(&self, cfg: &KavitaConfig, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let libs = self.fetch_libraries(cfg).await?;
        let series = self.fetch_all_series(cfg).await?;
        let mut rated = self.rated(cfg, &libs).await?;
        let mut items = Vec::new();
        for s in &series {
            let item = Self::series_to_item(cfg, s, &libs, None, rated.remove(&s.id));
            if !q.wants_media(&item.media_type) {
                continue;
            }
            items.push(item);
        }
        Ok(items)
    }

    async fn search(&self, cfg: &KavitaConfig, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let libs = self.fetch_libraries(cfg).await?;
        let path = format!("/api/Search/search?queryString={}", http::encode_component(q.q.trim()));
        let resp = self.authed_get_raw(cfg, &path, None).await?;
        let grouped: SearchGroupDto =
            resp.json().map_err(|e| PluginError::Upstream(format!("invalid Kavita search JSON: {e}")))?;
        if grouped.series.is_empty() {
            return Ok(vec![]);
        }
        let mut rated = self.rated(cfg, &libs).await?;
        let mut out = Vec::new();
        for s in grouped.series {
            let dto = SeriesDto {
                id: s.series_id,
                name: s.name,
                library_id: s.library_id,
                library_name: s.library_name,
                format: s.format,
                ..Default::default()
            };
            let item = Self::series_to_item(cfg, &dto, &libs, None, rated.remove(&dto.id));
            if !q.wants_media(&item.media_type) {
                continue;
            }
            out.push(item);
        }
        Ok(held(out))
    }

    async fn item(&self, cfg: &KavitaConfig, _media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let series_id: i64 =
            id.trim().parse().map_err(|_| PluginError::BadRequest(format!("invalid Kavita series id {id:?}")))?;
        let libs = self.fetch_libraries(cfg).await?;
        let resp = self.authed_get_raw(cfg, &format!("/api/Series/{series_id}"), None).await?;
        let series: SeriesDto =
            resp.json().map_err(|e| PluginError::Upstream(format!("invalid Kavita series JSON: {e}")))?;
        let meta = self.metadata(cfg, series_id).await?;
        let rating = match meta.age_rating {
            0 => None,
            rated => self.ratings(cfg, &libs).await?.remove(&rated),
        };
        Ok(Some(Self::series_to_item(cfg, &series, &libs, Some(&meta), rating)))
    }

    async fn fill(&self, cfg: &KavitaConfig, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "library-count" {
            return Err(PluginError::Unsupported);
        }
        let libs = self.fetch_libraries(cfg).await?;
        let series = self.series_count(cfg).await?;
        Ok(FillData::Stat {
            value: series.to_string(),
            caption: Some(format!("{} libraries", libs.len())),
            tone: Some(Tone::Ok),
            link: cfg.public_url.clone(),
        })
    }

    async fn image(
        &self,
        cfg: &KavitaConfig,
        reference: &str,
        _size: ImageSize,
    ) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id_str) = reference.strip_prefix("series/") else {
            return Ok(None);
        };
        let series_id: i64 = match id_str.trim().parse() {
            Ok(n) => n,
            Err(_) => return Ok(None),
        };
        let url = format!(
            "{}/api/image/series-cover?seriesId={series_id}&apiKey={}",
            cfg.url,
            http::encode_component(&cfg.key)
        );
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("Kavita cover fetch failed: {e}")))?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }

    async fn open_viewer(
        &self,
        cfg: &KavitaConfig,
        viewer: &str,
        item: &str,
    ) -> Result<ViewerOpenResponse, PluginError> {
        // A series' page is under its library: its item's link has both.
        if viewer != "read" {
            return Err(PluginError::BadRequest(format!("unknown viewer {viewer}")));
        }
        let found =
            self.item(cfg, BOOK, item).await?.ok_or_else(|| PluginError::BadRequest(format!("no series {item}")))?;
        let url = found.link.ok_or_else(|| {
            PluginError::BadRequest("publicUrl isn't set: there's no address a browser can open".into())
        })?;
        Ok(ViewerOpenResponse { url })
    }
}

#[async_trait]
impl Datasets for Kavita {
    async fn dataset(&self, cfg: &KavitaConfig, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "series" {
            return Err(PluginError::Unsupported);
        }
        let libs = self.fetch_libraries(cfg).await?;
        let series = self.fetch_all_series(cfg).await?;
        let rows = series
            .into_iter()
            .map(|s| {
                let lib = libs.get(&s.library_id);
                let lib_name =
                    s.library_name.or_else(|| lib.map(|l| l.name.clone())).unwrap_or_else(|| "(unknown)".into());
                let mt = lib.map(|l| map_library_type(l.lib_type)).unwrap_or(BOOK);
                BTreeMap::from([
                    ("id".into(), json!(s.id.to_string())),
                    ("title".into(), json!(s.name)),
                    ("library".into(), json!(lib_name)),
                    ("media_type".into(), json!(mt)),
                    ("pages".into(), json!(s.pages)),
                    ("pages_read".into(), json!(s.pages_read)),
                    ("format".into(), json!(format_label(s.format))),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Kavita: Artwork, Requests, Brokered, Jobs);
#[async_trait]
impl Watching for Kavita {
    async fn discover(&self, cfg: &KavitaConfig, payload: Value) -> Result<Value, PluginError> {
        discover_recent(payload, &SERVES, |req, limit| self.listed(cfg, "/api/Series/recently-added-v2", req, limit))
            .await
    }

    /// Its account's On deck.
    async fn discover_personal(&self, cfg: &KavitaConfig, payload: Value) -> Result<Value, PluginError> {
        discover_recommended(payload, &SERVES, |req, limit| self.listed(cfg, "/api/Series/on-deck", req, limit)).await
    }

    async fn progress(&self, cfg: &KavitaConfig, payload: Value) -> Result<Value, PluginError> {
        progress_of(&payload, async |q: ProgressQuery| {
            let series = some_or_all(
                &q,
                async |ids| self.fetch_series_of(cfg, ids).await,
                async || {
                    if q.taken_up {
                        self.fetch_series_where(cfg, (READ_PROGRESS, GREATER_THAN, "0")).await
                    } else {
                        self.fetch_all_series(cfg).await
                    }
                },
            )
            .await?;
            if series.is_empty() {
                return Ok(vec![]);
            }
            let libs = self.fetch_libraries(cfg).await?;
            let items = series
                .iter()
                .map(|s| {
                    let mt = libs.get(&s.library_id).map(|l| map_library_type(l.lib_type)).unwrap_or(BOOK);
                    let watched = s.pages > 0 && s.pages_read >= s.pages;
                    let play_count = if watched || s.pages_read > 0 { 1u64 } else { 0u64 };
                    let position = ProgressItem::partly(s.pages_read as f64, s.pages as f64);
                    let last_played_at = (s.pages_read > 0)
                        .then(|| {
                            normalize_rfc3339(s.latest_read_date.as_deref())
                                .or_else(|| normalize_rfc3339(s.last_chapter_added.as_deref()))
                        })
                        .flatten();
                    ProgressItem {
                        item_id: s.id.to_string(),
                        media_type: mt.into(),
                        title: s.name.clone(),
                        finished: watched,
                        position,
                        count: play_count,
                        last_at: last_played_at,
                        ..Default::default()
                    }
                })
                .collect();
            Ok(items)
        })
        .await
    }
}

/// The series `id` names, as Kavita numbers them.
fn series_id(id: &str) -> Result<i64, PluginError> {
    id.trim().parse().map_err(|_| PluginError::BadRequest(format!("invalid Kavita series id {id:?}")))
}

#[async_trait]
impl Assets for Kavita {
    async fn assets(
        &self,
        cfg: &KavitaConfig,
        _media_type: &str,
        item_id: &str,
    ) -> Result<AssetsResponse, PluginError> {
        let series_id = series_id(item_id)?;
        let series_name = self
            .authed_get_raw(cfg, &format!("/api/Series/{series_id}"), None)
            .await
            .inspect_err(|e| palantarr_sdk::log::warn!(series = series_id, error = e; "a series' name can't be read: its file is named by its id"))
            .ok()
            .and_then(|r| r.json::<SeriesDto>().ok())
            .map(|s| s.name)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("series-{series_id}"));
        let id = series_id.to_string();
        let series =
            file(format!("series:{id}"), AssetRole::Primary, format!("{series_name}.zip"), "application/zip", None);
        Ok(listed(vec![series, artwork(format!("cover:{id}"), "cover.jpg")], &id))
    }

    /// An asset, to read whole or pass on as it comes.
    async fn asset(&self, cfg: &KavitaConfig, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        match asset_parts(asset_id)?.as_slice() {
            ["series", id] => {
                let series_id = series_id(id)?;
                let token = self.token(cfg).await?;
                let request =
                    self.http.get(format!("{}/api/Download/series?seriesId={series_id}", cfg.url)).bearer_auth(&token);
                Ok(AssetSource::fetch(request, range, "application/zip"))
            }
            ["cover", id] => {
                let img = self
                    .image(cfg, &format!("series/{id}"), ImageSize::Card)
                    .await?
                    .ok_or_else(|| PluginError::BadRequest(format!("no cover for series {id}")))?;
                Ok(AssetSource::Ready(AssetBytes::new(img.content_type, img.body)))
            }
            ["meta", id] => {
                let series_id = series_id(id)?;
                let series: SeriesDto = self
                    .authed_get_raw(cfg, &format!("/api/Series/{series_id}"), None)
                    .await?
                    .json()
                    .map_err(PluginError::upstream)?;
                let meta = self.metadata(cfg, series_id).await?;
                AssetSource::json(&json!({ "series": series, "metadata": meta }))
            }
            _ => Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}"))),
        }
    }
}

palantarr_media_server::arrivals_by_rescan!(Kavita, |_c| media_root(&runtime::settings()));

#[async_trait]
impl Integration for Kavita {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(
                &[
                    (BOOK, "Books", BOOK_ICON, Field::genre()),
                    (COMIC, "Comics", COMIC_ICON, Field::publisher()),
                    (MANGA, "Manga", MANGA_ICON, Field::genre()),
                ],
                &fields(),
            ),
            offers: [
                offers(&[service::LIBRARY, service::SEARCH, service::LOOKUP, service::ASSETS], &SERVES),
                vec![suggests(&SERVES)],
            ]
            .concat(),
            fills: vec![Fill::stat("library-count", "Kavita library", 24)],
            viewers: vec![Viewer::link("read", "Read in Kavita", ViewerVerb::Read, ["*/*"])],
            settings: vec![
                Setting::new("url", "Kavita URL", SettingKind::Url)
                    .example("http://kavita:5000")
                    .required()
                    .describe("Internal URL of your Kavita server, e.g. http://kavita:5000"),
                Setting::new("apiKey", "API / OPDS key", SettingKind::Secret)
                    .required()
                    .describe("API key from Kavita User Settings -> 3rd Party Clients"),
                Setting::new("publicUrl", "Public URL", SettingKind::Url)
                    .example("https://kavita.example")
                    .describe("Optional browser-accessible Kavita URL for direct Read links"),
                media_root_setting(
                    "Kavita",
                    "/data",
                    "rescans only the library holding it",
                    "every library of its type is rescanned",
                ),
            ],
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("Kavita")],
            datasets: vec![Dataset {
                id: "series".into(),
                label: "Kavita series".into(),
                description: Some(
                    "All series in Kavita with library, media type, page counts, and reading progress.".into(),
                ),
                fields: vec![
                    Field::new("id", "Series ID", FieldKind::Text),
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("library", "Library", FieldKind::Enum),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::pages(),
                    Field::new("pages_read", "Pages read", FieldKind::Number),
                    Field::new("format", "Format", FieldKind::Enum),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "kavita-by-library".into(),
                name: "Kavita series by library".into(),
                description: Some("Series count grouped by Kavita library.".into()),
                spec: json!({
                    "render": "bar",
                    "series": [{
                        "label": "Series",
                        "source": "dataset:kavita-integration:series",
                        "metric": { "kind": "count" },
                        "group_by": "library",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("Kavita", "Kavita adds the books, comics and manga on your Kavita server to palantarr."),
                Doc::administering(
                    "Kavita",
                    "Connect Palantarr to Kavita for books, comics, manga, cover artwork, reading progress, and downloads.",
                ),
            ],
            ..manifest(ID, "Kavita", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, cfg: &KavitaConfig) -> CheckOutcome {
        if let Err(e) = self.authenticate(cfg).await {
            return CheckOutcome::failed(format!("Kavita auth failed: {e}"));
        }
        match self.fetch_libraries(cfg).await {
            Ok(libs) => CheckOutcome::ok(format!(
                "Kavita reachable ({} librar{})",
                libs.len(),
                if libs.len() == 1 { "y" } else { "ies" }
            )),
            Err(e) => CheckOutcome::failed(format!("Kavita libraries check failed: {e}")),
        }
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Kavita>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;
    use palantarr_media_server::testing;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_kavita_answers() {
        // A session's tokens are kept out, as its key is.
        let up = Upstream::start(DIR).await.hiding(&["token", "refreshToken"]);
        let c = KavitaConfig {
            url: up.url().into(),
            key: up.secret().into(),
            public_url: Some("https://kavita.example".into()),
        };
        let k = Kavita::default();
        up.hold(async |case| testing::answered(&k, &c, case).await).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid() {
        let p = Kavita::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.media_types.len(), 3);
        assert_eq!(m.offers.iter().filter(|o| !o.media_types.is_empty()).count(), 3);
        assert!(p.doc_file("README.md").is_some());
    }

    /// The library's count is Kavita's: one series asked for, the total
    /// its `Pagination` header says, not every series read.
    #[tokio::test]
    async fn the_library_count_is_the_total_kavita_says() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("POST", "/api/Plugin/authenticate") {
                Answer::json(json!({ "token": "jwt" }))
            } else if asked.is("POST", "/api/Series/all-v2") {
                let paged = r#"{"currentPage":1,"itemsPerPage":1,"totalItems":1234,"totalPages":1234}"#;
                Answer::json(json!([{ "id": 1, "name": "One", "libraryId": 1 }])).with_header("pagination", paged)
            } else if asked.is("GET", "/api/Library/libraries") {
                Answer::json(json!([{ "id": 1, "name": "Comics", "type": 1 }]))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let cfg = KavitaConfig { url: up.url().into(), key: "k".into(), public_url: None };
        let filled = Kavita::default().fill(&cfg, "library-count", FillContext::default()).await.expect("filled");
        let FillData::Stat { value, .. } = filled else { panic!("a stat: {filled:?}") };
        assert_eq!(value, "1234");
        let asked = up.asked().into_iter().find(|a| a.is("POST", "/api/Series/all-v2")).expect("series asked");
        assert_eq!(asked.query_value("PageSize").as_deref(), Some("1"));
    }

    /// On deck comes from what Kavita's account reads: never in `discover`,
    /// which anyone is shown. A list Kavita fails is a failure, never empty.
    #[tokio::test]
    async fn on_deck_is_its_accounts_and_a_list_kavita_fails_is_said() {
        use palantarr_media_server::testing;
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("POST", "/api/Plugin/authenticate") {
                Answer::json(json!({ "token": "jwt" }))
            } else if asked.is("GET", "/api/Library/libraries") {
                Answer::json(json!([{ "id": 1, "name": "Comics", "type": 1 }]))
            } else if asked.is("GET", "/api/Metadata/age-ratings") {
                Answer::json(json!([]))
            } else if asked.is("POST", "/api/Series/on-deck") {
                Answer::json(json!([{ "id": 1, "name": "One", "libraryId": 1 }]))
            } else {
                Answer::status(500)
            }
        })
        .await;
        let cfg = KavitaConfig { url: up.url().into(), key: "k".into(), public_url: None };
        let deck = Kavita::default().discover_personal(&cfg, json!({})).await.expect("on deck");
        assert_eq!(testing::lists(&deck), [("recommended".to_owned(), vec!["One".to_owned()])]);
        let asked_for = json!({ "list": "recommended" });
        assert_eq!(testing::lists(&Kavita::default().discover(&cfg, asked_for).await.expect("none")), []);
        let failed = Kavita::default().discover(&cfg, json!({})).await.expect_err("nothing read");
        assert!(failed.to_string().contains("500"), "{failed}");
    }

    /// Kavita's reader is a series' page under its library: the library
    /// the series is in, not a fixed one.
    #[tokio::test]
    async fn the_read_viewer_opens_the_series_in_its_own_library() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("POST", "/api/Plugin/authenticate") {
                Answer::json(json!({ "token": "jwt" }))
            } else if asked.is("GET", "/api/Series/42") {
                Answer::json(json!({ "id": 42, "name": "Saga", "libraryId": 7 }))
            } else if asked.is("GET", "/api/Series/metadata") {
                Answer::json(json!({ "ageRating": 0 }))
            } else if asked.is("GET", "/api/Library/libraries") {
                Answer::json(json!([{ "id": 7, "name": "Comics", "type": 1 }]))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let public =
            KavitaConfig { url: up.url().into(), key: "k".into(), public_url: Some("https://kavita.example".into()) };
        let opened = Kavita::default().open_viewer(&public, "read", "42").await.expect("opened");
        assert_eq!(opened.url, "https://kavita.example/library/7/series/42");
        let internal = KavitaConfig { public_url: None, ..public };
        assert!(Kavita::default().open_viewer(&internal, "read", "42").await.is_err());
    }

    #[test]
    fn maps_kavita_library_types_and_dates() {
        assert_eq!(map_library_type(0), MANGA);
        assert_eq!(map_library_type(1), COMIC);
        assert_eq!(map_library_type(4), COMIC);
        assert_eq!(map_library_type(2), BOOK);
        assert_eq!(map_library_type(3), BOOK);
        assert!(normalize_rfc3339(Some("0001-01-01T00:00:00")).is_none());
        assert_eq!(
            normalize_rfc3339(Some("2026-10-15T12:30:00")).map(|d| d.to_rfc3339()).as_deref(),
            Some("2026-10-15T12:30:00+00:00")
        );
    }
}
