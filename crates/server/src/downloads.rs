//! Permission- and policy-gated client media downloads with streaming
//! STORE-mode `.zip` asset bundles.
//!
//! Core stays completely media-agnostic: plugins declaring [`service::ASSETS`]
//! list an item's downloadable files (`GET /v1/assets/{media_type}/{item_id}`)
//! and stream individual files (`GET /v1/asset/{asset_id}`). The server
//! enforces the user's permissions and active `policy` plugins (fail
//! closed), forwards HTTP `Range` requests for single-file downloads, and
//! streams multi-file `.zip` bundles without buffering the archive in RAM.
//!
//! What a file is asked for ([`Purpose`]) is said by its route, each with
//! its permission: `.../file/` and `.../bundle` take it away
//! (`download_media`), `.../keep/` fetches it for a device's copy
//! (`keep_offline`, see [`crate::offline`]), one that's `keepable` a part at
//! a time (`?part=`), and `.../grant/` opens it in a
//! viewer (either). What the rule sends by the media address
//! ([`crate::media_address`]) is answered with where: a redirect to a grant
//! for that and no more, its permission asked again as it's spent. Whoever has the bytes has them: the routes hold the app
//! to what an admin chose, and aren't copy protection.

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use palantarr_api::{AssetGrantResponse, ItemAssetsView};
use palantarr_sdk::{API_VERSION, AssetParts, AssetsResponse, ItemRef, MediaAsset, service};
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    auth::User,
    broker::Types,
    grants::{AssetGrant, Granted},
    media::{self, Seen, Unchecked, Who},
    media_address::{self, By, ByQuery},
    registry::Plugin,
    users::{Can, Permission, ToDownloadMedia, ToKeepOffline, ToPlay},
};

mod bundle;
pub(crate) mod for_plugins;
mod plugin_file;
mod zip_stream;

pub use bundle::download_bundle;
use plugin_file::{PluginFile, Source};
pub use zip_stream::ZipStream;

/// Where a file grant is spent.
pub(crate) const GRANTS: &str = "/api/v1/asset-grants/";
/// How long a file's bytes may stop arriving before the download fails. A
/// file takes as long as it takes, so long as it keeps coming.
const STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// A file's next chunk, failing if none comes within `STALL_TIMEOUT`.
pub(crate) async fn next_chunk(resp: &mut reqwest::Response) -> Result<Option<Bytes>, String> {
    crate::body::next_chunk(resp, STALL_TIMEOUT).await
}

/// What a file is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Opened in a viewer's frame, by a grant minted for who may.
    Play,
    /// Taken away, as a file.
    Download,
    /// Kept offline by the app on a device.
    Keep,
    /// Read from what a device keeps by a plugin on it, a part at a time:
    /// audited by who hands it over, once a file.
    Part,
    /// Read by a plugin acting for who may play it, a part at a time:
    /// permitted and audited by who hands it over ([`for_plugins`]).
    Read,
}

impl Purpose {
    /// Served for the page to read, not as a file to save.
    pub(crate) fn inline(self) -> bool {
        self == Purpose::Play
    }

    /// What it's audited as.
    pub(crate) fn audited(self) -> &'static str {
        match self {
            Purpose::Play | Purpose::Download | Purpose::Part => "media.download",
            Purpose::Keep => "media.keep",
            Purpose::Read => "media.read",
        }
    }

    /// The permission it takes; playing's is checked before (as its grant
    /// is minted, or by who hands it over).
    pub(crate) fn needs(self) -> Option<Permission> {
        match self {
            Purpose::Play | Purpose::Read => None,
            Purpose::Download | Purpose::Part => Some(Permission::DownloadMedia),
            Purpose::Keep => Some(Permission::KeepOffline),
        }
    }
}

