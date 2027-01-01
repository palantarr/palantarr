//! The shared [`Plugin`] trait, [`PluginError`] and [`UiFile`], used by both
//! the native HTTP runtime (`plugin` feature) and the WebAssembly `wasi:http`
//! runtime (`wasm` feature).

use async_trait::async_trait;
use serde_json::Value;

use crate::{
    AppRequest, ArtworkMatch, ArtworkResolveRequest, AssetsResponse, CalendarEntry, CalendarQuery, CheckOutcome,
    FillContext, FillData, ImageSize, IndexerSearchRequest, IndexerSearchResponse, Item, ItemRef, ItemStatus,
    JobOutcome, LibraryQuery, Manifest, PluginEvent, RequestOutcome, SearchQuery, SearchResult,
};

#[cfg(feature = "plugin")]
pub use crate::asset_source::AssetStream;
pub use crate::asset_source::{AssetBytes, AssetSource};

/// Who the server called the plugin for: the user, and the grant that lets
/// the plugin act for them on the server's plugin API (see `Host`).
#[derive(Clone, PartialEq, Eq)]
pub struct Caller {
    /// The user's id (their email, or `default` on a server with no login).
    pub user: String,
    pub name: String,
    /// Their group id (see `USER_GROUP_HEADER`).
    pub group: String,
    /// What they may do (see `USER_PERMISSIONS_HEADER`).
    pub permissions: Vec<String>,
    pub(crate) grant: String,
}

impl Caller {
    /// Whether they have `permission`.
    pub fn may(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

// The grant lets whoever has it act for the user: printed, it's only said to be there.
impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller")
            .field("user", &self.user)
            .field("name", &self.name)
            .field("group", &self.group)
            .field("permissions", &self.permissions)
            .field("grant", &"<set>")
            .finish()
    }
}

/// Who the call being answered is for, if they have `permission`: a call
/// for no one is refused too.
pub fn require(permission: &str) -> Result<Caller, PluginError> {
    crate::runtime::caller()
        .filter(|c| c.may(permission))
        .ok_or_else(|| PluginError::Forbidden(format!("needs the {permission} permission")))
}

/// Of `items`, those the user the call is for may see by the server's
/// policies (age limits, hidden media types), each described by
/// `policy_item`: for a plugin's own lists of titles that don't come
/// through the merged views. If the policies can't answer, none. With no
/// caller (a unit test, a job) there's no one to ask for: all of them.
pub async fn visible<T>(items: Vec<T>, policy_item: impl Fn(&T) -> crate::PolicyItem) -> Vec<T> {
    let Some(host) = crate::runtime::host().filter(|_| crate::runtime::caller().is_some()) else {
        return items;
    };
    let asked: Vec<crate::PolicyItem> = items.iter().map(policy_item).collect();
    match host.policy_check(&asked).await {
        Ok(allowed) if allowed.len() == items.len() => {
            items.into_iter().zip(allowed).filter_map(|(item, ok)| ok.then_some(item)).collect()
        }
        _ => vec![],
    }
}

/// Why a capability call failed.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    /// The plugin doesn't implement it (and shouldn't list it).
    #[error("not supported by this plugin")]
    Unsupported,
    /// Whatever the plugin talks to failed.
    #[error("upstream: {0}")]
    Upstream(String),
    /// Whatever the plugin talks to failed, and how, in terms anyone asking
    /// can act on: it refused the plugin's credentials, limited it, or took
    /// too long ([`PluginError::refused`], [`PluginError::limited`],
    /// [`PluginError::timed_out`]). Answered with `why` in its body.
    #[error("upstream: {error}")]
    Failed { error: String, why: crate::Why },
    /// The caller asked for something that isn't there or can't be.
    #[error("{0}")]
    BadRequest(String),
    /// The user may not do it (see `Caller::permissions`).
    #[error("{0}")]
    Forbidden(String),
    /// The plugin isn't approved for `permission` (an acting permission,
    /// `acts-with.<name>`, or a capability it needs): an admin approves it on
    /// the Plugins page. Answered as 403 naming it, so the app can offer to.
    #[error("{message}")]
    PermissionDenied { permission: String, message: String },
}

impl PluginError {
    /// The HTTP status a plugin answers it with.
    pub fn status(&self) -> u16 {
        match self {
            PluginError::Unsupported => 501,
            PluginError::Upstream(_) => 502,
            PluginError::Failed { why, .. } => match why.kind {
                crate::FailureKind::Limited => 503,
                crate::FailureKind::TimedOut => 504,
                _ => 502,
            },
            PluginError::BadRequest(_) => 422,
            PluginError::Forbidden(_) | PluginError::PermissionDenied { .. } => 403,
        }
    }
}

impl crate::Resolved {
    /// A text setting the plugin can't work without; which, if it's unset.
    pub fn need(&self, id: &str) -> Result<&str, PluginError> {
        self.text(id).ok_or_else(|| unset(id))
    }

    /// A URL setting the plugin can't work without (see [`Self::url`]).
    pub fn need_url(&self, id: &str) -> Result<&str, PluginError> {
        self.url(id).ok_or_else(|| unset(id))
    }

