//! Shared HTTP client and helpers for `*arr`-family integration plugins
//! (Radarr, Sonarr, Lidarr, Bazarr, Prowlarr, Chaptarr).
//!
//! Compiles for both native container plugins (`palantarr-sdk/plugin`) and
//! `wasm32-wasip2` components (`palantarr-sdk/wasm`) via [`palantarr_sdk::http::Client`].
//!
//! Core crates (`crates/server`, `crates/store`, `crates/sdk`) must never depend
//! on this crate; only `*arr` integration plugins use it.

pub mod brokered;
mod fields;
pub mod files;
pub mod integration;
pub mod variant;

/// What an *arr's plugin names throughout: the parts it implements, its
/// [`Arr`](brokered::Arr), the SDK's views and requests, and JSON.
pub mod prelude {
    pub use async_trait::async_trait;
    pub use palantarr_sdk::{
        ArtworkMatch, ArtworkResolveRequest, CalendarEntry, CalendarQuery, DatasetRows, Field, FieldKind, ImageSize,
        Item, ItemRef, ItemStatus, LibraryQuery, RequestOutcome, RequestStatus, SearchQuery, SearchResult,
        integration::{Artwork, Datasets, Requests, Views},
        runtime::{ImageResponse, PluginError},
    };
    pub use serde_json::{Value, json};

    pub use crate::{
        Named, Titled, artwork_in, brokered::Arr, dataset_fields, dataset_row, item_fields, pick, put_tags,
        put_year_and_rating, variant::Variant,
    };
}
pub mod queue;
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub mod testing;

use std::{collections::BTreeMap, time::Duration};