/// Sanitizes an untrusted filename for `Content-Disposition` and ZIP entry names
/// (strips path traversal, control characters, quotes, and Windows-illegal chars).
pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let base = base.trim_start_matches('.');
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\\' | '/' | ':' | '*' | '?' | '<' | '>' | '|' | ';'))
        .take(180)
        .collect();
    // Windows drops a last dot or space, and refuses its device names.
    let trimmed = cleaned.trim_end_matches(['.', ' ']).trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else if palantarr_sdk::file_names::windows_reserved(trimmed) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn dedupe_filename(name: String, counts: &mut HashMap<String, usize>) -> String {
    let lower = name.to_ascii_lowercase();
    let entry = counts.entry(lower).or_insert(0);
    *entry += 1;
    if *entry == 1 {
        return name;
    }
    let n = *entry;
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && ext.len() <= 12
    {
        format!("{stem} ({n}).{ext}")
    } else {
        format!("{name} ({n})")
    }
}

fn encode_path_segments(base: &str, segments: &[&str]) -> Result<String, String> {
    let mut url = reqwest::Url::parse(base).map_err(|e| format!("bad plugin URL: {e}"))?;
    {
        let mut segs = url.path_segments_mut().map_err(|()| "cannot modify plugin URL path".to_owned())?;
        segs.pop_if_empty();
        for s in segments {
            segs.push(s);
        }
    }
    Ok(url.into())
}

/// The live plugin `plugin_id`, serving assets of `media_type`
/// (`broker::serving`: offering them, set up and switched on).
#[allow(clippy::result_large_err)]
async fn assets_plugin(s: &AppState, plugin_id: &str, media_type: &str) -> Result<Arc<Plugin>, Response> {
    if s.registry.find(plugin_id).is_none() {
        return Err(error(StatusCode::NOT_FOUND, format!("no plugin {plugin_id}")));
    }
    let Ok(serving) = crate::broker::serving(s, &[], service::ASSETS, &Types::one(media_type), None).await else {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "the provider order can't be read: see the server log"));
    };
    if let Some((_, why)) = serving.unready.iter().find(|(p, _)| p.manifest.id == plugin_id) {
        return Err(error(StatusCode::CONFLICT, format!("{plugin_id}: {why}")));
    }
    serving.ready.into_iter().find(|p| p.manifest.id == plugin_id).ok_or_else(|| {
        error(StatusCode::NOT_IMPLEMENTED, format!("{plugin_id} has no asset downloads of {media_type}"))
    })
}

/// Enforces active policies (fail-closed) on `item` before its assets,
/// viewer links, or progress are accessed.
#[allow(clippy::result_large_err)]
pub(crate) async fn authorize_item(s: &AppState, user: &User, plugin: &Plugin, item: &ItemRef) -> Result<(), Response> {
    let (plugin_id, media_type, item_id) = (&plugin.manifest.id, &item.media_type, &item.item_id);
    match media::may_see(s, user, plugin, item).await {
        Ok(Seen { missing: true, .. }) => {
            Err(error(StatusCode::NOT_FOUND, format!("no {media_type} {item_id} in {plugin_id}")))
        }
        Ok(Seen { allowed: true, .. }) => Ok(()),
        Ok(_) => Err(error(StatusCode::FORBIDDEN, "item is hidden by policy")),
        Err(Unchecked::Policy(f)) => {
            Err(error(StatusCode::FORBIDDEN, format!("policy unavailable ({}): {}", f.plugin, f.error)))
        }
        Err(why) => Err(error(StatusCode::BAD_GATEWAY, why.to_string())),
    }
}