    /// The upstream at `url`, signed in with the `credential` setting, both
    /// needed, and `publicUrl` if set.
    pub fn upstream(&self, credential: &str) -> Result<Upstream, PluginError> {
        Ok(Upstream {
            url: self.need_url("url")?.to_owned(),
            key: self.need(credential)?.to_owned(),
            public_url: self.url("publicUrl").map(str::to_owned),
        })
    }
}

/// An upstream as most integrations reach it (see
/// [`crate::Resolved::upstream`]).
#[derive(Clone)]
pub struct Upstream {
    pub url: String,
    /// Its API key or token.
    pub key: String,
    /// Where a browser reaches it, for links (images go through `/v1/images`).
    pub public_url: Option<String>,
}

// It holds a secret: printed, it never shows it.
impl std::fmt::Debug for Upstream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upstream").field("url", &self.url).field("public_url", &self.public_url).finish()
    }
}

fn unset(id: &str) -> PluginError {
    PluginError::Upstream(format!("{id} isn't set"))
}

impl PluginError {
    /// Whatever the plugin talks to failed, as it said: for `map_err`.
    pub fn upstream(e: impl std::fmt::Display) -> Self {
        PluginError::Upstream(e.to_string())
    }

    /// Whatever the plugin talks to refused its credentials (`error`):
    /// an admin sets working ones.
    pub fn refused(error: impl Into<String>) -> Self {
        PluginError::Failed { error: error.into(), why: crate::Why::refused() }
    }

    /// Whatever the plugin talks to is limiting its requests (`error`):
    /// ask again after `retry_after`, if it said.
    pub fn limited(error: impl Into<String>, retry_after: Option<chrono::DateTime<chrono::Utc>>) -> Self {
        PluginError::Failed { error: error.into(), why: crate::Why::limited(retry_after) }
    }

    /// Whatever the plugin talks to took too long (`error`).
    pub fn timed_out(error: impl Into<String>) -> Self {
        PluginError::Failed { error: error.into(), why: crate::Why::timed_out() }
    }

    /// Why it failed, as a failure passes it on: unanswered, unless it
    /// said.
    pub fn why(&self) -> crate::Why {
        match self {
            PluginError::Failed { why, .. } => why.clone(),
            _ => crate::Why::default(),
        }
    }

    /// The permission refused, if that's why it failed.
    pub fn permission(&self) -> Option<&str> {
        match self {
            PluginError::PermissionDenied { permission, .. } => Some(permission),
            _ => None,
        }
    }

    /// Its answer's body.
    pub fn body(&self) -> crate::ErrorBody {
        crate::ErrorBody { error: self.to_string(), permission: self.permission().map(str::to_owned), why: self.why() }
    }
}

impl CheckOutcome {
    /// Runs `check` with the plugin's settings; settings it can't read are
    /// the check's failure, not an error.
    pub async fn configured<C>(
        config: Result<C, PluginError>,
        check: impl AsyncFnOnce(&C) -> CheckOutcome,
    ) -> Result<CheckOutcome, PluginError> {
        Ok(match config {
            Ok(c) => check(&c).await,
            Err(e) => CheckOutcome::failed(e.to_string()),
        })
    }

    /// The check `id` of a plugin whose one check is `only`:
    /// [`Self::configured`], or a bad request for another id.
    pub async fn only<C>(
        only: &str,
        id: &str,
        config: Result<C, PluginError>,
        check: impl AsyncFnOnce(&C) -> CheckOutcome,
    ) -> Result<CheckOutcome, PluginError> {
        if id != only {
            return Err(PluginError::BadRequest(format!("no check {id}")));
        }
        Self::configured(config, check).await
    }
}

/// Where a plugin's image keeps its own WebAssembly module, if it's one for
/// devices.
pub const MODULE_FILE: &str = "/usr/share/palantarr/module.wasm";

/// A file of a plugin's UI or documentation: its type and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFile {
    /// e.g. `text/javascript` or `text/markdown`.
    pub content_type: &'static str,
    pub body: std::borrow::Cow<'static, [u8]>,
    /// Its tag when known ahead ([`UiFile::file`]); else of its bytes.
    pub tag: Option<String>,
}

impl UiFile {
    /// An ES module, e.g. from `include_str!`.
    pub const fn module(source: &'static str) -> Self {
        UiFile { content_type: "text/javascript", body: std::borrow::Cow::Borrowed(source.as_bytes()), tag: None }
    }

    /// A markdown document, e.g. from `include_str!`.
    pub const fn markdown(source: &'static str) -> Self {
        UiFile { content_type: "text/markdown", body: std::borrow::Cow::Borrowed(source.as_bytes()), tag: None }
    }

    /// A CSS stylesheet, e.g. for a `shell.theme` fill.
    pub const fn css(source: &'static str) -> Self {
        UiFile {
            content_type: "text/css; charset=utf-8",
            body: std::borrow::Cow::Borrowed(source.as_bytes()),
            tag: None,
        }
    }