use palantarr_sdk::{
    CheckOutcome, ImageSize, ItemRef, RequestStatus, http,
    runtime::{ImageResponse, PluginError},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use crate::fields::{dataset_fields, dataset_row, declared_fields, item_fields, put_tags, put_year_and_rating};
use crate::variant::Variant;

const DEFAULT_TIMEOUT: Duration = http::UPSTREAM_TIMEOUT;
const STATUS_TIMEOUT: Duration = http::PROBE_TIMEOUT;

/// Structured errors returned by [`ArrClient`].
#[derive(Debug, thiserror::Error)]
pub enum ArrError {
    #[error("{service} unreachable: {message}")]
    Transport { service: &'static str, message: String },
    #[error("{service} refused the API key")]
    Unauthorized { service: &'static str },
    #[error("{service} answered HTTP {status}")]
    HttpStatus { service: &'static str, status: u16 },
    #[error("could not encode {service} request: {message}")]
    Serialize { service: &'static str, message: String },
    #[error("unexpected {service} response: {message}")]
    Deserialize { service: &'static str, message: String },
    #[error("{service} has no {what}")]
    Missing { service: &'static str, what: String },
}

/// A profile or root folder an *arr has: its id, name and path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
}

/// The one of `options` a setting names (by id, or name or path in any
/// case), or with no setting the first: `what` (a quality profile, say)
/// says which in the error.
pub fn pick<'n>(
    service: &'static str,
    options: &'n [Named],
    wanted: Option<&str>,
    what: &str,
) -> Result<&'n Named, ArrError> {
    let found = match wanted {
        None => options.first(),
        Some(w) => options
            .iter()
            .find(|o| o.id.to_string() == w || o.name.eq_ignore_ascii_case(w) || o.path.eq_ignore_ascii_case(w)),
    };
    found.ok_or_else(|| ArrError::Missing {
        service,
        what: match wanted {
            None => format!("{what} set up"),
            Some(w) => format!("{what} {w}"),
        },
    })
}

/// Where a title is added: the quality profile and root folder its settings
/// name, or the first of each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub quality_profile: i64,
    pub root_folder: String,
}

impl From<ArrError> for PluginError {
    fn from(err: ArrError) -> Self {
        PluginError::Upstream(err.to_string())
    }
}

/// Raw bytes and HTTP caching metadata returned by [`ArrClient::get_bytes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytesResponse {
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    pub cache_control: Option<String>,
    pub etag: Option<String>,
}

#[derive(Deserialize)]
struct SystemStatus {
    #[serde(default)]
    version: String,
    #[serde(default)]
    data: Option<BazarrStatusData>,
}

#[derive(Deserialize)]
struct BazarrStatusData {
    #[serde(default)]
    bazarr_version: String,
}

#[derive(Deserialize)]
struct HealthIssue {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    message: String,
}

/// Authenticated HTTP client for an `*arr` upstream instance.
#[derive(Clone)]
pub struct ArrClient<'a> {
    http: &'a http::Client,
    base_url: String,
    api_key: &'a str,
    api_prefix: &'static str,
    service_name: &'static str,
    timeout: Duration,
}

impl<'a> ArrClient<'a> {
    /// Creates a client with an explicit API prefix (e.g. `"api/v3"`, `"api/v1"`, `"api"`).
    pub fn new(
        http: &'a http::Client,
        base_url: &str,
        api_key: &'a str,
        api_prefix: &'static str,
        service_name: &'static str,
    ) -> Self {
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key,
            api_prefix: api_prefix.trim_matches('/'),
            service_name,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Creates a client for `/api/v3` services (Radarr, Sonarr).
    pub fn v3(http: &'a http::Client, base_url: &str, api_key: &'a str, service_name: &'static str) -> Self {
        Self::new(http, base_url, api_key, "api/v3", service_name)
    }

    /// Creates a client for `/api/v1` services (Lidarr, Prowlarr, Chaptarr).
    pub fn v1(http: &'a http::Client, base_url: &str, api_key: &'a str, service_name: &'static str) -> Self {
        Self::new(http, base_url, api_key, "api/v1", service_name)
    }

    /// Creates a client for `/api` services (Bazarr).
    pub fn api(http: &'a http::Client, base_url: &str, api_key: &'a str, service_name: &'static str) -> Self {
        Self::new(http, base_url, api_key, "api", service_name)
    }

    /// The service it talks to, as messages name it (`Radarr`).
    pub fn service(&self) -> &'static str {
        self.service_name
    }

    /// Overrides the per-request timeout (defaults to 10 seconds).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn api_url(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        if self.api_prefix.is_empty() {
            format!("{}/{path}", self.base_url)
        } else {
            format!("{}/{}/{path}", self.base_url, self.api_prefix)
        }
    }

    /// A request to `url` with the API key, and the client's timeout.
    fn request(&self, method: http::Method, url: String) -> http::RequestBuilder {
        self.http.request(method, url).header("X-Api-Key", self.api_key).timeout(self.timeout)
    }

    /// Sends `req`: the answer if it's a success, else what the status means.
    async fn send(&self, req: http::RequestBuilder) -> Result<http::Response, ArrError> {
        let resp =
            req.send().await.map_err(|e| ArrError::Transport { service: self.service_name, message: e.to_string() })?;
        let status = resp.status();
        if matches!(status, 401 | 403) {
            return Err(ArrError::Unauthorized { service: self.service_name });
        }
        if !resp.is_success() {
            return Err(ArrError::HttpStatus { service: self.service_name, status });
        }
        Ok(resp)
    }

    /// `body` encoded as `req`'s JSON.
    fn with_json<B: Serialize + ?Sized>(
        &self,
        req: http::RequestBuilder,
        body: &B,
    ) -> Result<http::RequestBuilder, ArrError> {
        req.json(body).map_err(|e| ArrError::Serialize { service: self.service_name, message: e.to_string() })
    }

    /// An answer's JSON.
    fn read<T: DeserializeOwned>(&self, resp: &http::Response) -> Result<T, ArrError> {
        resp.json().map_err(|e| ArrError::Deserialize { service: self.service_name, message: e.to_string() })
    }

    /// Performs an authenticated `GET` under `{base_url}/{api_prefix}/{path}` and
    /// deserializes the JSON response.
    pub async fn get_json<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<T, ArrError> {
        let resp = self.send(self.request(http::Method::Get, self.api_url(path)).query_pairs(query)).await?;
        self.read(&resp)
    }

    /// Every record of a paged list (`queue`, `history`, …), page by page
    /// until its `totalRecords`, up to [`Self::RECORDS_MAX`]: one page would
    /// leave the rest of a long queue out.
    pub async fn get_all_records<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Vec<T>, ArrError> {
        self.read_pages(path, query, Self::RECORDS_MAX, Self::RECORDS_MAX, Some).await
    }

    /// The first `want` records of a paged list that `keep` maps, read
    /// page by page: a filter the upstream can't apply still finds matches
    /// past the first page. Stops at the list's end, or once
    /// [`Self::SCAN_MAX`] records have been read.
    pub async fn get_matching_records<T: DeserializeOwned, U>(
        &self,
        path: &str,
        query: &[(&str, String)],
        want: usize,
        keep: impl FnMut(T) -> Option<U>,
    ) -> Result<Vec<U>, ArrError> {
        self.read_pages(path, query, want, Self::SCAN_MAX, keep).await
    }

    /// The most records a whole list is read to.
    pub const RECORDS_MAX: usize = 10_000;
    /// The most records read looking for matches.
    pub const SCAN_MAX: usize = 5_000;

    /// The first `want` records that `keep` maps, reading at most `scan_max`:
    /// what the two above are, with limits of their own.
    pub async fn read_pages<T: DeserializeOwned, U>(
        &self,
        path: &str,
        query: &[(&str, String)],
        want: usize,
        scan_max: usize,
        mut keep: impl FnMut(T) -> Option<U>,
    ) -> Result<Vec<U>, ArrError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page<T> {
            #[serde(default = "Vec::new")]
            records: Vec<T>,
            #[serde(default)]
            total_records: Option<usize>,
        }
        const PAGE_SIZE: usize = 100;
        let mut kept = Vec::new();
        let mut read = 0;
        for page in 1.. {
            if kept.len() >= want || read >= scan_max {
                break;
            }
            let mut q: Vec<(&str, String)> = query.to_vec();
            q.push(("page", page.to_string()));
            q.push(("pageSize", PAGE_SIZE.to_string()));
            let got: Page<T> = self.get_json(path, &q).await?;
            let n = got.records.len();
            for rec in got.records.into_iter().take(scan_max - read) {
                if let Some(u) = keep(rec) {
                    kept.push(u);
                }
            }
            read += n;
            // A short page is the last, whatever the total says (or if it says none).
            if n < PAGE_SIZE || read >= got.total_records.unwrap_or(usize::MAX) {
                break;
            }
        }
        kept.truncate(want);
        Ok(kept)
    }

    /// Performs an authenticated `POST` with a JSON body and deserializes the JSON response.
    pub async fn post_json<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ArrError> {
        let resp = self.post(path, body).await?;
        self.read(&resp)
    }

    /// Performs an authenticated `POST` with a JSON body, ignoring the response payload.
    pub async fn post_empty<B: Serialize + ?Sized>(&self, path: &str, body: &B) -> Result<(), ArrError> {
        self.post(path, body).await.map(drop)
    }

    async fn post<B: Serialize + ?Sized>(&self, path: &str, body: &B) -> Result<http::Response, ArrError> {
        self.send(self.with_json(self.request(http::Method::Post, self.api_url(path)), body)?).await
    }

    /// The [`Placement`] the settings name (by id, name or path; with none,
    /// the first of each), from the profiles and root folders it has.
    pub async fn placement(
        &self,
        quality_profile: Option<&str>,
        root_folder: Option<&str>,
    ) -> Result<Placement, ArrError> {
        let profiles: Vec<Named> = self.get_json("qualityprofile", &[]).await?;
        let folders: Vec<Named> = self.get_json("rootfolder", &[]).await?;
        Ok(Placement {
            quality_profile: pick(self.service_name, &profiles, quality_profile, "quality profile")?.id,
            root_folder: pick(self.service_name, &folders, root_folder, "root folder")?.path.clone(),
        })
    }

    /// Adds a title under `path` (`movie`, `series`): `found` as its own
    /// lookup gave it, monitored, where `placement` says, and `fields` (its
    /// add options, say) on top.
    pub async fn add(
        &self,
        path: &str,
        mut found: serde_json::Value,
        placement: &Placement,
        fields: &[(&str, serde_json::Value)],
    ) -> Result<(), ArrError> {
        let body = found.as_object_mut().ok_or_else(|| ArrError::Deserialize {
            service: self.service_name,
            message: format!("its {path} lookup was not one title"),
        })?;
        body.insert("qualityProfileId".into(), placement.quality_profile.into());
        body.insert("rootFolderPath".into(), placement.root_folder.clone().into());
        body.insert("monitored".into(), true.into());
        for (name, value) in fields {
            body.insert((*name).into(), value.clone());
        }
        self.post_empty(path, &found).await
    }

    /// Performs an authenticated `DELETE` under `{base_url}/{api_prefix}/{path}`
    /// with optional query parameters.
    pub async fn delete(&self, path: &str, query: &[(&str, String)]) -> Result<(), ArrError> {
        self.send(self.request(http::Method::Delete, self.api_url(path)).query_pairs(query)).await.map(drop)
    }

    /// Performs an authenticated `GET` against an absolute path on the host
    /// (e.g. `"/MediaCover/42/poster-500.jpg"`), returning `Ok(None)` on HTTP 404.
    pub async fn get_bytes(&self, absolute_path: &str) -> Result<Option<BytesResponse>, ArrError> {
        let path = absolute_path.trim_start_matches('/');
        let resp = match self.send(self.request(http::Method::Get, format!("{}/{path}", self.base_url))).await {
            Err(ArrError::HttpStatus { status: 404, .. }) => return Ok(None),
            other => other?,
        };
        let content_type = resp.header("content-type").map(str::to_owned);
        let cache_control = resp.header("cache-control").map(str::to_owned);
        let etag = resp.header("etag").map(str::to_owned);
        Ok(Some(BytesResponse { content_type, body: resp.into_bytes(), cache_control, etag }))
    }

    /// Fetches a cached image from `{base_url}/MediaCover/{id}/{file}` and wraps
    /// it as a palantarr [`ImageResponse`], returning `Ok(None)` on HTTP 404.
    pub async fn fetch_media_cover(&self, id: i64, file: &str) -> Result<Option<ImageResponse>, ArrError> {
        self.media_cover_at(&format!("{id}/{file}")).await
    }

    /// The file `reference` names, its path under `/MediaCover/` (as
    /// [`cover_of`] gives it, `folder` its own): none for another
    /// reference or one it hasn't.
    pub async fn media_cover_file(&self, reference: &str, folder: &str) -> Result<Option<ImageResponse>, ArrError> {
        if !is_media_cover_path(reference, folder) {
            return Ok(None);
        }
        self.media_cover_at(reference).await
    }

    async fn media_cover_at(&self, path: &str) -> Result<Option<ImageResponse>, ArrError> {
        let Some(bytes) = self.get_bytes(&format!("/MediaCover/{path}")).await? else {
            return Ok(None);
        };
        Ok(Some(ImageResponse {
            content_type: bytes.content_type.unwrap_or_else(|| "image/jpeg".to_owned()),
            body: bytes.body,
            cache_control: bytes.cache_control,
            etag: bytes.etag,
        }))
    }

    /// The poster or fanart `reference` names ([`parse_media_cover_ref`]),
    /// at `size`: none for a reference to nothing it holds, refused for one
    /// to a variant other than `variant` ([`Variant::serves`]).
    pub async fn media_cover(
        &self,
        reference: &str,
        size: ImageSize,
        variant: &Variant,
    ) -> Result<Option<ImageResponse>, PluginError> {
        let Some((asked, id, file)) = parse_media_cover_ref(reference, size) else {
            return Ok(None);
        };
        variant.serves(asked)?;
        Ok(self.fetch_media_cover(id, file).await?)
    }

    /// Doctor check against `{api_prefix}/system/status` (4-second timeout).
    ///
    /// Supports both standard `*arr` responses (`{ "version": "..." }`) and
    /// Bazarr's `{ "data": { "bazarr_version": "..." } }` envelope.
    pub async fn check_system_status(&self) -> CheckOutcome {
        let status_client = self.clone().with_timeout(STATUS_TIMEOUT);
        CheckOutcome::of(status_client.get_json::<SystemStatus>("system/status", &[]).await, |s| {
            let version = if !s.version.trim().is_empty() {
                s.version.trim()
            } else {
                s.data.as_ref().map_or("", |d| d.bazarr_version.trim())
            };
            if version.is_empty() { "Connected".to_owned() } else { format!("{} v{version}", self.service_name) }
        })
    }

    /// Doctor check against `{api_prefix}/health`.
    pub async fn check_health(&self) -> CheckOutcome {
        let issues: Vec<HealthIssue> = match self.get_json("health", &[]).await {
            Ok(v) => v,
            Err(e) => return CheckOutcome::failed(format!("Could not read {} health: {e}", self.service_name)),
        };
        let msgs: Vec<String> = issues
            .into_iter()
            .filter(|i| !i.message.trim().is_empty())
            .map(|i| if i.kind.is_empty() { i.message } else { format!("[{}] {}", i.kind, i.message) })
            .collect();
        if msgs.is_empty() {
            CheckOutcome::ok(format!("No {} health warnings", self.service_name))
        } else {
            CheckOutcome::failed(msgs.join("; "))
        }
    }
}