#[allow(clippy::result_large_err)]
async fn fetch_assets(
    s: &AppState,
    user: &User,
    plugin: &Plugin,
    media_type: &str,
    item_id: &str,
) -> Result<Vec<MediaAsset>, Response> {
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let url = match encode_path_segments(&plugin.url, &[API_VERSION, "assets", media_type, item_id]) {
        Ok(u) => u,
        Err(e) => return Err(error(StatusCode::BAD_GATEWAY, e)),
    };
    let resp = match who.request_to(reqwest::Method::GET, plugin, &url).send().await {
        Ok(r) => r,
        Err(e) => return Err(error(StatusCode::BAD_GATEWAY, format!("{}: {e}", plugin.manifest.id))),
    };
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(error(StatusCode::NOT_FOUND, format!("no assets for {media_type} {item_id}")));
    }
    if !resp.status().is_success() {
        let why = crate::body::refusal(resp).await;
        return Err(error(StatusCode::BAD_GATEWAY, format!("{}: {why}", plugin.manifest.id)));
    }
    match crate::body::json::<AssetsResponse>(resp, crate::body::PLUGIN_ANSWER_MAX).await {
        Ok(a) => Ok(a.assets),
        Err(e) => Err(error(StatusCode::BAD_GATEWAY, format!("{} bad assets response: {e}", plugin.manifest.id))),
    }
}

/// The item's plugin and assets, when the user may download them: checked
/// and listed at once, and kept briefly (see `MediaCache::downloadable`),
/// so a player's ranges of one file don't each ask again.
#[allow(clippy::result_large_err)]
async fn authorized_assets(
    s: &AppState,
    user: &User,
    plugin_id: &str,
    media_type: &str,
    item_id: &str,
) -> Result<(Arc<Plugin>, Vec<MediaAsset>), Response> {
    let plugin = assets_plugin(s, plugin_id, media_type).await?;
    let item = ItemRef { media_type: media_type.to_owned(), item_id: item_id.to_owned(), ..Default::default() };
    let policies = crate::policy::Policies::in_force(s).await.on;
    if let Some(assets) = s.media_cache.downloadable(user, &plugin, &item, &policies) {
        return Ok((plugin, assets));
    }
    let assets = checked_assets(s, user, &plugin, &item).await?;
    s.media_cache.keep_downloadable(user, &plugin, &item, &policies, assets.clone());
    Ok((plugin, assets))
}

/// `plugin`'s assets of `item` as they are now, when the user may have them.
#[allow(clippy::result_large_err)]
async fn checked_assets(
    s: &AppState,
    user: &User,
    plugin: &Plugin,
    item: &ItemRef,
) -> Result<Vec<MediaAsset>, Response> {
    let (allowed, assets) = tokio::join!(
        authorize_item(s, user, plugin, item),
        fetch_assets(s, user, plugin, &item.media_type, &item.item_id)
    );
    allowed?;
    assets
}

/// The item's assets, when the user may download them: kept on this
/// device (see [`crate::offline`]), else its plugin's (see [`authorized_assets`]).
#[allow(clippy::result_large_err)]
async fn listed_assets(
    s: &AppState,
    user: &User,
    plugin_id: &str,
    media_type: &str,
    item_id: &str,
) -> Result<Vec<MediaAsset>, Response> {
    match crate::offline::kept_assets(s, plugin_id, media_type, item_id) {
        Some(kept) => Ok(kept),
        None => authorized_assets(s, user, plugin_id, media_type, item_id).await.map(|(_, assets)| assets),
    }
}

/// An item: its plugin, media type and id.
type ItemPath = Path<(String, String, String)>;
/// One of its files, by the asset's id.
type AssetPath = Path<(String, String, String, String)>;

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/assets`: the
/// item's files, to play or download.
pub async fn list_assets(Can(user, _): Can<ToPlay>, State(s): State<AppState>, item: ItemPath) -> Response {
    assets_answer(&s, &user, item, |all| all).await
}

/// The same on the public media API, whose files are only downloads.
pub async fn list_to_download(
    Can(user, _): Can<ToDownloadMedia>,
    State(s): State<AppState>,
    item: ItemPath,
) -> Response {
    assets_answer(&s, &user, item, files).await
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/keep`: the item's
/// files, for a device to keep offline: as they are now, never as listed
/// a moment ago, since the device tells by them whether its copy is current.
pub async fn list_to_keep(
    Can(user, _): Can<ToKeepOffline>,
    State(s): State<AppState>,
    Path((plugin_id, media_type, item_id)): ItemPath,
) -> Response {
    let assets = match crate::offline::kept_assets(&s, &plugin_id, &media_type, &item_id) {
        Some(kept) => Ok(kept),
        None => match assets_plugin(&s, &plugin_id, &media_type).await {
            Ok(plugin) => {
                let item = ItemRef { media_type: media_type.clone(), item_id: item_id.clone(), ..Default::default() };
                checked_assets(&s, &user, &plugin, &item).await
            }
            Err(r) => Err(r),
        },
    };
    match assets {
        Ok(assets) => {
            let assets = assets.into_iter().filter(|a| a.converts.is_none() || a.keepable).collect();
            Json(ItemAssetsView { plugin: plugin_id, media_type, item_id, assets }).into_response()
        }
        Err(r) => r,
    }
}