    /// A file on disk (e.g. static assets in a plugin's image), its tag
    /// worked out once for each version of it (its size and time).
    pub fn file(path: &std::path::Path, content_type: &'static str) -> std::io::Result<Self> {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        type Version = (u64, Option<std::time::SystemTime>);
        static TAGS: OnceLock<Mutex<HashMap<std::path::PathBuf, (Version, String)>>> = OnceLock::new();
        let body = std::fs::read(path)?;
        let meta = std::fs::metadata(path)?;
        let version = (meta.len(), meta.modified().ok());
        let tags = TAGS.get_or_init(Default::default);
        let known =
            tags.lock().ok().and_then(|t| t.get(path).filter(|(v, _)| *v == version).map(|(_, tag)| tag.clone()));
        let tag = known.unwrap_or_else(|| {
            let tag = crate::http::tag_of(&body);
            if let Ok(mut t) = tags.lock() {
                t.insert(path.to_owned(), (version, tag.clone()));
            }
            tag
        });
        Ok(UiFile { content_type, body: std::borrow::Cow::Owned(body), tag: Some(tag) })
    }

    /// Its tag (`ETag`), of its bytes: worked out once for static files.
    pub fn etag(&self) -> String {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        if let Some(tag) = &self.tag {
            return tag.clone();
        }
        match &self.body {
            std::borrow::Cow::Borrowed(slice) => {
                static TAGS: OnceLock<Mutex<HashMap<(usize, usize), String>>> = OnceLock::new();
                let at = (slice.as_ptr() as usize, slice.len());
                let tags = TAGS.get_or_init(Default::default);
                if let Some(tag) = tags.lock().ok().and_then(|t| t.get(&at).cloned()) {
                    return tag;
                }
                let tag = crate::http::tag_of(slice);
                if let Ok(mut t) = tags.lock() {
                    t.insert(at, tag.clone());
                }
                tag
            }
            std::borrow::Cow::Owned(vec) => crate::http::tag_of(vec),
        }
    }

    /// Whether a caller that kept a copy, tagged as `if_none_match` says,
    /// has this one.
    pub fn kept_by(&self, if_none_match: Option<&str>) -> bool {
        if_none_match.is_some_and(|kept| crate::http::etag_matches(kept, &self.etag()))
    }
}

/// `plugin`'s UI file `path`, had or made, for a caller that kept one tagged
/// `if_none_match`: that one itself isn't made, and comes with its tag alone.
pub(crate) async fn ui_file_for<P: Plugin>(
    plugin: &P,
    path: &str,
    if_none_match: Option<&str>,
) -> Result<Option<UiFile>, PluginError> {
    if let Some(had) = plugin.ui_file(path) {
        return Ok(Some(had));
    }
    if if_none_match.is_some()
        && let Some(tag) = plugin.made_ui_file_tag(path).await?
    {
        let known = UiFile { tag: Some(tag), ..UiFile::module("") };
        if known.kept_by(if_none_match) {
            return Ok(Some(known));
        }
    }
    plugin.made_ui_file(path).await
}

/// A raster image streamed by a plugin (`GET /v1/images/{ref}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageResponse {
    pub content_type: String,
    pub body: Vec<u8>,
    pub cache_control: Option<String>,
    pub etag: Option<String>,
}

impl ImageResponse {
    pub fn new(content_type: impl Into<String>, body: Vec<u8>) -> Self {
        ImageResponse { content_type: content_type.into(), body, cache_control: None, etag: None }
    }

    /// An upstream's answer to an image, passed on: none for a 404, an
    /// error for another failure; its content type (`fallback` when it
    /// gives none), `Cache-Control` and `ETag` kept.
    pub fn passed_on(resp: crate::http::Response, fallback: &str) -> Result<Option<Self>, PluginError> {
        if resp.status() == 404 {
            return Ok(None);
        }
        let resp = resp.error_for_status().map_err(PluginError::upstream)?;
        let header = |name: &str| resp.header(name).filter(|v| !v.is_empty()).map(str::to_owned);
        let content_type = header("content-type").unwrap_or_else(|| fallback.to_owned());
        let (cache_control, etag) = (header("cache-control"), header("etag"));
        Ok(Some(ImageResponse { content_type, body: resp.into_bytes(), cache_control, etag }))
    }
}

/// The `Content-Disposition` that offers an asset as a download named
/// `raw` (its last path segment, cleaned), with an ASCII fallback beside the
/// UTF-8 name when it needs one; none when nothing of the name is left.
pub(crate) fn content_disposition_attachment(raw: &str) -> Option<String> {
    let clean: String = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\\' | ';'))
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return None;
    }
    Some(attachment_disposition(clean))
}

/// `v`'s `key`, a string, trimmed: none when it's missing or blank.
pub fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// `v`'s `key`, as [`text`] reads it: a bad request saying `what` is
/// required when it's missing or blank.
pub fn required_text<'a>(v: &'a Value, key: &str, what: &str) -> Result<&'a str, PluginError> {
    text(v, key).ok_or_else(|| PluginError::BadRequest(format!("{what} is required")))
}