/// The number `r` asks for a title of `media_type` by: its `scheme` id
/// (`TMDB`). Asked for another media type, `holds` says what the *arr has
/// (`Radarr has films`).
pub fn title_id(r: &ItemRef, media_type: &str, holds: &str, scheme: &str) -> Result<i64, PluginError> {
    if r.media_type != media_type {
        return Err(PluginError::BadRequest(format!("{holds}, not {}", r.media_type)));
    }
    r.item_id.parse().map_err(|_| PluginError::BadRequest(format!("{} is not a {scheme} id", r.item_id)))
}

/// Where a request for a title the *arr has stands, by how many of its
/// `wanted` episodes or tracks it `has`: all of them on hand, some, or
/// none yet.
pub fn held_status(has: i64, wanted: i64) -> RequestStatus {
    if wanted > 0 && has >= wanted {
        RequestStatus::Available
    } else if has > 0 {
        RequestStatus::PartiallyAvailable
    } else {
        RequestStatus::Approved
    }
}

/// What an *arr calls its quality profiles and tags, by id: as a title
/// names them in `catalogue.export`.
#[derive(Debug, Clone, Default)]
pub struct Labels {
    profiles: Vec<Named>,
    tags: Vec<Tag>,
}

/// A tag: its id and label.
#[derive(Debug, Clone, Deserialize)]
struct Tag {
    id: i64,
    label: String,
}