async fn assets_answer(
    s: &AppState,
    user: &User,
    Path((plugin_id, media_type, item_id)): ItemPath,
    of: fn(Vec<MediaAsset>) -> Vec<MediaAsset>,
) -> Response {
    let assets = match listed_assets(s, user, &plugin_id, &media_type, &item_id).await {
        Ok(found) => of(found),
        Err(r) => return r,
    };
    Json(ItemAssetsView { plugin: plugin_id, media_type, item_id, assets }).into_response()
}

/// `POST /api/v1/downloads/{plugin}/{media_type}/{item_id}/grant/{*asset_id}`:
/// mints a short-lived, single-asset grant URL for a viewer, for who may
/// download or keep offline, after fail-closed `policy` checks: whole, on
/// the media address, when that's what the file comes by.
pub async fn mint_asset_grant(
    Can(user, _): Can<ToPlay>,
    State(s): State<AppState>,
    Path((plugin_id, media_type, item_id, asset_id)): AssetPath,
    Query(ByQuery { by }): Query<ByQuery>,
) -> Response {
    let assets = match listed_assets(&s, &user, &plugin_id, &media_type, &item_id).await {
        Ok(found) => found,
        Err(r) => return r,
    };
    let Some(asset) = assets.iter().find(|a| a.id == asset_id) else {
        return error(StatusCode::NOT_FOUND, format!("no asset {asset_id} for {media_type} {item_id}"));
    };
    if asset.converts.is_some() {
        // Its parts are many: said once, here.
        let what = format!("{plugin_id}:{media_type}:{item_id}:{asset_id}");
        crate::telemetry::audit(&user.id, Purpose::Play.audited(), "asset", &what, "converted");
    }
    let address = match media_address::for_file(&s, &media_type, size_of(asset), by).await {
        Ok(address) => address,
        Err(r) => return r,
    };
    let what = Granted::View(asset_id);
    Json(granted(&s, address, AssetGrant { user, plugin: plugin_id, media_type, item_id, what })).into_response()
}

/// `asset`'s size, if it has one: one converted as it plays has none.
fn size_of(asset: &MediaAsset) -> Option<u64> {
    asset.size_bytes.filter(|_| asset.converts.is_none())
}

/// `grant`, minted: its URL, on `address` when there's one.
fn granted(s: &AppState, address: Option<String>, grant: AssetGrant) -> AssetGrantResponse {
    let expires_in = grant.what.lasts().as_secs();
    let token = s.grants.issue_asset(grant);
    AssetGrantResponse { url: format!("{}{GRANTS}{token}", address.unwrap_or_default()), expires_in }
}

/// Where else what `grant` is for comes by, when it isn't this answer:
/// asked for so (`by`), or as the rule has it for its `size`. A redirect,
/// so whoever follows one needs to know nothing of it.
#[allow(clippy::result_large_err)]
async fn sent_on(s: &AppState, size: Option<u64>, by: By, grant: AssetGrant) -> Result<Option<Response>, Response> {
    let address = media_address::for_file(s, &grant.media_type, size, by).await?;
    if by == By::Grant {
        return Ok(Some(Json(granted(s, address, grant)).into_response()));
    }
    let Some(address) = address else { return Ok(None) };
    let to = granted(s, Some(address), grant).url;
    let headers = [(header::LOCATION, to), (header::CACHE_CONTROL, "no-store".into())];
    Ok(Some((StatusCode::TEMPORARY_REDIRECT, headers).into_response()))
}