/// The `Content-Disposition` that offers a download named `name` (already
/// safe as a file name): only ASCII header bytes, with the UTF-8 name beside
/// an ASCII fallback (`filename*=UTF-8''...`) when it needs one.
pub fn attachment_disposition(name: &str) -> String {
    if name.is_ascii() {
        return format!("attachment; filename=\"{name}\"");
    }
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' }).collect();
    let ascii = ascii.trim();
    let ascii = if ascii.is_empty() || ascii.chars().all(|c| c == '_' || c == '.') { "download" } else { ascii };
    let mut encoded = String::with_capacity(name.len() * 3);
    for b in name.as_bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~')
        {
            encoded.push(*b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// An asset id's parts (`cover:42`), each plain (letters, digits, `-`
/// and `_`), so none can reach past the path it's put in.
pub fn asset_parts(asset_id: &str) -> Result<Vec<&str>, PluginError> {
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    let parts: Vec<&str> = asset_id.split(':').collect();
    if parts.iter().all(|p| plain(p)) {
        Ok(parts)
    } else {
        Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}")))
    }
}

/// The id this plugin runs as: `declared` (its manifest's), or the one a
/// copy was given (`PALANTARR_PLUGIN_ID`), so a call addressed to a copy by
/// its id is recognised as its own.
pub fn instance_id(declared: &str) -> String {
    instance_id_from(std::env::var("PALANTARR_PLUGIN_ID").ok().as_deref(), declared)
}

fn instance_id_from(given: Option<&str>, declared: &str) -> String {
    given.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(declared).to_owned()
}

/// Runs `work` (file work that takes a while) off the async workers. A
/// component has one thread, and its call is its own: there it runs in
/// place.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> std::io::Result<T> {
    #[cfg(feature = "plugin")]
    {
        tokio::task::spawn_blocking(work).await.map_err(std::io::Error::other)
    }
    #[cfg(not(feature = "plugin"))]
    {
        Ok(work())
    }
}

/// A plugin. Implement the capabilities its manifest lists.
#[async_trait]
pub trait Plugin: Send + Sync + 'static {
    fn manifest(&self) -> Manifest;

    async fn calendar(&self, _query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn library(&self, _query: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn search(&self, _query: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Adds the item upstream. Asking again for an item already asked for
    /// (or already there) is not an error: answer with where it stands.
    async fn request(&self, _item: ItemRef) -> Result<RequestOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Runs one of the checks its manifest declares.
    async fn check(&self, _id: &str) -> Result<CheckOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Runs a check a viewer names, for an item of `types`
    /// (`GET /v1/checks/{id}?types=a,b`): whether the viewer can open one.
    /// By default, whatever the item, as [`Plugin::check`].
    async fn check_for(&self, id: &str, _types: &[String]) -> Result<CheckOutcome, PluginError> {
        self.check(id).await
    }

    /// A file of the plugin's UI (a view's or component fill's module, or
    /// what it loads), by its path under `/v1/ui/`. `None`: no such file.
    fn ui_file(&self, _path: &str) -> Option<UiFile> {
        None
    }

    /// A UI file [`Self::ui_file`] doesn't have, that takes asking for or
    /// making: one of a file set's, say ([`crate::SetFile`]). At
    /// most 16 MiB, in the time a call has. `None`: no such file.
    async fn made_ui_file(&self, _path: &str) -> Result<Option<UiFile>, PluginError> {
        Ok(None)
    }

    /// The tag [`Self::made_ui_file`] gives `path`, when it's known without
    /// making it: a caller that kept that one is told so, and it isn't made.
    /// `None`: made, to be told.
    async fn made_ui_file_tag(&self, _path: &str) -> Result<Option<String>, PluginError> {
        Ok(None)
    }

    /// A file of the plugin's documentation (a page declared in
    /// [`Manifest::docs`], or an image it embeds), by its path under
    /// `/v1/docs/`. `None`: no such file. [`guides!`](crate::guides) serves
    /// the two guides every plugin ships.
    fn doc_file(&self, _path: &str) -> Option<UiFile> {
        None
    }

    /// Where the plugin's own WebAssembly module is, for a device to run
    /// ([`Manifest::on_devices`]): by default where palantarr's images
    /// keep it ([`MODULE_FILE`]). Nothing there, there's none to give.
    fn module(&self) -> Option<std::path::PathBuf> {
        Some(MODULE_FILE.into())
    }

    /// A call from the plugin's own UI to its backend, for the user
    /// `caller` names. Answer with JSON.
    async fn app(&self, _request: AppRequest) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// What a declarative fill (`Stat` or `List`) shows now, for the
    /// user `caller` names. `context` names the item, for a fill in an
    /// `item.*` slot.
    async fn fill(&self, _id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Where each item stands, in any order; an item left out is
    /// [`crate::RequestStatus::Requested`].
    async fn request_status(&self, _items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// One item by its id, or None if it isn't known (the `lookup`
    /// capability).
    async fn item(&self, _media_type: &str, _id: &str) -> Result<Option<Item>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Which of these items the user may see, one verdict each, in order
    /// (the `policy` capability).
    async fn policy(&self, _query: crate::PolicyQuery) -> Result<crate::PolicyAnswer, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Rows for one of the tabular datasets declared in [`Manifest::datasets`],
    /// answered at `GET /v1/datasets/{id}`.
    async fn dataset(&self, _id: &str) -> Result<crate::DatasetRows, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Tests one candidate entry of a `testable` setting (typically a
    /// [`crate::SettingKind::List`] upstream entry) at
    /// `POST /v1/settings/test/{id}`.
    async fn test_setting(&self, _id: &str, _entry: Value) -> Result<CheckOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Streams an image reference served by this plugin (`GET /v1/images/{*ref}`),
    /// sized for `size` (`thumb`, `card`, or `full`). `Ok(None)` means not found.
    async fn image(&self, _reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Resolves artwork references by `external_ids` for one or more items
    /// (`POST /v1/artwork/resolve`, [`crate::service::ARTWORK`]).
    /// Must return one [`ArtworkMatch`] per requested item, in the same order.
    async fn artwork_resolve(&self, _req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Releases matching a search, or with none asked the latest
    /// (`indexer.search`, [`crate::service::INDEXER_SEARCH`]).
    async fn indexer_search(&self, _req: IndexerSearchRequest) -> Result<IndexerSearchResponse, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Handles a generic inter-plugin capability declared in [`Manifest::offers`]
    /// (`POST /v1/capabilities/{capability}`): unless it says otherwise,
    /// `indexer.search` by [`Plugin::indexer_search`], and no other.
    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        if capability != crate::service::INDEXER_SEARCH {
            return Err(PluginError::Unsupported);
        }
        let req = IndexerSearchRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        serde_json::to_value(self.indexer_search(req).await?).map_err(|e| PluginError::Upstream(e.to_string()))
    }

    /// Handles an event matching [`Manifest::subscriptions`] delivered by the
    /// server (`POST /v1/events`).
    async fn on_event(&self, _event: PluginEvent) -> Result<(), PluginError> {
        Ok(())
    }

    /// Settles a document of the user's that a device and the server it
    /// follows both changed, in a collection declaring
    /// [`crate::OnConflict::AskPlugin`] (`POST /v1/collections/{collection}/merge`):
    /// the copy to keep on both.
    async fn merge(&self, _collection: &str, _request: crate::MergeRequest) -> Result<crate::Merged, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// What it adds to all the caller takes away with them, declaring
    /// [`Manifest::user_data`] (`POST /v1/user-data/take`).
    async fn take_user_data(&self) -> Result<crate::UserData, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// A document of the caller's from an archive, so anyone's writing, as
    /// it's to be kept here (`POST /v1/user-data/bring-doc`): as it is,
    /// unless its item has another id.
    async fn bring_user_doc(&self, doc: crate::BringDoc) -> Result<crate::BroughtDoc, PluginError> {
        match doc.moved() {
            None => Ok(crate::BroughtDoc { key: doc.key, value: doc.value }),
            Some(_) => Err(PluginError::Unsupported),
        }
    }

    /// Takes back what [`Plugin::take_user_data`] gave of its own store
    /// (`POST /v1/user-data/bring`): from an archive, so anyone's writing,
    /// each record the caller's alone whatever it says.
    async fn bring_user_data(&self, _brought: crate::BringRecords) -> Result<crate::RecordsBrought, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Brings what's in its store forward from an earlier
    /// [`Manifest::data_version`], `from` (`POST /v1/data/bring-forward`).
    /// Asked after it registers until it answers that it has, so it may be
    /// asked again after stopping halfway: each document as it finds it.
    async fn bring_data_forward(&self, _from: u32) -> Result<(), PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Runs a scheduled job declared in [`Manifest::jobs`] (`POST /v1/jobs/{id}`).
    /// One cut off as the plugin or the server stopped is run again, from its
    /// start: what it did already stands.
    async fn run_job(&self, _id: &str) -> Result<JobOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Lists downloadable files and sidecar assets for one item
    /// (`GET /v1/assets/{media_type}/{item_id}`, [`crate::service::ASSETS`]).
    async fn assets(&self, _media_type: &str, _item_id: &str) -> Result<AssetsResponse, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Streams bytes for one downloadable asset (`GET /v1/asset/{asset_id}`,
    /// [`crate::service::ASSETS`]), optionally honoring an HTTP `Range` header.
    /// One too big to hold is answered with its first part and its
    /// `content_range`, and the server asks for the rest.
    async fn asset(&self, _asset_id: &str, _range: Option<&str>) -> Result<AssetBytes, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Resolves a launch URL for a [`crate::ViewerOpen::Link`] viewer
    /// (`GET /v1/open/{viewer}?item=…`).
    async fn open_viewer(&self, _viewer: &str, _item: &str) -> Result<crate::ViewerOpenResponse, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// What `viewer` needs beside `item`'s own files, of the files the
    /// plugin's programs are made of, for a device to keep with it
    /// (`POST /v1/viewers/{viewer}/needs`). By default, nothing.
    async fn viewer_needs(&self, _viewer: &str, _item: crate::ViewedItem) -> Result<crate::ViewerNeeds, PluginError> {
        Ok(crate::ViewerNeeds::default())
    }

    /// An asset as it comes (`GET /v1/asset/{asset_id}`), for files too big
    /// to hold: a plugin that proxies or reads large files answers this. By
    /// default, [`Plugin::asset`]'s bytes. Native plugins only; WebAssembly
    /// ones answer `asset`.
    #[cfg(feature = "plugin")]
    async fn asset_stream(&self, asset_id: &str, range: Option<&str>) -> Result<AssetStream, PluginError> {
        Ok(AssetStream::whole(self.asset(asset_id, range).await?))
    }

    /// Starts a session for a [`crate::ViewerOpen::Session`] viewer
    /// (`POST /v1/sessions`), answering at once: what takes a while is said
    /// on its stream. The caller is the user it's for. Native plugins only,
    /// as every session method. `crate::runtime::KeptSessions` keeps them.
    #[cfg(feature = "plugin")]
    async fn start_session(&self, _asked: crate::SessionRequest) -> Result<crate::SessionStart, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// The user has session `id` open still (`POST /v1/sessions/{id}/alive`).
    #[cfg(feature = "plugin")]
    async fn session_alive(&self, _id: &str) -> Result<crate::SessionState, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Ends session `id` (`DELETE /v1/sessions/{id}`); one already over is
    /// no error.
    #[cfg(feature = "plugin")]
    async fn end_session(&self, _id: &str) -> Result<(), PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Session `id`'s stream (`GET /v1/sessions/{id}/stream`): a new one
    /// replaces the one before.
    #[cfg(feature = "plugin")]
    async fn session_stream(&self, _id: &str) -> Result<crate::runtime::SessionStream, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// How it reaches storage of users' own, offering
    /// [`crate::service::OWN_STORAGE`]: native only, as a component can't
    /// pass a file on as it comes.
    #[cfg(feature = "plugin")]
    fn own_storage(&self) -> Option<&dyn crate::OwnStorage> {
        None
    }
}

/// `p`'s check `id`, as the contract asks it: of an item's `types`
/// (`a,b`), where it's given any.
pub(crate) async fn checked<P: Plugin>(p: &P, id: &str, types: Option<&str>) -> Result<CheckOutcome, PluginError> {
    let types: Vec<String> = types.map(crate::listed).unwrap_or_default().into_iter().map(str::to_owned).collect();
    if types.is_empty() { p.check(id).await } else { p.check_for(id, &types).await }
}

/// Answers `POST /v1/capabilities/{service}`: the core's services by their
/// typed methods, any other by [`Plugin::handle_capability`]. Both runtimes
/// answer through it.
pub async fn answer<P: Plugin + ?Sized>(p: &P, service: &str, payload: Value) -> Result<Value, PluginError> {
    use crate::service;
    fn give<T: serde::Serialize>(answer: Result<T, PluginError>) -> Result<Value, PluginError> {
        serde_json::to_value(answer?).map_err(|e| PluginError::Upstream(e.to_string()))
    }
    match service {
        service::CALENDAR => give(p.calendar(take(payload)?).await),
        service::LIBRARY => give(p.library(take(payload)?).await),
        service::SEARCH => give(p.search(take(payload)?).await),
        service::REQUEST => give(p.request(take(payload)?).await),
        service::REQUEST_STATUS => give(p.request_status(take(payload)?).await),
        service::LOOKUP => {
            let item: ItemRef = take(payload)?;
            give(p.item(&item.media_type, &item.item_id).await)
        }
        service::POLICY => give(verdicts(p, take(payload)?).await),
        service::ARTWORK => give(artworks(p, take(payload)?).await),
        #[cfg(feature = "plugin")]
        service::OWN_STORAGE => give(p.own_storage().ok_or(PluginError::Unsupported)?.kinds().await),
        other => p.handle_capability(other, payload).await,
    }
}

/// A policy's verdicts, one for each item it's asked about.
async fn verdicts<P: Plugin + ?Sized>(p: &P, q: crate::PolicyQuery) -> Result<crate::PolicyAnswer, PluginError> {
    let asked = q.items.len();
    let said = p.policy(q).await?;
    one_each("a policy", "verdicts", said.allowed.len(), asked)?;
    Ok(said)
}

/// An artwork resolver's results, one for each item it's asked about.
async fn artworks<P: Plugin + ?Sized>(p: &P, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
    let asked = req.items.len();
    let found = p.artwork_resolve(req).await?;
    one_each("an artwork resolver", "results", found.len(), asked)?;
    Ok(found)
}

/// Refuses `who`'s answer that hasn't one of `what` for each item asked
/// about: the caller matches them by their order.
fn one_each(who: &str, what: &str, said: usize, asked: usize) -> Result<(), PluginError> {
    if said == asked {
        return Ok(());
    }
    Err(PluginError::Upstream(format!("{who} answered {said} {what} for {asked} items")))
}

/// [`answer`] as it's sent, with its tag. A library is written straight from
/// its items: as a [`Value`] first, a large one would be held once more.
pub(crate) async fn answer_sent<P: Plugin + ?Sized>(
    p: &P,
    service: &str,
    payload: Value,
) -> Result<(Vec<u8>, String), PluginError> {
    let sent = match service {
        crate::service::LIBRARY => crate::http::tagged(&p.library(take(payload)?).await?),
        _ => crate::http::tagged(&answer(p, service, payload).await?),
    };
    sent.map_err(|e| PluginError::Upstream(e.to_string()))
}

fn take<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T, PluginError> {
    serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(format!("bad payload: {e}")))
}

/// The plugin's two guides, as its [`Plugin::doc_file`]: `docs/operating.md`
/// (for the people using it, [`Doc::operating`](crate::Doc::operating)) and
/// `docs/README.md` (for whoever runs it,
/// [`Doc::administering`](crate::Doc::administering)), from the plugin's
/// own folder. Use it inside `impl Plugin`.
#[macro_export]
macro_rules! guides {
    () => {
        fn doc_file(&self, path: &str) -> Option<$crate::plugin::UiFile> {
            match path {
                "operating.md" => Some($crate::plugin::UiFile::markdown(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/docs/operating.md"
                )))),
                "README.md" => Some($crate::plugin::UiFile::markdown(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/docs/README.md"
                )))),
                _ => None,
            }
        }
    };
}

#[cfg(test)]
mod tests {
    /// A file's tag is its bytes': a copy kept by it, weak or listed among
    /// others, is this file; another file's tag isn't.
    #[test]
    fn a_files_tag_is_its_bytes() {
        use super::UiFile;
        let (a, b) = (UiFile::module("export const a = 1;"), UiFile::markdown("# B"));
        let tag = a.etag();
        assert_eq!(tag, a.etag());
        assert_eq!(tag, UiFile::markdown("export const a = 1;").etag(), "the bytes, not the type");
        assert_ne!(tag, b.etag());
        assert!(a.kept_by(Some(&tag)) && a.kept_by(Some(&format!("W/{tag}"))));
        assert!(a.kept_by(Some(&format!("\"x\", {tag}"))));
        assert!(!a.kept_by(Some(&b.etag())) && !a.kept_by(None));
    }

    #[test]
    fn a_file_on_disk_is_tagged_by_its_bytes_and_again_when_it_changes() {
        let dir = std::env::temp_dir().join(format!("palantarr-uifile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("core.wasm");
        std::fs::write(&path, b"one").unwrap();
        let first = UiFile::file(&path, "application/wasm").unwrap();
        assert_eq!((first.content_type, &*first.body), ("application/wasm", &b"one"[..]));
        assert_eq!(first.etag(), crate::http::tag_of(b"one"));
        assert_eq!(UiFile::file(&path, "application/wasm").unwrap().etag(), first.etag(), "read again, the same");
        std::fs::write(&path, b"two!").unwrap();
        assert_eq!(UiFile::file(&path, "application/wasm").unwrap().etag(), crate::http::tag_of(b"two!"));
        assert!(UiFile::file(&dir.join("missing"), "text/plain").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_is_a_string_trimmed_and_not_blank() {
        use super::{PluginError, required_text, text};
        let v = serde_json::json!({ "name": " Orbit ", "blank": "  ", "n": 3 });
        assert_eq!(text(&v, "name"), Some("Orbit"));
        assert_eq!((text(&v, "blank"), text(&v, "n"), text(&v, "none")), (None, None, None));
        assert_eq!(required_text(&v, "name", "name").unwrap(), "Orbit");
        let Err(PluginError::BadRequest(e)) = required_text(&v, "blank", "the channel name") else { panic!() };
        assert_eq!(e, "the channel name is required");
    }

    #[test]
    fn a_download_name_is_offered_in_ascii_with_its_utf8_beside() {
        use super::attachment_disposition;
        assert_eq!(attachment_disposition("Driftmoor.mkv"), "attachment; filename=\"Driftmoor.mkv\"");
        let cd = attachment_disposition("Café — 千と千尋.mkv");
        assert!(cd.is_ascii(), "a header value is ASCII: {cd}");
        assert!(cd.contains("filename*=UTF-8''Caf%C3%A9"), "{cd}");
    }

    /// Answers each service, and one short where it's told to.
    #[cfg(feature = "plugin")]
    struct Shelf {
        short: bool,
    }

    #[cfg(feature = "plugin")]
    #[async_trait::async_trait]
    impl super::Plugin for Shelf {
        fn manifest(&self) -> crate::Manifest {
            crate::Manifest::new("shelf", "Shelf", "1")
        }
        async fn library(&self, _: crate::LibraryQuery) -> Result<Vec<crate::Item>, super::PluginError> {
            Ok(vec![crate::Item { id: "1".into(), title: "Orbit".into(), ..Default::default() }])
        }
        async fn item(&self, _: &str, id: &str) -> Result<Option<crate::Item>, super::PluginError> {
            Ok((id == "1").then(|| crate::Item { id: id.into(), title: "Orbit".into(), ..Default::default() }))
        }
        async fn policy(&self, q: crate::PolicyQuery) -> Result<crate::PolicyAnswer, super::PluginError> {
            Ok(crate::PolicyAnswer { allowed: vec![true; q.items.len() - usize::from(self.short)] })
        }
        async fn artwork_resolve(
            &self,
            req: super::ArtworkResolveRequest,
        ) -> Result<Vec<super::ArtworkMatch>, super::PluginError> {
            Ok(vec![Default::default(); req.items.len() - usize::from(self.short)])
        }
    }

    #[cfg(feature = "plugin")]
    #[tokio::test]
    async fn a_service_is_answered_by_its_method_and_one_not_offered_or_not_understood_is_refused() {
        use super::{PluginError, answer};
        use crate::service;
        use serde_json::json;
        let shelf = Shelf { short: false };
        assert_eq!(answer(&shelf, service::LIBRARY, json!({})).await.unwrap()[0]["title"], "Orbit");
        let item = |id: &str| json!({ "media_type": "thing", "item_id": id });
        assert_eq!(answer(&shelf, service::LOOKUP, item("1")).await.unwrap()["title"], "Orbit");
        assert!(answer(&shelf, service::LOOKUP, item("2")).await.unwrap().is_null());
        let about = json!({ "month": "2026-12", "start": "2026-12-01", "end": "2026-12-31", "q": "orbit" });
        for (service, payload) in [
            (service::CALENDAR, about.clone()),
            (service::SEARCH, about),
            (service::REQUEST, item("1")),
            (service::REQUEST_STATUS, json!([item("1")])),
            (service::OWN_STORAGE, json!({})),
            ("shelf.dust", json!({})),
        ] {
            let said = answer(&shelf, service, payload).await;
            assert!(matches!(said, Err(PluginError::Unsupported)), "{service}: {said:?}");
        }
        for service in [service::LOOKUP, service::REQUEST_STATUS, service::POLICY, service::ARTWORK] {
            let said = answer(&shelf, service, json!("nonsense")).await;
            assert!(matches!(said, Err(PluginError::BadRequest(_))), "{service}: {said:?}");
        }
    }

    /// The server matches them to what it asked by their order: one short
    /// would give an item another's verdict, or its picture.
    #[cfg(feature = "plugin")]
    #[tokio::test]
    async fn an_answer_without_one_for_each_item_asked_about_is_refused() {
        use super::{PluginError, answer};
        use crate::service;
        use serde_json::json;
        let item = json!({ "plugin": "p", "item_id": "1", "media_type": "thing", "title": "Orbit" });
        let items = json!([item, item]);
        let policy = json!({ "user": { "id": "ada", "group": "user" }, "items": items });
        for (service, payload, why) in [
            (service::POLICY, policy, "a policy answered 1 verdicts for 2 items"),
            (service::ARTWORK, json!({ "items": items }), "an artwork resolver answered 1 results for 2 items"),
        ] {
            let whole = answer(&Shelf { short: false }, service, payload.clone()).await;
            assert!(whole.is_ok(), "{service}: {whole:?}");
            let Err(PluginError::Upstream(said)) = answer(&Shelf { short: true }, service, payload).await else {
                panic!("{service}: one short is taken")
            };
            assert_eq!(said, why);
        }
    }

    #[cfg(feature = "plugin")]
    #[tokio::test]
    async fn a_check_without_its_settings_fails_rather_than_errs() {
        use crate::CheckOutcome;
        let ran = CheckOutcome::configured(Ok("http://x"), async |url| CheckOutcome::ok(*url)).await;
        assert_eq!(ran.unwrap(), CheckOutcome::ok("http://x"));
        let missing: Result<&str, _> = Err(super::PluginError::BadRequest("no url set".into()));
        let skipped = CheckOutcome::configured(missing, async |_| unreachable!()).await;
        assert_eq!(skipped.unwrap(), CheckOutcome::failed("no url set"));
    }

    #[test]
    fn a_caller_may_do_what_its_permissions_say_and_no_caller_may_do_nothing() {
        let c = super::Caller {
            user: "ada".into(),
            name: "Ada".into(),
            group: "g".into(),
            permissions: vec!["browse".into(), "manage_plugins".into()],
            grant: "x".into(),
        };
        assert!(c.may("manage_plugins") && !c.may("approve_requests"));
        let refused = super::require("manage_plugins").unwrap_err().to_string();
        assert_eq!(refused, "needs the manage_plugins permission", "for no one");
    }

    use super::*;

    #[test]
    fn an_asset_id_is_plain_parts_or_refused() {
        assert_eq!(asset_parts("sub:ab-1:src_2:-1:srt").unwrap(), ["sub", "ab-1", "src_2", "-1", "srt"]);
        for bad in ["", "cover:", "cover:../x", "cover:a/b", "cover:a b", "meta:1?x=1", "cover::1"] {
            assert!(matches!(asset_parts(bad), Err(PluginError::BadRequest(_))), "{bad:?}");
        }
    }

    #[test]
    fn an_upstream_failure_says_what_it_was() {
        let e = PluginError::upstream(std::io::Error::other("connection refused"));
        assert!(matches!(&e, PluginError::Upstream(m) if m == "connection refused"));
        assert_eq!(e.to_string(), "upstream: connection refused");
    }

    #[test]
    fn a_copy_is_known_by_the_id_it_runs_as() {
        assert_eq!(instance_id_from(None, "films"), "films");
        assert_eq!(instance_id_from(Some("  "), "films"), "films");
        assert_eq!(instance_id_from(Some(" films-4k "), "films"), "films-4k");
    }
}