impl Labels {
    /// The *arr's, as it has them now.
    pub async fn of(client: &ArrClient<'_>) -> Result<Labels, ArrError> {
        Ok(Labels { profiles: client.get_json("qualityprofile", &[]).await?, tags: client.get_json("tag", &[]).await? })
    }

    /// The quality profile with this id's name.
    pub fn profile(&self, id: i64) -> Option<String> {
        self.profiles.iter().find(|p| p.id == id).map(|p| p.name.clone())
    }

    /// The labels of the tags with these ids that it has.
    pub fn tags(&self, ids: &[i64]) -> Vec<String> {
        ids.iter().filter_map(|t| self.tags.iter().find(|x| x.id == *t).map(|x| x.label.clone())).collect()
    }
}

/// Where the *arr found a title's poster.
pub fn poster_url(images: &[Image]) -> Option<String> {
    images.iter().find(|i| i.cover_type.eq_ignore_ascii_case("poster")).and_then(|i| i.remote_url.clone())
}

/// A title's ids elsewhere: each scheme's number that's positive, and its
/// text that isn't blank (trimmed).
pub fn external_ids(numbers: &[(&str, Option<i64>)], texts: &[(&str, Option<&str>)]) -> BTreeMap<String, String> {
    let numbers = numbers.iter().filter_map(|(k, n)| n.filter(|n| *n > 0).map(|n| ((*k).to_owned(), n.to_string())));
    let texts = texts
        .iter()
        .filter_map(|(k, t)| t.map(str::trim).filter(|t| !t.is_empty()).map(|t| ((*k).to_owned(), t.to_owned())));
    numbers.chain(texts).collect()
}