/// The routes that need no login: a grant is the permission.
pub fn grant_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/asset-grants/{token}", get(download_by_grant).options(grant_preflight))
        .route("/api/v1/asset-grants/{token}/{*part}", get(download_part_by_grant).options(grant_preflight))
}

/// `OPTIONS /api/v1/asset-grants/{token}`: CORS preflight for Range requests
/// from sandboxed viewer frames (whose opaque `null` origin triggers preflight
/// whenever a `Range` header is sent).
async fn grant_preflight() -> Response {
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"))
        .header(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, HEAD, OPTIONS"))
        .header(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Range"))
        .header(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"))
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/asset-grants/{token}`: what a short-lived grant is for,
/// without the login: a viewer's file, or one to take away.
async fn download_by_grant(State(s): State<AppState>, Path(token): Path<String>, headers: HeaderMap) -> Response {
    by_grant(&s, &token, None, &headers).await
}

/// `GET /api/v1/asset-grants/{token}/{*part}`: the same, one part of an
/// asset converted as it plays ([`MediaAsset::converts`]).
async fn download_part_by_grant(
    State(s): State<AppState>,
    Path((token, part)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    by_grant(&s, &token, Some(&part), &headers).await
}

async fn by_grant(s: &AppState, token: &str, part: Option<&str>, headers: &HeaderMap) -> Response {
    let mut resp = match s.grants.check_asset(token) {
        Some(grant) => spent(s, grant, part, headers).await,
        None => error(StatusCode::NOT_FOUND, "unknown or expired asset grant"),
    };
    // Sandboxed viewer frames have an opaque `null` origin; ensure even error
    // responses carry ACAO so the viewer sees the real HTTP status/error body
    // instead of a browser-masked "Failed to fetch".
    resp.headers_mut().entry(header::ACCESS_CONTROL_ALLOW_ORIGIN).or_insert(HeaderValue::from_static("*"));
    // A page on another origin reads a file's name from it.
    resp.headers_mut().entry(header::ACCESS_CONTROL_EXPOSE_HEADERS).or_insert(HeaderValue::from_static(
        "Content-Disposition, Content-Length, Content-Range, Accept-Ranges, Content-Type",
    ));
    resp
}

/// What `grant` is for, or the `part` of it asked for under its address.
/// One to take files away is held to its user's permission as it is now.
async fn spent(s: &AppState, grant: AssetGrant, part: Option<&str>, headers: &HeaderMap) -> Response {
    let AssetGrant { user, plugin, media_type, item_id, what } = grant;
    let (asset_id, part, purpose) = match &what {
        Granted::View(asset_id) => (asset_id.clone(), part, Purpose::Play),
        _ if part.is_some() => return error(StatusCode::NOT_FOUND, "this grant is for one file, which has no parts"),
        Granted::File(asset_id) => (asset_id.clone(), None, Purpose::Download),
        Granted::Keep { asset_id, part } => (asset_id.clone(), part.as_deref(), Purpose::Keep),
        Granted::Bundle { .. } => (String::new(), None, Purpose::Download),
    };
    if let Some(needed) = purpose.needs()
        && !crate::users::known(s, &user.id).await.is_some_and(|now| now.can(needed))
    {
        return error(StatusCode::FORBIDDEN, format!("your group may not do this ({})", needed.name()));
    }
    if let Granted::Bundle { roles } = &what {
        return bundle::bundled(s, user, Path((plugin, media_type, item_id)), roles.as_deref(), None).await;
    }
    let asked = Asked { part, headers, purpose, by: None };
    stream_asset(s, &user, Path((plugin, media_type, item_id, asset_id)), asked).await
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}`
pub async fn download_file(
    Can(user, _): Can<ToDownloadMedia>,
    State(s): State<AppState>,
    asset: AssetPath,
    Query(ByQuery { by }): Query<ByQuery>,
    headers: HeaderMap,
) -> Response {
    let asked = Asked { part: None, headers: &headers, purpose: Purpose::Download, by: Some(by) };
    stream_asset(&s, &user, asset, asked).await
}

/// Which part of one converted as it plays is asked for.
#[derive(Deserialize)]
pub struct PartQuery {
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    by: By,
}

/// `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/keep/{*asset_id}`:
/// a file, or a part of one that's `keepable`, for a device to keep offline.
pub async fn keep_file(
    Can(user, _): Can<ToKeepOffline>,
    State(s): State<AppState>,
    asset: AssetPath,
    Query(q): Query<PartQuery>,
    headers: HeaderMap,
) -> Response {
    let asked = Asked { part: q.part.as_deref(), headers: &headers, purpose: Purpose::Keep, by: Some(q.by) };
    stream_asset(&s, &user, asset, asked).await
}

/// A file's answer, `status` and its type: `inline`, as a viewer's frame
/// reads it (on the app's origin, so sandboxed), else as an attachment
/// named `safe_name`.
pub(crate) fn file_answer(
    status: StatusCode,
    content_type: &str,
    safe_name: &str,
    inline: bool,
) -> axum::http::response::Builder {
    let builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if inline {
        builder
            .header(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"))
            // Served on the app's origin with its own type: opened directly, a
            // page or an SVG runs sandboxed, with no script and no requests.
            .header(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"))
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"))
            .header(
                header::ACCESS_CONTROL_EXPOSE_HEADERS,
                HeaderValue::from_static("Content-Length, Content-Range, Accept-Ranges, Content-Type"),
            )
    } else {
        builder.header(header::CONTENT_DISPOSITION, palantarr_sdk::plugin::attachment_disposition(safe_name))
    }
}

/// Why `asset` isn't served so: only one converted as it plays has parts
/// (an id under a file's may be another file's), and it's only to play, or
/// to keep, part by part, if it's `keepable`.
pub(crate) fn misused(asset: &MediaAsset, part: Option<&str>, purpose: Purpose) -> Option<Response> {
    match (&asset.converts, part) {
        (None, Some(part)) => Some(error(StatusCode::NOT_FOUND, format!("{} has no part {part}", asset.id))),
        (Some(_), Some(_)) if purpose == Purpose::Keep && asset.keepable => None,
        (Some(_), _) if purpose != Purpose::Play => {
            Some(error(StatusCode::CONFLICT, format!("{} is converted as it plays: only to play", asset.id)))
        }
        _ => None,
    }
}

/// `assets` without what's only to play: the files, to take away.
fn files(mut assets: Vec<MediaAsset>) -> Vec<MediaAsset> {
    assets.retain(|a| a.converts.is_none());
    assets
}

/// How a file is asked for.
#[derive(Clone, Copy)]
struct Asked<'a> {
    part: Option<&'a str>,
    headers: &'a HeaderMap,
    purpose: Purpose,
    /// By the app's address, which may send it on to the other; none, here
    /// and nowhere else (a grant spent, a plugin's read).
    by: Option<By>,
}

async fn stream_asset(
    s: &AppState,
    user: &User,
    Path((plugin_id, media_type, item_id, asset_id)): AssetPath,
    Asked { part, headers, purpose, by }: Asked<'_>,
) -> Response {
    let item = (plugin_id.as_str(), media_type.as_str(), item_id.as_str());
    if let Some(kept) = crate::offline::kept_file(s, user, item, (&asset_id, part), headers, purpose).await {
        return kept;
    }
    let (plugin, assets) = match authorized_assets(s, user, &plugin_id, &media_type, &item_id).await {
        Ok(found) => found,
        Err(r) => return r,
    };
    let Some(meta) = assets.into_iter().find(|a| a.id == asset_id) else {
        return error(StatusCode::NOT_FOUND, format!("no asset {asset_id} for {media_type} {item_id}"));
    };
    if let Some(refused) = misused(&meta, part, purpose) {
        return refused;
    }
    if let Some(by) = by {
        let what = match purpose {
            Purpose::Keep => Granted::Keep { asset_id: asset_id.clone(), part: part.map(str::to_owned) },
            _ => Granted::File(asset_id.clone()),
        };
        let (plugin, media_type, item_id) = (plugin_id.clone(), media_type.clone(), item_id.clone());
        let grant = AssetGrant { user: user.clone(), plugin, media_type, item_id, what };
        match sent_on(s, size_of(&meta), by, grant).await {
            Ok(Some(answer)) | Err(answer) => return answer,
            Ok(None) => {}
        }
    }

    let source = Source {
        http: s.registry.http().clone(),
        grants: s.grants.clone(),
        user: user.clone(),
        plugin,
        asset_id: part.map_or_else(|| asset_id.clone(), |part| format!("{asset_id}/{part}")),
    };
    let file = match PluginFile::open(source, headers.get(header::RANGE)).await {
        Ok(f) => f,
        Err(e) => return error(StatusCode::BAD_GATEWAY, format!("{plugin_id}: {e}")),
    };
    let (status, said) = (file.status(), file.headers());
    if status == StatusCode::NOT_FOUND {
        return error(StatusCode::NOT_FOUND, format!("asset {asset_id} not found upstream"));
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        let mut builder = Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE);
        if let Some(cr) = said.get(header::CONTENT_RANGE) {
            builder = builder.header(header::CONTENT_RANGE, cr);
        }
        return builder.body(Body::empty()).unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
    }
    if !status.is_success() {
        return error(StatusCode::BAD_GATEWAY, format!("{plugin_id}: {}", file.refusal().await));
    }

    let safe_name = sanitize_filename(&meta.filename, "download.bin");
    let content_type =
        said.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map_or(meta.content_type, str::to_owned);

    if let (Purpose::Read, StatusCode::OK, Some(asked)) = (purpose, status, headers.get(header::RANGE)) {
        return for_plugins::part_of(file, asked.to_str().unwrap_or_default(), &content_type, &safe_name).await;
    }
    let mut builder = file_answer(status, &content_type, &safe_name, purpose.inline());
    for name in [header::CONTENT_RANGE, header::CONTENT_LENGTH, header::ETAG] {
        if let Some(value) = said.get(&name) {
            builder = builder.header(name, value);
        }
    }

    // One kept in parts is said once, as they're listed.
    if part.is_none_or(|p| purpose == Purpose::Keep && p == AssetParts::NAME) && purpose != Purpose::Read {
        crate::telemetry::audit(
            &user.id,
            purpose.audited(),
            "asset",
            &format!("{plugin_id}:{media_type}:{item_id}:{asset_id}"),
            &format!("filename={safe_name} status={}", status.as_u16()),
        );
    }

    builder
        .body(Body::from_stream(crate::body::taken(file.into_stream())))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_a_system_reserves_is_never_given() {
        assert_eq!(sanitize_filename("nul.mkv", "x"), "_nul.mkv");
        assert_eq!(sanitize_filename("CON", "x"), "_CON");
        assert_eq!(sanitize_filename("Com1.txt", "x"), "_Com1.txt");
        assert_eq!(sanitize_filename("film.mkv. ", "x"), "film.mkv");
        assert_eq!(sanitize_filename("console.mkv", "x"), "console.mkv");
    }

    #[test]
    fn sanitize_and_dedupe_strip_traversal_and_resolve_collisions() {
        assert_eq!(sanitize_filename("../../etc/passwd", "x"), "passwd");
        assert_eq!(sanitize_filename("..hidden:file*.mkv", "x"), "hiddenfile.mkv");
        assert_eq!(sanitize_filename("", "fallback.bin"), "fallback.bin");

        let mut seen = HashMap::new();
        assert_eq!(dedupe_filename("cover.jpg".into(), &mut seen), "cover.jpg");
        assert_eq!(dedupe_filename("Cover.jpg".into(), &mut seen), "Cover (2).jpg");
        assert_eq!(dedupe_filename("cover.jpg".into(), &mut seen), "cover (3).jpg");
    }
}
