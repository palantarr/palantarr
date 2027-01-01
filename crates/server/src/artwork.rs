//! Artwork without duplication:
//!
//! - Image proxy (`GET /api/v1/plugins/{plugin}/images/{*path}`): streams images
//!   directly from a plugin's `/v1/images/{*path}` behind login, forwarding
//!   `Cache-Control` and `ETag` while storing **no** image bytes in palantarr.
//! - Ordered artwork resolver (`service::ARTWORK`): walks admin-ordered
//!   artwork sources for items carrying `external_ids`, caching only lightweight
//!   resolved URL references (never image bytes) and always falling back to the
//!   item's own provider image.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use palantarr_sdk::{
    ArtworkLookup, ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, Failure, FromPlugin, ImageSize,
    Item, ItemPart, parse_image_ref, service,
};

use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
    broker::{Types, offered},
    clock::Clock,
    follow::Follow,
    media::{Deadline, Who},
    registry::Plugin,
    users::{Can, ToBrowse},
};
use palantarr_sdk::sync::RwLocked as _;

/// How long a resolved reference is kept. A source's event drops its own
/// at once, so this only bounds a change made upstream without one.
pub const REF_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
/// The most references kept: past it, expired ones go, then the oldest.
const REF_CACHE_MAX: usize = 50_000;
/// Maximum image payload buffered through the proxy.
const MAX_IMAGE_BYTES: usize = palantarr_sdk::IMAGE_MAX_BYTES;

/// How long a plugin may take over an image for another plugin: one taken
/// from a title's own file is made as it's asked for. Less than the asking
/// plugin waits.
const MADE_WITHIN: Duration = Duration::from_secs(25);

/// Image types allowed through the image proxy (`svg` intentionally
/// excluded so untrusted plugin bytes cannot carry active script).
const IMAGE_TYPES: &[&str] = palantarr_sdk::IMAGE_TYPES;

const ROLES_TO_RESOLVE: &[ArtworkRole] = &[ArtworkRole::Cover, ArtworkRole::Backdrop, ArtworkRole::Logo];

/// Cache key: `(source_plugin, media_type, sorted (scheme, value) pairs)`.
type RefKey = (String, String, Vec<(String, String)>);

struct RefEntry {
    url: String,
    version: String,
    roles: BTreeMap<ArtworkRole, String>,
    fetched_at: Instant,
}

/// Lightweight reference-only cache of which artwork source resolved which
/// URLs for an item's `external_ids`. Stores references only, never image bytes.
#[derive(Clone)]
pub struct ArtworkCache {
    ttl: Duration,
    clock: Clock,
    max: usize,
    entries: Arc<RwLock<HashMap<RefKey, RefEntry>>>,
}

impl ArtworkCache {
    pub fn new(ttl: Duration, clock: Clock) -> Self {
        Self::with_capacity(ttl, REF_CACHE_MAX, clock)
    }

    pub fn with_capacity(ttl: Duration, max: usize, clock: Clock) -> Self {
        ArtworkCache { ttl, clock, max, entries: Default::default() }
    }

    pub fn len(&self) -> usize {
        self.entries.reading().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        self.entries.writing().clear();
    }

    pub fn invalidate(&self, plugin: &str) {
        self.entries.writing().retain(|k, _| k.0 != plugin);
    }

    fn get(&self, key: &RefKey, p: &Plugin) -> Option<BTreeMap<ArtworkRole, String>> {
        if self.ttl.is_zero() {
            return None;
        }
        let guard = self.entries.reading();
        let entry = guard.get(key)?;
        (entry.url == p.url && entry.version == p.manifest.version && self.clock.since(entry.fetched_at) < self.ttl)
            .then(|| entry.roles.clone())
    }