/// Each title asked for that the library under `path` (all of
/// `media_type`) holds: see [`artwork_matches`].
pub async fn artwork_in<T: Titled + DeserializeOwned>(
    client: &ArrClient<'_>,
    path: &str,
    media_type: &str,
    req: &palantarr_sdk::ArtworkResolveRequest,
) -> Result<Vec<palantarr_sdk::ArtworkMatch>, ArrError> {
    let library: Vec<T> = client.get_json(path, &[]).await?;
    Ok(artwork_matches(&library, media_type, req))
}

/// Parses a palantarr image reference (`"{id}/{kind}"` or `"v/{variant}/{id}/{kind}"`)
/// into `(variant, item_id, media_cover_filename)` for `*arr`'s `/MediaCover` endpoint.
pub fn parse_media_cover_ref(reference: &str, size: ImageSize) -> Option<(Option<&str>, i64, &'static str)> {
    let (variant, id_str, kind) = match reference.strip_prefix("v/") {
        Some(rest) => {
            let mut parts = rest.splitn(3, '/');
            let (Some(v), Some(id), Some(k)) = (parts.next(), parts.next(), parts.next()) else {
                return None;
            };
            if v.is_empty() {
                return None;
            }
            (Some(v), id, k)
        }
        None => {
            let (id, k) = reference.split_once('/')?;
            (None, id, k)
        }
    };
    let id = id_str.parse::<i64>().ok()?;
    if id <= 0 {
        return None;
    }
    let file = match (kind, size) {
        ("poster", ImageSize::Thumb) => "poster-250.jpg",
        ("poster", ImageSize::Card) => "poster-500.jpg",
        ("poster", ImageSize::Full) => "poster.jpg",
        ("fanart", ImageSize::Thumb | ImageSize::Card) => "fanart-360.jpg",
        ("fanart", ImageSize::Full) => "fanart.jpg",
        _ => return None,
    };
    Some((variant, id, file))
}

/// One of a title's images, as an *arr lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub cover_type: String,
    /// The *arr's own copy, by its path on the *arr (`/MediaCover/...`).
    pub url: Option<String>,
    /// Where the *arr found it.
    pub remote_url: Option<String>,
}

/// Its poster or cover (else its first image): the *arr's own copy, by its
/// path under `/MediaCover/` as an image ref (see [`is_media_cover_path`]).
/// Where the *arr found it is another's to give, by the title's ids.
pub fn cover_of(images: &[Image], folder: &str) -> Option<String> {
    let pick = images
        .iter()
        .find(|i| i.cover_type.eq_ignore_ascii_case("poster") || i.cover_type.eq_ignore_ascii_case("cover"))
        .or_else(|| images.first())?;
    let own =
        pick.url.as_deref().and_then(|u| u.strip_prefix("/MediaCover/")).map(|u| u.split('?').next().unwrap_or(u));
    own.filter(|p| is_media_cover_path(p, folder)).map(palantarr_sdk::image_ref)
}

/// A path under an *arr's `/MediaCover/`: a title's `<id>/<file>`, or, in
/// `folder` (Lidarr's `Albums`, Readarr's `Books`), `<folder>/<id>/<file>`.
pub fn is_media_cover_path(path: &str, folder: &str) -> bool {
    let path = path.strip_prefix(folder).and_then(|p| p.strip_prefix('/')).unwrap_or(path);
    let Some((id, file)) = path.split_once('/') else {
        return false;
    };
    let Some((name, ext)) = file.rsplit_once('.') else {
        return false;
    };
    !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && matches!(ext, "jpg" | "png")
}

/// A title in an *arr's library, as artwork is found for it.
pub trait Titled {
    /// Its *arr id.
    fn arr_id(&self) -> i64;
    /// Its ids elsewhere, by scheme.
    fn external_ids(&self) -> BTreeMap<String, String>;
    fn images(&self) -> &[Image];

    /// Its poster: the *arr's copy once it's in the library. Where the
    /// *arr found it is another's to give, by the title's ids.
    fn poster(&self) -> Option<String> {
        self.images().iter().find(|i| i.cover_type == "poster")?;
        (self.arr_id() > 0).then(|| palantarr_sdk::image_ref(format!("{}/poster", self.arr_id())))
    }
}

/// Each title asked for that `library` (all of `media_type`) holds, by any
/// external id: its poster and fanart, as `{id}/poster` and `{id}/fanart`.
pub fn artwork_matches<T: Titled>(
    library: &[T],
    media_type: &str,
    req: &palantarr_sdk::ArtworkResolveRequest,
) -> Vec<palantarr_sdk::ArtworkMatch> {
    use palantarr_sdk::ArtworkRole;
    let held = palantarr_sdk::ByExternalId::new(
        library.iter().filter(|t| t.arr_id() > 0).map(|t| (t, media_type, t.external_ids())),
    );
    req.items
        .iter()
        .map(|lookup| {
            let found = held.find(lookup);
            let mut roles = std::collections::BTreeMap::new();
            if let Some(t) = found {
                let has = |kind: &str| t.images().iter().any(|i| i.cover_type == kind);
                if has("poster") {
                    roles.insert(ArtworkRole::Cover, format!("{}/poster", t.arr_id()));
                }
                if has("fanart") {
                    roles.insert(ArtworkRole::Backdrop, format!("{}/fanart", t.arr_id()));
                }
            }
            palantarr_sdk::ArtworkMatch::from(roles)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Title(i64, &'static str, Vec<Image>);

    fn title(id: i64, tmdb: &'static str, kinds: &[&str]) -> Title {
        Title(id, tmdb, kinds.iter().map(|k| Image { cover_type: (*k).into(), ..Default::default() }).collect())
    }

    impl Titled for Title {
        fn arr_id(&self) -> i64 {
            self.0
        }
        fn external_ids(&self) -> std::collections::BTreeMap<String, String> {
            [("tmdb".to_owned(), self.1.to_owned())].into()
        }
        fn images(&self) -> &[Image] {
            &self.2
        }
    }

    #[test]
    fn a_title_held_offers_its_poster_and_fanart_and_one_not_held_nothing() {
        let library = [title(7, "603", &["poster", "fanart"]), title(0, "604", &["poster"])];
        let lookup = |id: &str| palantarr_sdk::ArtworkLookup {
            media_type: "film".into(),
            external_ids: [("tmdb".to_owned(), id.to_owned())].into(),
            roles: vec![],
            ..Default::default()
        };
        let req = palantarr_sdk::ArtworkResolveRequest { items: vec![lookup("603"), lookup("604"), lookup("1")] };
        let got = artwork_matches(&library, "film", &req);
        assert!(artwork_matches(&library, "show", &req).iter().all(|m| m.roles.is_empty()), "another media type");
        assert_eq!(got[0].roles.values().collect::<Vec<_>>(), ["7/poster", "7/fanart"]);
        assert!(got[1].roles.is_empty(), "not yet in the library (no id)");
        assert!(got[2].roles.is_empty());
    }

    #[test]
    fn external_ids_are_the_positive_numbers_and_the_texts_given() {
        let ids = external_ids(
            &[("tvdb", Some(81189)), ("tmdb", Some(0)), ("x", None)],
            &[("imdb", Some(" tt1 ")), ("y", Some(" "))],
        );
        assert_eq!(ids, BTreeMap::from([("tvdb".into(), "81189".into()), ("imdb".into(), "tt1".into())]));
    }

    #[test]
    fn a_held_title_is_available_with_all_it_wants_and_partially_with_some() {
        assert_eq!(held_status(108, 108), RequestStatus::Available);
        assert_eq!(held_status(1, 108), RequestStatus::PartiallyAvailable);
        assert_eq!(held_status(0, 108), RequestStatus::Approved);
        assert_eq!(held_status(0, 0), RequestStatus::Approved, "nothing wanted yet is nothing on hand");
        assert_eq!(held_status(3, 0), RequestStatus::PartiallyAvailable, "files of what it no longer counts");
    }

    #[test]
    fn a_setting_picks_by_id_name_or_path_and_none_picks_the_first() {
        let named = |id, name: &str, path: &str| Named { id, name: name.into(), path: path.into() };
        let opts = [named(1, "Any", "/films"), named(4, "HD-1080p", "/movies")];
        assert_eq!(pick("Radarr", &opts, None, "x").unwrap().id, 1);
        assert_eq!(pick("Radarr", &opts, Some("HD-1080p"), "x").unwrap().id, 4);
        assert_eq!(pick("Radarr", &opts, Some("hd-1080P"), "x").unwrap().id, 4);
        assert_eq!(pick("Radarr", &opts, Some("4"), "x").unwrap().id, 4);
        assert_eq!(pick("Radarr", &opts, Some("/movies"), "x").unwrap().id, 4);
        let missing = pick("Radarr", &opts, Some("4K"), "quality profile").unwrap_err();
        assert_eq!(missing.to_string(), "Radarr has no quality profile 4K");
        assert_eq!(
            pick("Radarr", &[], None, "root folder").unwrap_err().to_string(),
            "Radarr has no root folder set up"
        );
    }

    #[test]
    fn a_cover_is_the_arrs_own_copy_by_its_path_or_none() {
        let image = |kind: &str, url: Option<&str>, remote: Option<&str>| Image {
            cover_type: kind.into(),
            url: url.map(str::to_owned),
            remote_url: remote.map(str::to_owned),
        };
        let own = [image("fanart", None, None), image("cover", Some("/MediaCover/Books/4/cover.jpg?v=1"), None)];
        assert_eq!(cover_of(&own, "Books").as_deref(), Some("plugin-image:Books/4/cover.jpg"));
        let found = [image("poster", Some("/MediaCoverProxy/x/y.jpg"), Some("https://img.example/b.jpg"))];
        assert_eq!(cover_of(&found, "Books"), None, "where it was found is another's to give");
        let local = [image("poster", None, Some("/config/MediaCover/1/poster.jpg"))];
        assert_eq!(cover_of(&local, "Albums"), None, "nowhere a browser reaches");
        assert_eq!(cover_of(&[], "Albums"), None);

        assert!(is_media_cover_path("1/poster.jpg", "Albums"));
        assert!(is_media_cover_path("Albums/4/cover-500.png", "Albums"));
        for bad in ["../1/poster.jpg", "1/../poster.jpg", "x/poster.jpg", "1/poster.exe", "Albums/4/a/cover.jpg"] {
            assert!(!is_media_cover_path(bad, "Albums"), "{bad}");
        }
        assert!(!is_media_cover_path("Books/4/cover.jpg", "Albums"), "another *arr's folder");
    }

    #[test]
    fn parses_media_cover_references_with_and_without_variant() {
        assert_eq!(parse_media_cover_ref("42/poster", ImageSize::Thumb), Some((None, 42, "poster-250.jpg")));
        assert_eq!(parse_media_cover_ref("42/poster", ImageSize::Card), Some((None, 42, "poster-500.jpg")));
        assert_eq!(parse_media_cover_ref("42/poster", ImageSize::Full), Some((None, 42, "poster.jpg")));
        assert_eq!(parse_media_cover_ref("42/fanart", ImageSize::Thumb), Some((None, 42, "fanart-360.jpg")));
        assert_eq!(parse_media_cover_ref("42/fanart", ImageSize::Card), Some((None, 42, "fanart-360.jpg")));
        assert_eq!(parse_media_cover_ref("42/fanart", ImageSize::Full), Some((None, 42, "fanart.jpg")));
        assert_eq!(parse_media_cover_ref("v/4k/99/poster", ImageSize::Card), Some((Some("4k"), 99, "poster-500.jpg")));
        assert_eq!(parse_media_cover_ref("0/poster", ImageSize::Card), None);
        assert_eq!(parse_media_cover_ref("-5/poster", ImageSize::Card), None);
        assert_eq!(parse_media_cover_ref("abc/poster", ImageSize::Card), None);
        assert_eq!(parse_media_cover_ref("42/banner", ImageSize::Card), None);
        assert_eq!(parse_media_cover_ref("v/4k/only-two", ImageSize::Card), None);
        assert_eq!(parse_media_cover_ref("invalid", ImageSize::Card), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod http_tests {
        use axum::{
            Json, Router,
            extract::Query,
            http::{HeaderMap, StatusCode},
            response::IntoResponse,
            routing::{delete, get, post},
        };
        use serde_json::{Value, json};
        use std::collections::HashMap;

        use super::*;

        #[tokio::test]
        async fn get_post_and_error_handling() {
            let app = Router::new()
                .route(
                    "/api/v3/items",
                    get(|headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                        if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("secret") {
                            return StatusCode::UNAUTHORIZED.into_response();
                        }
                        Json(json!({ "term": q.get("term").cloned().unwrap_or_default() })).into_response()
                    }),
                )
                .route(
                    "/api/v3/items",
                    post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                        if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("secret") {
                            return StatusCode::FORBIDDEN.into_response();
                        }
                        Json(json!({ "added": body["title"] })).into_response()
                    }),
                )
                .route("/api/v3/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));

            let base = palantarr_sdk::testing::serve(app).await;
            let http = http::Client::new();
            let ok_client = ArrClient::v3(&http, &format!("{base}/"), "secret", "Radarr");

            let got: Value = ok_client.get_json("items", &[("term", "dune".into())]).await.unwrap();
            assert_eq!(got["term"], "dune");

            let posted: Value = ok_client.post_json("items", &json!({ "title": "Dune" })).await.unwrap();
            assert_eq!(posted["added"], "Dune");

            ok_client.post_empty("items", &json!({ "title": "Dune" })).await.unwrap();

            let err = ok_client.get_json::<Value>("boom", &[]).await.unwrap_err();
            assert!(matches!(err, ArrError::HttpStatus { service: "Radarr", status: 500 }));
            assert_eq!(err.to_string(), "Radarr answered HTTP 500");

            let bad_client = ArrClient::v3(&http, &base, "wrong", "Radarr");
            let unauth = bad_client.get_json::<Value>("items", &[]).await.unwrap_err();
            assert!(matches!(unauth, ArrError::Unauthorized { service: "Radarr" }));
            assert_eq!(unauth.to_string(), "Radarr refused the API key");
        }

        #[tokio::test]
        async fn system_status_and_health_checks() {
            let app = Router::new()
                .route(
                    "/api/v3/system/status",
                    get(|headers: HeaderMap| async move {
                        if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("k") {
                            return StatusCode::UNAUTHORIZED.into_response();
                        }
                        Json(json!({ "version": "5.10.0" })).into_response()
                    }),
                )
                .route("/api/v3/health", get(|| async { Json(json!([{ "type": "warning", "message": "Disk low" }])) }))
                .route("/api/system/status", get(|| async { Json(json!({ "data": { "bazarr_version": "1.4.5" } })) }))
                .route("/api/v1/health", get(|| async { Json(json!([])) }));

            let base = palantarr_sdk::testing::serve(app).await;
            let http = http::Client::new();

            let ok = ArrClient::v3(&http, &base, "k", "Radarr").check_system_status().await;
            assert!(ok.ok);
            assert_eq!(ok.message, "Radarr v5.10.0");

            let bad = ArrClient::v3(&http, &base, "nope", "Radarr").check_system_status().await;
            assert!(!bad.ok);
            assert_eq!(bad.message, "Radarr refused the API key");

            let bazarr = ArrClient::api(&http, &base, "k", "Bazarr").check_system_status().await;
            assert!(bazarr.ok);
            assert_eq!(bazarr.message, "Bazarr v1.4.5");

            let warn = ArrClient::v3(&http, &base, "k", "Radarr").check_health().await;
            assert!(!warn.ok);
            assert_eq!(warn.message, "[warning] Disk low");

            let clean = ArrClient::v1(&http, &base, "k", "Lidarr").check_health().await;
            assert!(clean.ok);
            assert_eq!(clean.message, "No Lidarr health warnings");
        }

        #[tokio::test]
        async fn fetch_media_cover_proxies_bytes_and_handles_404() {
            let app = Router::new().route(
                "/MediaCover/42/poster-500.jpg",
                get(|headers: HeaderMap| async move {
                    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("k") {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    (
                        StatusCode::OK,
                        [("content-type", "image/jpeg"), ("cache-control", "max-age=3600"), ("etag", "\"abc\"")],
                        vec![0xFFu8, 0xD8, 0xFF],
                    )
                        .into_response()
                }),
            );

            let base = palantarr_sdk::testing::serve(app).await;
            let http = http::Client::new();
            let client = ArrClient::v3(&http, &base, "k", "Radarr");

            let img = client.fetch_media_cover(42, "poster-500.jpg").await.unwrap().unwrap();
            assert_eq!(img.content_type, "image/jpeg");
            assert_eq!(img.cache_control.as_deref(), Some("max-age=3600"));
            assert_eq!(img.etag.as_deref(), Some("\"abc\""));
            assert_eq!(img.body, vec![0xFF, 0xD8, 0xFF]);

            let missing = client.fetch_media_cover(99, "poster-500.jpg").await.unwrap();
            assert!(missing.is_none());
        }

        #[tokio::test]
        async fn delete_sends_api_key_and_query_params_and_maps_errors() {
            let app = Router::new()
                .route(
                    "/api/v3/movie/7",
                    delete(|headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                        if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("secret") {
                            return StatusCode::UNAUTHORIZED;
                        }
                        if q.get("deleteFiles").map(String::as_str) != Some("true") {
                            return StatusCode::BAD_REQUEST;
                        }
                        StatusCode::OK
                    }),
                )
                .route("/api/v3/movie/99", delete(|| async { StatusCode::NOT_FOUND }));

            let base = palantarr_sdk::testing::serve(app).await;
            let http = http::Client::new();
            let client = ArrClient::v3(&http, &base, "secret", "Radarr");

            client.delete("movie/7", &[("deleteFiles", "true".into())]).await.unwrap();

            let not_found = client.delete("movie/99", &[]).await.unwrap_err();
            assert!(matches!(not_found, ArrError::HttpStatus { service: "Radarr", status: 404 }));

            let unauth = ArrClient::v3(&http, &base, "wrong", "Radarr")
                .delete("movie/7", &[("deleteFiles", "true".into())])
                .await
                .unwrap_err();
            assert!(matches!(unauth, ArrError::Unauthorized { service: "Radarr" }));
        }
    }
}