    fn put(&self, key: RefKey, p: &Plugin, roles: BTreeMap<ArtworkRole, String>) {
        if self.ttl.is_zero() {
            return;
        }
        let mut entries = self.entries.writing();
        if entries.len() >= self.max && !entries.contains_key(&key) {
            entries.retain(|_, e| self.clock.since(e.fetched_at) < self.ttl);
            if entries.len() >= self.max {
                // Down to nine tenths, so this isn't done again at the next put.
                let mut ages: Vec<(Instant, RefKey)> = entries.iter().map(|(k, e)| (e.fetched_at, k.clone())).collect();
                ages.sort_by_key(|(at, _)| *at);
                let over = entries.len() + 1 - self.max * 9 / 10;
                for (_, k) in ages.into_iter().take(over) {
                    entries.remove(&k);
                }
            }
        }
        entries.insert(
            key,
            RefEntry { url: p.url.clone(), version: p.manifest.version.clone(), roles, fetched_at: self.clock.now() },
        );
    }
}

/// Builds the browser-facing server proxy URL for a plugin-served image ref.
pub fn proxy_url(plugin: &str, reference: &str, size: Option<ImageSize>) -> String {
    let base = palantarr_sdk::http::image_path(plugin, reference);
    match size {
        Some(s) if s != ImageSize::Card => format!("{base}?size={}", s.as_str()),
        _ => base,
    }
}

/// Rewrites `plugin-image:<ref>` to `/api/v1/plugins/{plugin}/images/{ref}`,
/// leaving absolute URLs and `data:` URLs untouched.
pub fn rewrite_image(plugin: &str, image: Option<String>) -> Option<String> {
    image.map(|img| palantarr_sdk::http::served_image(plugin, &img))
}

/// `item`'s images as `plugin` gave them, as a browser loads them
/// ([`rewrite_image`]): its image, its artwork, and its parts'.
pub fn serve_images(plugin: &str, item: &mut Item) {
    item.image = rewrite_image(plugin, item.image.take());
    for url in item.artwork.values_mut() {
        *url = palantarr_sdk::http::served_image(plugin, url);
    }
    serve_part_images(plugin, &mut item.parts);
}

fn serve_part_images(plugin: &str, parts: &mut [ItemPart]) {
    for part in parts {
        part.image = rewrite_image(plugin, part.image.take());
        serve_part_images(plugin, &mut part.parts);
    }
}

/// `GET /api/v1/plugins/{plugin}/images/{*path}?size=thumb|card|full`:
/// proxies an image directly from `plugin`'s `/v1/images/{*path}` behind login,
/// preserving `Cache-Control` and `ETag` and never storing image bytes on disk.
/// A plugin not running here is the followed server's ([`followed_image`]).
pub async fn proxy_image(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, path)): Path<(String, String)>,
    Query(raw): Query<BTreeMap<String, String>>,
    req_headers: HeaderMap,
) -> Response {
    let size = ImageSize::parse(raw.get("size").map(String::as_str));
    let Some(p) = s.registry.find(&plugin) else {
        return match &s.follows {
            Some(f) => followed_image(f, &plugin, &path, size, &req_headers).await,
            None => error(StatusCode::NOT_FOUND, format!("no plugin {plugin}")),
        };
    };
    let url = match image_url(&p, &path, size) {
        Ok(url) => url,
        Err(refused) => return refused,
    };
    let req =
        Who { http: s.registry.http(), user: &user, grants: &s.grants }.request_to(reqwest::Method::GET, &p, &url);
    match unless_current(req, &req_headers).send().await {
        Ok(r) => passed_on(&plugin, &path, r, &req_headers).await.0,
        Err(e) => crate::api::unanswered(&plugin, e),
    }
}

/// An image of the server this one follows, for an item it lists: passed
/// through. Of a title held neither there nor here, a thumbnail of it is
/// kept (asked for whole, if none is yet), and answers when the server
/// can't; a held title's is never kept (see `offline`).
async fn followed_image(f: &Follow, plugin: &str, path: &str, size: ImageSize, req_headers: &HeaderMap) -> Response {
    let segments: Vec<String> = path.split('/').map(palantarr_sdk::http::encode_component).collect();
    let at = format!("/api/v1/plugins/{}/images/{}?size={}", plugin, segments.join("/"), size.as_str());
    let key = palantarr_sdk::http::image_path(plugin, path);
    let copy = f.offline();
    let cached = || copy.and_then(|o| o.cached_art(&key)).map(thumbnail_answer);
    // Not kept yet: asked for whole, even when the browser has it.
    let none = HeaderMap::new();
    let req_headers = if copy.is_some_and(|o| o.wants_art(&key)) { &none } else { req_headers };
    let r = match f.send(unless_current(f.call(reqwest::Method::GET, &at), req_headers)).await {
        Ok(r) => r,
        Err(e) => return cached().unwrap_or_else(|| error(StatusCode::BAD_GATEWAY, e)),
    };
    if r.status().is_server_error()
        && let Some(answer) = cached()
    {
        return answer;
    }
    let (answer, picture) = passed_on(plugin, path, r, req_headers).await;
    if let (Some(o), Some(picture)) = (copy, picture) {
        o.art_seen(key, picture);
    }
    answer
}

/// A thumbnail kept here, answering for the server's picture: looked for
/// again next time, so the whole one shows once it's back.
fn thumbnail_answer(bytes: Vec<u8>) -> Response {
    image_answer("image/jpeg")
        .header(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"))
        .body(axum::body::Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// `req`, asking only for a change from the copy the browser said it has.
fn unless_current(req: reqwest::RequestBuilder, req_headers: &HeaderMap) -> reqwest::RequestBuilder {
    match req_headers.get(header::IF_NONE_MATCH) {
        Some(inm) => req.header(header::IF_NONE_MATCH, inm),
        None => req,
    }
}

/// `plugin`'s answer `r` for its image `path`, passed on as the image
/// proxy answers: unchanged (`304`) when the browser's copy is current,
/// else the image, its `Cache-Control` kept private and its `ETag`; and
/// the picture, when it was answered whole.
async fn passed_on(
    plugin: &str,
    path: &str,
    r: reqwest::Response,
    req_headers: &HeaderMap,
) -> (Response, Option<axum::body::Bytes>) {
    if r.status() == reqwest::StatusCode::NOT_MODIFIED {
        return (not_modified(r.headers().get(header::ETAG)), None);
    }
    let (essence, r) = match image_type(plugin, r, path).await {
        Ok(image) => image,
        Err(refused) => return (refused, None),
    };
    let cache_control = r
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(kept_privately)
        .unwrap_or_else(|| "private, max-age=3600".into());
    let etag = r.headers().get(header::ETAG).cloned();
    if let (Some(inm), Some(et)) = (
        req_headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()),
        etag.as_ref().and_then(|v| v.to_str().ok()),
    ) && palantarr_sdk::http::etag_matches(inm, et)
    {
        return (not_modified(etag.as_ref()), None);
    }
    let body = match image_bytes(plugin, r).await {
        Ok(body) => axum::body::Bytes::from(body),
        Err(refused) => return (refused, None),
    };
    let mut b = image_answer(&essence).header(
        header::CACHE_CONTROL,
        HeaderValue::from_str(&cache_control).unwrap_or_else(|_| HeaderValue::from_static("private, max-age=3600")),
    );
    if let Some(etag) = etag {
        b = b.header(header::ETAG, etag);
    }
    let answer = b
        .body(axum::body::Body::from(body.clone()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    (answer, Some(body))
}

/// `304`, with the `ETag` if there is one.
fn not_modified(etag: Option<&HeaderValue>) -> Response {
    let mut resp = Response::builder().status(StatusCode::NOT_MODIFIED);
    if let Some(etag) = etag {
        resp = resp.header(header::ETAG, etag);
    }
    resp.body(axum::body::Body::empty()).unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response())
}

#[derive(serde::Deserialize)]
pub struct ForPlugin {
    /// The capability the image was given under: artwork, for none.
    #[serde(default)]
    capability: Option<String>,
    /// The media type the image is wanted for: none, any.
    #[serde(default)]
    media_type: Option<String>,
    /// Its size: full, for none.
    #[serde(default)]
    size: Option<String>,
}

/// `GET /api/v1/plugin-images/{plugin}/{*path}?capability=&media_type=&size=`
/// (plugin port): an image `plugin` serves at `/v1/images/{path}`, for a
/// plugin keeping a title's art beside its files (from an `artwork`
/// source), or passing on what `plugin` answered it (in a capability's
/// answer, to show as its own). Only of a plugin serving the capability
/// for the media type, to a plugin whose need of it an admin approved: the
/// one rule ([`crate::broker::serving`]) the broker calls by. Its
/// `Cache-Control` and `ETag` go with it; nothing is kept.
pub async fn for_plugin(
    caller: PluginCaller,
    State(s): State<AppState>,
    Path((plugin, path)): Path<(String, String)>,
    Query(q): Query<ForPlugin>,
) -> Response {
    let consumer = match crate::broker::calling(&s, &caller) {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    let capability = q.capability.as_deref().filter(|c| !c.is_empty()).unwrap_or(service::ARTWORK);
    let media_type = q.media_type.as_deref();
    if let Err(refused) = crate::broker::approved_need(&s, &consumer, capability, media_type).await {
        return *refused;
    }
    let types = Types::of(media_type);
    let Ok(serving) = crate::broker::serving(&s, &[caller.plugin.as_str()], capability, &types, None).await else {
        return crate::broker::order_unreadable();
    };
    let Some(p) = serving.ready.into_iter().find(|p| p.manifest.id == plugin) else {
        return error(StatusCode::FORBIDDEN, format!("{plugin} serves no {capability} {} may read", caller.plugin));
    };
    let size = q.size.as_deref().map_or(ImageSize::Full, |raw| ImageSize::parse(Some(raw)));
    let url = match image_url(&p, &path, size) {
        Ok(url) => url,
        Err(refused) => return refused,
    };
    let r = match p.call(s.registry.http(), reqwest::Method::GET, &url).timeout(MADE_WITHIN).send().await {
        Ok(r) => r,
        Err(e) => return crate::api::unanswered(&plugin, e),
    };
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return error(StatusCode::NOT_FOUND, format!("{plugin} has no image {path}"));
    }
    let (essence, r) = match image_type(&plugin, r, &path).await {
        Ok(image) => image,
        Err(refused) => return refused,
    };
    let kept: Vec<_> = [header::CACHE_CONTROL, header::ETAG]
        .into_iter()
        .filter_map(|h| Some((h.clone(), r.headers().get(h)?.clone())))
        .collect();
    match image_bytes(&plugin, r).await {
        Ok(body) => kept
            .into_iter()
            .fold(image_answer(&essence), |b, (name, value)| b.header(name, value))
            .body(axum::body::Body::from(body))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(refused) => refused,
    }
}

/// Where `p` serves its image `path` at `size`; else the answer refusing
/// the path.
#[allow(clippy::result_large_err)]
fn image_url(p: &Plugin, path: &str, size: ImageSize) -> Result<String, Response> {
    let size = format!("size={}", size.as_str());
    crate::plugin_ui::plugin_url(p, "images", path, Some(&size))
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "an image path has no empty, . or .. segments"))
}

/// The image `plugin` answered for `path` and its type, when it's one let
/// through ([`IMAGE_TYPES`]); else the answer refusing it.
#[allow(clippy::result_large_err)]
async fn image_type(plugin: &str, r: reqwest::Response, path: &str) -> Result<(String, reqwest::Response), Response> {
    let (essence, r) = crate::plugin_ui::file_type(plugin, r, &format!("image {path}")).await?;
    if !IMAGE_TYPES.contains(&essence.as_str()) {
        return Err(error(StatusCode::BAD_GATEWAY, format!("{plugin}: unsupported image type {essence:?}")));
    }
    Ok((essence, r))
}

/// The image `plugin` answered, read to [`MAX_IMAGE_BYTES`]; else the
/// answer refusing it.
#[allow(clippy::result_large_err)]
async fn image_bytes(plugin: &str, mut r: reqwest::Response) -> Result<Vec<u8>, Response> {
    let over = || error(StatusCode::BAD_GATEWAY, format!("{plugin}: image exceeds {MAX_IMAGE_BYTES} bytes"));
    if r.content_length().is_some_and(|n| n > MAX_IMAGE_BYTES as u64) {
        return Err(over());
    }
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| crate::api::unanswered(plugin, e))? {
        if body.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
            return Err(over());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// An image answer of type `essence` (one [`image_type`] let through),
/// never sniffed as another, and running nothing if opened on its own.
pub(crate) fn image_answer(essence: &str) -> axum::http::response::Builder {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, HeaderValue::from_str(essence).expect("allowed image type"))
        .header(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"))
        .header(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"))
}

/// A plugin's caching for an image served behind login, kept to the
/// browser: `public` becomes `private`, and `private` is added if missing.
fn kept_privately(cache_control: &str) -> String {
    let rest = cache_control
        .split(',')
        .map(str::trim)
        .filter(|d| !d.is_empty() && !d.eq_ignore_ascii_case("public") && !d.eq_ignore_ascii_case("private"));
    std::iter::once("private").chain(rest).collect::<Vec<_>>().join(", ")
}

/// The artwork sources enabled and configured, in their order; none while
/// the order can't be read, each a failure saying so.
async fn usable_sources(s: &AppState) -> (Vec<Arc<Plugin>>, Vec<Failure>) {
    match crate::broker::serving(s, &[], service::ARTWORK, &Types::All, None).await {
        Ok(serving) => (serving.ready, vec![]),
        Err(refused) => (vec![], refused),
    }
}

fn ref_key(source_plugin: &str, media_type: &str, external_ids: &BTreeMap<String, String>) -> RefKey {
    let ids = external_ids.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    (source_plugin.to_owned(), media_type.to_owned(), ids)
}

/// Whether `p` may know an item's art: it offers artwork for the item's
/// media type (a source of other types is never asked), by one of the
/// item's id schemes. One that takes it from a title's files, and names no
/// scheme, isn't asked for a page.
fn source_can_match(p: &Plugin, media_type: &str, external_ids: &BTreeMap<String, String>) -> bool {
    if external_ids.is_empty() || offered(&p.manifest, service::ARTWORK, &Types::one(media_type), None).is_none() {
        return false;
    }
    match p.manifest.artwork_schemes.as_slice() {
        [] => !p.manifest.artwork_from_files,
        schemes => schemes.iter().any(|s| external_ids.contains_key(s)),
    }
}

/// A source's art for a role, as a browser loads it: an absolute or
/// `data:` URL, a path on this origin, or its own image; none for a
/// protocol-relative URL (`//host/...`, or `/\host` as browsers read it),
/// another host passing for a path.
fn resolved_url(source_plugin: &str, raw: &str) -> Option<String> {
    if raw.starts_with("//") || raw.starts_with("/\\") {
        return None;
    }
    Some(
        if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("data:") || raw.starts_with('/')
        {
            raw.to_owned()
        } else {
            proxy_url(source_plugin, parse_image_ref(raw).unwrap_or(raw), None)
        },
    )
}

/// Fills in each item's missing `roles` from the artwork sources, in their
/// order: the cache first, then every source asked at once for what's still
/// missing (a lookup only, so asking more than one does nothing twice), its
/// answers taken in source order, as if each had been asked in turn. The
/// sources that failed, each with why.
async fn resolve(
    s: &AppState,
    who: Who<'_>,
    deadline: Deadline,
    sources: &[Arc<Plugin>],
    items: &[(&str, &BTreeMap<String, String>)],
    roles: &[ArtworkRole],
    resolved: &mut [BTreeMap<ArtworkRole, String>],
) -> Vec<Failure> {
    // The roles a source offers that an item still lacks.
    let wanted = |source: &Plugin, have: &BTreeMap<ArtworkRole, String>| -> bool {
        roles.iter().any(|r| {
            !have.contains_key(r)
                && (source.manifest.artwork_roles.is_empty() || source.manifest.artwork_roles.contains(r))
        })
    };

    // What the cache already holds, in source order.
    let mut uncached: Vec<Vec<(usize, RefKey)>> = vec![vec![]; sources.len()];
    for (sidx, source) in sources.iter().enumerate() {
        for (idx, (media_type, external_ids)) in items.iter().enumerate() {
            if !source_can_match(source, media_type, external_ids) || !wanted(source, &resolved[idx]) {
                continue;
            }
            let key = ref_key(&source.manifest.id, media_type, external_ids);
            match s.artwork_cache.get(&key, source) {
                Some(cached) => {
                    for (role, url) in cached {
                        resolved[idx].entry(role).or_insert(url);
                    }
                }
                None => uncached[sidx].push((idx, key)),
            }
        }
    }

    // Every source is asked at once for what's still missing (each a
    // lookup only: nothing is done twice by asking more than one), and the
    // answers are taken in source order, as if each had been asked in turn.
    let asks = sources.iter().zip(&uncached).map(|(source, pending)| {
        // One lookup per key, so repeated external_ids ask once.
        let mut keys: Vec<RefKey> = vec![];
        let mut asked: HashSet<&RefKey> = HashSet::new();
        let mut lookups: Vec<ArtworkLookup> = vec![];
        for (idx, key) in pending {
            if !wanted(source, &resolved[*idx]) || !asked.insert(key) {
                continue;
            }
            let (media_type, external_ids) = items[*idx];
            keys.push(key.clone());
            lookups.push(ArtworkLookup {
                media_type: media_type.to_owned(),
                external_ids: external_ids.clone(),
                roles: ROLES_TO_RESOLVE.to_vec(),
                ..Default::default()
            });
        }
        async move {
            if keys.is_empty() {
                return Ok::<_, crate::body::CallFailed>(None);
            }
            let req = ArtworkResolveRequest { items: lookups };
            match s.breaker.call::<Vec<ArtworkMatch>, _>(who, source, service::ARTWORK, &req, deadline).await? {
                answers if answers.len() == keys.len() => Ok(Some((keys, answers))),
                answers => Err(format!("answered {} matches for {} items", answers.len(), keys.len()).into()),
            }
        }
    });
    let answered = futures::future::join_all(asks).await;
    let mut failures = vec![];
    for ((source, pending), answer) in sources.iter().zip(uncached).zip(answered) {
        let (keys, answers) = match answer {
            Ok(Some(answer)) => answer,
            Ok(None) => continue,
            Err(e) => {
                let plugin = source.manifest.id.clone();
                tracing::warn!(%plugin, error = %e, "artwork source failed; falling back");
                failures.push(Failure { error: format!("artwork: {}", e.error), ..e.of(plugin) });
                continue;
            }
        };
        let mut by_key: HashMap<RefKey, BTreeMap<ArtworkRole, String>> = HashMap::new();
        let mut errors = vec![];
        for (key, m) in keys.into_iter().zip(answers) {
            if let Some(e) = m.error {
                errors.push(e);
                continue;
            }
            let urls: BTreeMap<ArtworkRole, String> =
                m.roles.into_iter().filter_map(|(r, v)| Some((r, resolved_url(&source.manifest.id, &v)?))).collect();
            s.artwork_cache.put(key.clone(), source, urls.clone());
            by_key.insert(key, urls);
        }
        if !errors.is_empty() {
            let plugin = source.manifest.id.clone();
            tracing::warn!(%plugin, failed = errors.len(), "artwork source failed some items; falling back");
            failures.push(Failure::new(plugin, format!("artwork: {}", errors.join("; "))));
        }
        for (idx, key) in pending {
            if let Some(urls) = by_key.get(&key) {
                for (role, url) in urls {
                    resolved[idx].entry(*role).or_insert_with(|| url.clone());
                }
            }
        }
    }
    failures
}

/// Resolves artwork for a slice of items:
/// 1. Rewrites any `plugin-image:<ref>` to `/api/v1/plugins/{plugin}/images/{ref}`.
/// 2. For items with `external_ids`, asks enabled `service::ARTWORK` sources
///    in admin-configured priority order for the roles each lacks: an
///    item's own art (its image is its cover) goes first, and the first
///    source with art for a role it hasn't fills it.
///
/// The sources that failed, for the view's `failures`.
pub async fn enrich_items(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    items: &mut [FromPlugin<Item>],
) -> Vec<Failure> {
    for entry in items.iter_mut() {
        serve_images(&entry.plugin, &mut entry.item);
    }

    let (sources, refused) = usable_sources(s).await;
    if sources.is_empty() || !items.iter().any(|i| !i.item.external_ids.is_empty()) {
        for entry in items.iter_mut() {
            if let Some(img) = &entry.item.image {
                entry.item.artwork.entry(ArtworkRole::Cover).or_insert_with(|| img.clone());
            }
        }
        return refused;
    }

    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    // Track roles resolved by ordered sources per item index.
    let mut resolved: Vec<BTreeMap<ArtworkRole, String>> = vec![BTreeMap::new(); items.len()];

    let keys: Vec<(&str, &BTreeMap<String, String>)> =
        items.iter().map(|e| (e.item.media_type.as_str(), &e.item.external_ids)).collect();
    let failures = resolve(s, who, deadline, &sources, &keys, ROLES_TO_RESOLVE, &mut resolved).await;

    for (entry, res) in items.iter_mut().zip(resolved) {
        let item = &mut entry.item;
        if let Some(img) = &item.image {
            item.artwork.entry(ArtworkRole::Cover).or_insert_with(|| img.clone());
        }
        for (role, url) in res {
            item.artwork.entry(role).or_insert(url);
        }
        if item.image.is_none() {
            item.image = item.artwork.get(&ArtworkRole::Cover).cloned();
        }
    }
    failures
}

/// Rewrites `plugin-image:` refs and resolves cover artwork for calendar
/// entries without their own; the sources that failed.
pub async fn enrich_calendar(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    entries: &mut [FromPlugin<CalendarEntry>],
) -> Vec<Failure> {
    for entry in entries.iter_mut() {
        entry.item.image = rewrite_image(&entry.plugin, entry.item.image.take());
    }
    let (sources, refused) = usable_sources(s).await;
    if sources.is_empty() || !entries.iter().any(|e| e.item.image.is_none() && !e.item.external_ids.is_empty()) {
        return refused;
    }
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    // One with its own isn't asked about.
    let none = BTreeMap::new();
    let keys: Vec<(&str, &BTreeMap<String, String>)> = entries
        .iter()
        .map(|e| (e.item.media_type.as_str(), if e.item.image.is_some() { &none } else { &e.item.external_ids }))
        .collect();
    let mut resolved = vec![BTreeMap::new(); entries.len()];
    let failures = resolve(s, who, deadline, &sources, &keys, &[ArtworkRole::Cover], &mut resolved).await;
    let covers = resolved.into_iter().map(|mut r| r.remove(&ArtworkRole::Cover));
    for (entry, cover) in entries.iter_mut().zip(covers) {
        if entry.item.image.is_none() {
            entry.item.image = cover;
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> Plugin {
        Plugin {
            url: "http://art".into(),
            manifest: palantarr_sdk::Manifest { id: "art".into(), version: "1".into(), ..Default::default() },
            last_seen: Instant::now(),
            key: String::new(),
            settings: BTreeMap::new(),
            install: None,
        }
    }

    fn key(n: usize) -> RefKey {
        ("art".into(), "film".into(), vec![("id".into(), n.to_string())])
    }

    #[test]
    fn the_cache_keeps_to_its_size() {
        let cache = ArtworkCache::with_capacity(Duration::from_secs(60), 100, Clock::default());
        let p = source();
        for n in 0..1000 {
            cache.put(key(n), &p, BTreeMap::new());
        }
        assert!(cache.len() <= 100, "{}", cache.len());
        // The newest are the ones kept.
        assert!(cache.get(&key(999), &p).is_some());
        assert!(cache.get(&key(0), &p).is_none());
    }

    #[test]
    fn a_protocol_relative_url_is_no_path_on_this_origin() {
        for other_host in ["//evil.example/a.png", "/\\evil.example/a.png"] {
            assert_eq!(resolved_url("art", other_host), None, "{other_host}");
        }
        assert_eq!(resolved_url("art", "/api/v1/x.png").as_deref(), Some("/api/v1/x.png"));
        assert_eq!(resolved_url("art", "https://cdn.example/a.png").as_deref(), Some("https://cdn.example/a.png"));
        assert_eq!(resolved_url("art", "poster/1").as_deref(), Some(proxy_url("art", "poster/1", None).as_str()));
    }

    #[test]
    fn expired_entries_go_first() {
        let cache = ArtworkCache::with_capacity(Duration::from_secs(30), 10, Clock::default());
        let p = source();
        for n in 0..10 {
            cache.put(key(n), &p, BTreeMap::new());
        }
        cache.clock.advance(Duration::from_secs(31));
        cache.put(key(10), &p, BTreeMap::new());
        assert_eq!(cache.len(), 1, "the expired nine-plus went, the new one stayed");
    }
}
