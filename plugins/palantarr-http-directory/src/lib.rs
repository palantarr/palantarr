//! palantarr-plugin-palantarr-http-directory: browse and search open HTTP directory
//! indexes (Apache, nginx, Caddy, and generic HTML autoindex pages).
//!
//! Follows the source/downloader split: `palantarr-http-directory` never downloads media
//! files itself — it lists links, answers `indexer.search` with them, and
//! hands approved requests off to brokered `download.submit` (tagged by the
//! link's scheme).

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, AssetRole, AssetsResponse, CheckOutcome, DispatchMode, Doc,
    DownloadSubmitRequest, Field, FieldKind, ImageSize, IndexerSearchRequest, IndexerSearchResponse, Item, ItemRef,
    LibraryQuery, Manifest, MediaAsset, MediaType, NeededCapability, OfferedCapability, PluginCheck, Release,
    RequestOutcome, RequestStatus, SearchQuery, SearchResult, downloads, http,
    outbound::http_scheme,
    plugin::{AssetBytes, ImageResponse},
    protocol,
    runtime::{self, AssetSource, Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

use crate::{
    autoindex::{beside, listed_date},
    source::{DEFAULT_MEDIA_TYPE, settings},
};

mod autoindex;
mod source;

pub use autoindex::{AutoindexEntry, parse_autoindex, parse_human_size};
pub use source::{Config, DirectorySource};

const ID: &str = "palantarr-http-directory";
/// How long a page, or a cover, is waited for.
const PAGE_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_PAGES_PER_SOURCE: usize = 25;
const MAX_ENTRIES_PER_SOURCE: usize = 500;
/// How long a source's crawl answers browsing, searching and requesting
/// before it's crawled again.
const LISTING_TTL: Duration = Duration::from_secs(300);
/// The oldest listing served while it's crawled again, or when that fails,
/// and kept at all.
const STALE_MAX: Duration = Duration::from_secs(3600);
const FOLDER_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z'/%3E%3C/svg%3E";

/// Open HTTP directory browser/source plugin.
#[derive(Clone, Default)]
pub struct HttpDirectory {
    http: http::Client,
    /// Recent crawls, by what was crawled (`listing_key`): a request's
    /// lookup reads the listing just browsed instead of crawling again.
    listings: Arc<Mutex<HashMap<String, Listing>>>,
    /// Those being crawled again behind an answer.
    #[cfg(not(target_arch = "wasm32"))]
    renewing: Arc<Mutex<HashSet<String>>>,
}

/// A crawl and when it was made.
type Listing = (Instant, Vec<AutoindexEntry>);

/// What a crawl depends on: the same key, the same listing.
fn listing_key(source: &DirectorySource, user_agent: &str) -> String {
    format!("{}\n{}\n{:?}\n{:?}\n{}", source.url, source.max_depth, source.include, source.cover, user_agent)
}

fn fields() -> Vec<Field> {
    vec![
        Field::new("source", "Source", FieldKind::Enum),
        Field::new("extension", "Extension", FieldKind::Enum),
        Field::size(),
        Field::new("modified", "Modified", FieldKind::Text),
    ]
}

fn entry_item_id(source: &DirectorySource, entry: &AutoindexEntry) -> String {
    let rel = entry.url.strip_prefix(&source.url).unwrap_or(&entry.name);
    format!("{}:{}", source.slug(), rel)
}

/// What a cover's image reference starts with: its file's media type and
/// item id after it.
const COVER: &str = "cover/";

/// What `entry`'s cover goes by, when it has one: its media type and item
/// id. The id its release names too, in this plugin's own scheme ([`ID`]).
fn cover_id(source: &DirectorySource, entry: &AutoindexEntry) -> Option<String> {
    entry.cover.as_ref().map(|_| format!("{}/{}", source.media_type, entry_item_id(source, entry)))
}

/// The ids `entry` goes by: its cover's, for `artwork` to be asked by.
fn external_ids(source: &DirectorySource, entry: &AutoindexEntry) -> BTreeMap<String, String> {
    cover_id(source, entry).map(|id| (ID.to_owned(), id)).into_iter().collect()
}

/// The `/v1/images` reference of the cover [`cover_id`] names.
fn cover_ref(id: &str) -> String {
    palantarr_sdk::image_ref(format!("{COVER}{id}"))
}

/// `artwork`: the cover of each item its release named here. The directory
/// isn't asked until it's shown.
pub fn artwork(req: &ArtworkResolveRequest) -> Vec<ArtworkMatch> {
    req.covers(ID, |id| Some(cover_ref(id)))
}

pub(crate) fn content_type_for_name(name: &str) -> &'static str {
    palantarr_sdk::content_type_of(name).unwrap_or("application/octet-stream")
}

fn to_item(source: &DirectorySource, entry: &AutoindexEntry) -> Item {
    let mut f = BTreeMap::new();
    f.insert("source".into(), json!(source.name));
    if let Some((_, ext)) = entry.name.rsplit_once('.')
        && !ext.is_empty()
        && ext.len() <= 12
    {
        f.insert("extension".into(), json!(ext.to_ascii_lowercase()));
    }
    if let Some(sz) = entry.size_bytes {
        f.insert("size_bytes".into(), json!(sz));
    }
    if let Some(m) = &entry.modified {
        f.insert("modified".into(), json!(m));
    }
    let mut sub_parts = vec![source.name.clone()];
    if let Some(sz) = entry.size_bytes {
        sub_parts.push(palantarr_sdk::byte_size(sz));
    }
    let ct = content_type_for_name(&entry.name);
    let asset_types = if ct == "application/octet-stream" { vec![] } else { vec![ct.into()] };
    Item {
        id: entry_item_id(source, entry),
        media_type: source.media_type.clone(),
        title: entry.name.clone(),
        subtitle: Some(sub_parts.join(" · ")),
        overview: None,
        image: cover_id(source, entry).map(|id| cover_ref(&id)),
        link: Some(entry.url.clone()),
        available: true,
        asset_types,
        content_rating: None,
        fields: f,
        external_ids: external_ids(source, entry),
        ..Default::default()
    }
}

/// A file as an indexer's release: its protocol is its URL's scheme.
fn to_release(source: &DirectorySource, entry: &AutoindexEntry) -> Release {
    Release {
        title: entry.name.clone(),
        guid: entry.url.clone(),
        indexer: source.name.clone(),
        size_bytes: entry.size_bytes.map_or(0, |b| b as i64),
        download_url: Some(entry.url.clone()),
        publish_date: entry.modified.as_deref().and_then(listed_date),
        external_ids: external_ids(source, entry),
        ..Default::default()
    }
}

impl HttpDirectory {
    async fn fetch_page(&self, url: &str, user_agent: &str) -> Result<String, PluginError> {
        let resp = self
            .http
            .get(url)
            .header("user-agent", user_agent)
            .timeout(PAGE_TIMEOUT)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("failed fetching directory `{url}`: {e}")))?;
        if !resp.is_success() {
            return Err(PluginError::Upstream(format!("directory `{url}` returned HTTP {}", resp.status())));
        }
        Ok(resp.text())
    }

    /// Crawls a configured directory source up to `source.max_depth` and
    /// returns file entries (never downloading the files themselves).
    pub async fn list_source_files(
        &self,
        source: &DirectorySource,
        user_agent: &str,
    ) -> Result<Vec<AutoindexEntry>, PluginError> {
        let mut files = Vec::new();
        let mut visited = HashSet::new();
        let mut queue: VecDeque<(String, usize)> = VecDeque::new();
        queue.push_back((source.url.clone(), 0));
        visited.insert(source.url.clone());

        let given = source.cover_url();
        let mut pages_fetched = 0usize;
        while let Some((page_url, depth)) = queue.pop_front() {
            if pages_fetched >= MAX_PAGES_PER_SOURCE || files.len() >= MAX_ENTRIES_PER_SOURCE {
                break;
            }
            pages_fetched += 1;
            let html = match self.fetch_page(&page_url, user_agent).await {
                Ok(h) => h,
                Err(e) if depth == 0 => return Err(e),
                Err(_) => continue,
            };
            let listed = parse_autoindex(&page_url, &html);
            for mut entry in listed.clone() {
                if entry.is_dir {
                    if depth < source.max_depth && visited.insert(entry.url.clone()) {
                        queue.push_back((entry.url, depth + 1));
                    }
                } else if source.includes(&entry.name) {
                    entry.cover = given.clone().or_else(|| beside(&listed, &entry.name));
                    files.push(entry);
                    if files.len() >= MAX_ENTRIES_PER_SOURCE {
                        break;
                    }
                }
            }
        }
        Ok(files)
    }

    /// A source's files, from a crawl in the last `LISTING_TTL` if there is
    /// one. An older one, under `STALE_MAX`, is served while it's crawled
    /// again: a slow site holds up no page that has its last listing. (A
    /// WebAssembly plugin has no work behind an answer: it crawls first.)
    /// If a re-crawl fails, the last listing is served, said in the log with
    /// its age; past `STALE_MAX` the failure is the answer.
    async fn cached_listing(
        &self,
        source: &DirectorySource,
        user_agent: &str,
    ) -> Result<Vec<AutoindexEntry>, PluginError> {
        let key = listing_key(source, user_agent);
        let kept =
            self.listings.lock().ok().and_then(|listings| listings.get(&key).map(|(at, f)| (at.elapsed(), f.clone())));
        if let Some((age, files)) = &kept
            && *age < LISTING_TTL
        {
            return Ok(files.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((age, files)) = &kept
            && *age < STALE_MAX
        {
            self.renew(key, source, user_agent);
            return Ok(files.clone());
        }
        match self.list_source_files(source, user_agent).await {
            Ok(files) => {
                self.keep_listing(key, files.clone());
                Ok(files)
            }
            Err(e) => match kept {
                Some((age, files)) if age < STALE_MAX => {
                    tracing::warn!(source = %source.name, error = %e, age_secs = age.as_secs(), "re-crawl failed; serving the last listing");
                    Ok(files)
                }
                _ => Err(e),
            },
        }
    }

    /// Crawls `source` again behind the answer, unless it's being crawled.
    #[cfg(not(target_arch = "wasm32"))]
    fn renew(&self, key: String, source: &DirectorySource, user_agent: &str) {
        if !self.renewing.lock().is_ok_and(|mut r| r.insert(key.clone())) {
            return;
        }
        let (this, source, user_agent) = (self.clone(), source.clone(), user_agent.to_owned());
        palantarr_sdk::runtime::spawn(async move {
            let crawled = palantarr_sdk::under_way::to_its_end(this.list_source_files(&source, &user_agent)).await;
            match crawled.unwrap_or_else(|why| Err(PluginError::Upstream(why))) {
                Ok(files) => this.keep_listing(key.clone(), files),
                Err(e) => tracing::warn!(source = %source.name, error = %e, "re-crawl failed; the last listing stands"),
            }
            if let Ok(mut renewing) = this.renewing.lock() {
                renewing.remove(&key);
            }
        });
    }

    /// Keeps `files` as `key`'s listing, dropping any past `STALE_MAX`.
    fn keep_listing(&self, key: String, files: Vec<AutoindexEntry>) {
        if let Ok(mut listings) = self.listings.lock() {
            listings.retain(|_, (at, _)| at.elapsed() < STALE_MAX);
            listings.insert(key, (Instant::now(), files));
        }
    }

    /// Each of `sources` that answers, with its files. One failing never
    /// hides the rest: it's logged and skipped. Only every source failing
    /// is an error, so it isn't taken for nothing there.
    async fn listed_sources<'a>(
        &self,
        sources: impl Iterator<Item = &'a DirectorySource>,
        user_agent: &str,
    ) -> Result<Vec<(&'a DirectorySource, Vec<AutoindexEntry>)>, PluginError> {
        let mut listed = Vec::new();
        let mut failed = None;
        // At once: they're different sites, each as slow as it is.
        let asked = sources.map(async |src| (src, self.cached_listing(src, user_agent).await));
        for (src, answer) in futures::future::join_all(asked).await {
            match answer {
                Ok(files) => listed.push((src, files)),
                Err(e) => {
                    tracing::warn!(source = %src.name, error = %e, "directory source failed");
                    failed = Some(e);
                }
            }
        }
        match failed {
            Some(e) if listed.is_empty() => Err(e),
            _ => Ok(listed),
        }
    }

    pub async fn library_with(&self, cfg: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let listed = self.listed_sources(cfg.shelved(q.media_type.as_deref()), &cfg.user_agent).await?;
        Ok(listed.iter().flat_map(|(src, files)| files.iter().map(|e| to_item(src, e))).collect())
    }

    pub async fn search_with(&self, cfg: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let needle = q.q.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (src, files) in self.listed_sources(cfg.shelved(q.media_type.as_deref()), &cfg.user_agent).await? {
            for e in files {
                if needle.is_empty()
                    || e.name.to_ascii_lowercase().contains(&needle)
                    || e.url.to_ascii_lowercase().contains(&needle)
                    || src.name.to_ascii_lowercase().contains(&needle)
                {
                    out.push(SearchResult { item: to_item(src, &e), in_library: true });
                }
            }
        }
        Ok(out.into_iter().take(50).collect())
    }

    /// `indexer.search`: the files whose name, URL or source name hold every
    /// word asked, or with no query the feed, newest first. IDs alone match
    /// nothing.
    pub async fn indexer_search_with(
        &self,
        cfg: &Config,
        req: &IndexerSearchRequest,
    ) -> Result<IndexerSearchResponse, PluginError> {
        let words: Vec<String> = req.query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() && !req.is_feed() {
            return Ok(IndexerSearchResponse::default());
        }
        let mut results: Vec<Release> = Vec::new();
        for (src, files) in self.listed_sources(cfg.indexed(req.media_type.as_deref()), &cfg.user_agent).await? {
            let src_name = src.name.to_lowercase();
            let matches = |e: &AutoindexEntry| {
                let name = e.name.to_lowercase();
                let url = e.url.to_lowercase();
                words
                    .iter()
                    .all(|w| name.contains(w.as_str()) || url.contains(w.as_str()) || src_name.contains(w.as_str()))
            };
            results.extend(files.iter().filter(|e| matches(e)).map(|e| to_release(src, e)));
        }
        if let Some(wanted) = &req.protocol {
            results.retain(|r| r.protocol_tag().is_some_and(|t| t.eq_ignore_ascii_case(wanted)));
        }
        if req.is_feed() {
            results.sort_by(|a, b| b.publish_date.cmp(&a.publish_date));
        }
        let results = results.into_iter().skip(req.offset.unwrap_or(0)).take(req.limit.unwrap_or(usize::MAX)).collect();
        Ok(IndexerSearchResponse { results })
    }

    pub async fn lookup_with(
        &self,
        cfg: &Config,
        media_type: &str,
        id: &str,
    ) -> Result<Option<(DirectorySource, AutoindexEntry)>, PluginError> {
        self.found(cfg.shelved(Some(media_type)), cfg, id).await
    }

    /// `lookup`: the file `id` names. By its address, of any source: a
    /// manager was asked for it, wherever it's listed.
    pub async fn item_with(&self, cfg: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if http_scheme(id).is_none() {
            return Ok(self.lookup_with(cfg, media_type, id).await?.map(|(s, e)| to_item(&s, &e)));
        }
        let holding = cfg.indexed(Some(media_type)).filter(|src| id.starts_with(&src.url));
        let listed = self.listed_sources(holding, &cfg.user_agent).await?;
        Ok(listed.iter().find_map(|(src, files)| files.iter().find(|e| e.url == id).map(|e| to_item(src, e))))
    }

    /// The file `id` names, of those `sources` list, and its source.
    async fn found<'a>(
        &self,
        sources: impl Iterator<Item = &'a DirectorySource>,
        cfg: &Config,
        id: &str,
    ) -> Result<Option<(DirectorySource, AutoindexEntry)>, PluginError> {
        let Some((slug, _)) = id.split_once(':') else {
            return Ok(None);
        };
        for src in sources {
            if src.slug() != slug {
                continue;
            }
            let files = self.cached_listing(src, &cfg.user_agent).await?;
            if let Some(found) = files.into_iter().find(|e| entry_item_id(src, e) == id) {
                return Ok(Some((src.clone(), found)));
            }
        }
        Ok(None)
    }

    /// The cover `reference` names, of a file a source lists, streamed from
    /// where it is; none for any other.
    pub async fn image_with(&self, cfg: &Config, reference: &str) -> Result<Option<ImageResponse>, PluginError> {
        let Some((media_type, id)) = reference.strip_prefix(COVER).and_then(|r| r.split_once('/')) else {
            return Ok(None);
        };
        // Of any source: a manager asks for the covers of those out of the
        // library.
        let listed = self.found(cfg.indexed(Some(media_type)), cfg, id).await?;
        let Some(cover) = listed.and_then(|(_, entry)| entry.cover) else {
            return Ok(None);
        };
        let asked = self.http.get(&cover).header("user-agent", &cfg.user_agent).timeout(PAGE_TIMEOUT);
        let answer = asked.send().await.map_err(|e| PluginError::Upstream(format!("cover `{cover}`: {e}")))?;
        ImageResponse::passed_on(answer, content_type_for_name(&cover))
    }

    pub async fn request_with(&self, cfg: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_on(runtime::host().as_ref(), cfg, item).await
    }

    /// Hands the file to a downloader for its scheme, through `host`. With no
    /// downloader the link itself is the answer; a downloader (or the
    /// broker) failing is a failed request, never "available".
    pub async fn request_on(
        &self,
        host: Option<&runtime::Host>,
        cfg: &Config,
        item: ItemRef,
    ) -> Result<RequestOutcome, PluginError> {
        let Some((src, entry)) = self.lookup_with(cfg, &item.media_type, &item.item_id).await? else {
            return Ok(RequestOutcome {
                status: RequestStatus::Declined,
                message: Some("File not found in configured HTTP directories".into()),
            });
        };
        let direct = RequestOutcome {
            status: RequestStatus::Available,
            message: Some(format!("Direct link ready (install http-download to fetch automatically): {}", entry.url)),
        };
        let Some(host) = host else {
            return Ok(direct);
        };
        let asked = DownloadSubmitRequest {
            url: entry.url.clone(),
            name: Some(entry.name.clone()),
            category: Some(src.name.clone()),
            media_type: Some(item.media_type.clone()),
            ..Default::default()
        };
        Ok(match downloads::submit(host, to_release(&src, &entry).protocol_tag(), &asked).await {
            Err(why) => RequestOutcome {
                status: RequestStatus::Failed,
                message: Some(format!("Couldn't hand it to a downloader: {why}")),
            },
            Ok(None) => direct,
            Ok(Some(answer)) => {
                let dl_id = answer.get("id").and_then(Value::as_str).unwrap_or("queued");
                RequestOutcome {
                    status: RequestStatus::Requested,
                    message: Some(format!("Handed off to HTTP downloader ({dl_id})")),
                }
            }
        })
    }

    pub async fn check_sources(&self, cfg: &Config) -> CheckOutcome {
        if cfg.sources.is_empty() {
            return CheckOutcome::ok("No HTTP directory sources configured");
        }
        let mut ok_count = 0usize;
        let mut errors = Vec::new();
        for src in &cfg.sources {
            match self.fetch_page(&src.url, &cfg.user_agent).await {
                Ok(_) => ok_count += 1,
                Err(e) => errors.push(format!("{}: {e}", src.name)),
            }
        }
        if errors.is_empty() {
            CheckOutcome::ok(format!("{ok_count} HTTP directory source(s) reachable"))
        } else {
            CheckOutcome::failed(format!("{} source(s) failed: {}", errors.len(), errors.join("; ")))
        }
    }
}

/// The plugin as `cfg` configures it: a media type for each library
/// source's, and indexer searches for every source's.
fn manifest_for(cfg: &Config) -> Manifest {
    let mut types: Vec<MediaType> = Vec::new();
    let mut seen = HashSet::new();
    for src in cfg.shelved(None) {
        if seen.insert(src.media_type.clone()) {
            let label = src.label.clone().unwrap_or_else(|| {
                if src.media_type == DEFAULT_MEDIA_TYPE { "Open files".into() } else { src.media_type.clone() }
            });
            let mut mt = MediaType::new(src.media_type.clone(), label).icon(FOLDER_ICON).browsed_by("extension");
            mt.fields = fields();
            types.push(mt);
        }
    }
    if types.is_empty() {
        let mut mt = MediaType::new(DEFAULT_MEDIA_TYPE, "Open files").icon(FOLDER_ICON).browsed_by("extension");
        mt.fields = fields();
        types.push(mt);
    }
    // Every source's media type, once; none, the plugin's own.
    let mut indexed: Vec<&str> = cfg.indexed(None).map(|s| s.media_type.as_str()).collect();
    indexed.sort_unstable();
    indexed.dedup();

    Manifest {
        uses: vec![palantarr_sdk::uses::Use::Source, palantarr_sdk::uses::Use::Indexer],
        id: ID.into(),
        name: "Palantarr HTTP directory".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        media_types: types,
        offers: OfferedCapability::each(&service::SOURCE)
            .into_iter()
            .chain([
                OfferedCapability::new(service::ASSETS),
                OfferedCapability::new(service::INDEXER_SEARCH)
                    .media_types(&indexed)
                    .tag(protocol::HTTP)
                    .tag(protocol::HTTPS),
                OfferedCapability::new(service::ARTWORK).media_types(&indexed),
            ])
            .collect(),
        artwork_roles: vec![ArtworkRole::Cover],
        artwork_schemes: vec![ID.into()],
        needs: vec![
            NeededCapability::new(service::DOWNLOAD_SUBMIT)
                .required()
                .mode(DispatchMode::One)
                .reason("Hand off requested open-directory links to an HTTP downloader"),
        ],
        settings: settings(),
        checks: vec![PluginCheck { id: "sources".into(), label: "HTTP directory sources reachable".into() }],
        docs: vec![
            Doc::operating(
                "HTTP directory",
                "HTTP directory makes the files in your administrator's chosen web directory listings browsable and searchable in palantarr.",
            ),
            Doc::administering(
                "HTTP directory",
                "Browse and search open HTTP directory indexes (Apache, nginx, Caddy).",
            ),
        ],
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for HttpDirectory {
    fn manifest(&self) -> Manifest {
        manifest_for(&Config::now())
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "sources" => Ok(self.check_sources(&Config::now()).await),
            _ => Err(PluginError::BadRequest(format!("no check {id}"))),
        }
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        if id != "sources" {
            return Err(PluginError::BadRequest(format!("setting {id} is not testable")));
        }
        let src = DirectorySource::from_value(&entry)?;
        let cfg = Config::now();
        match self.fetch_page(&src.url, &cfg.user_agent).await {
            Ok(html) => {
                let parsed = parse_autoindex(&src.url, &html);
                Ok(CheckOutcome::ok(format!("{} reachable ({} entries found on index)", src.name, parsed.len())))
            }
            Err(e) => Ok(CheckOutcome::failed(format!("{} unreachable: {e}", src.name))),
        }
    }

    async fn indexer_search(&self, req: IndexerSearchRequest) -> Result<IndexerSearchResponse, PluginError> {
        self.indexer_search_with(&Config::now(), &req).await
    }

    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.library_with(&Config::now(), q).await
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.search_with(&Config::now(), q).await
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        self.item_with(&Config::now(), media_type, id).await
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.image_with(&Config::now(), reference).await
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(artwork(&req))
    }

    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_with(&Config::now(), item).await
    }

    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let cfg = Config::now();
        let Some((_, entry)) = self.lookup_with(&cfg, media_type, item_id).await? else {
            return Ok(AssetsResponse::default());
        };
        Ok(AssetsResponse {
            assets: vec![MediaAsset {
                size_bytes: entry.size_bytes,
                version: entry.version(),
                ..MediaAsset::new(
                    format!("{media_type}:{item_id}"),
                    AssetRole::Primary,
                    entry.name.clone(),
                    content_type_for_name(&entry.name),
                )
            }],
        })
    }

    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        self.asset_source(asset_id, range).await?.bytes().await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn asset_stream(
        &self,
        asset_id: &str,
        range: Option<&str>,
    ) -> Result<palantarr_sdk::plugin::AssetStream, PluginError> {
        self.asset_source(asset_id, range).await?.stream().await
    }

    palantarr_sdk::guides!();
}

impl HttpDirectory {
    async fn asset_source(&self, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        let Some((media_type, item_id)) = asset_id.split_once(':') else {
            return Err(PluginError::BadRequest(format!("invalid asset id {asset_id:?}")));
        };
        let cfg = Config::now();
        let Some((_, entry)) = self.lookup_with(&cfg, media_type, item_id).await? else {
            return Err(PluginError::BadRequest(format!("unknown item {item_id:?}")));
        };
        let ct = content_type_for_name(&entry.name);
        Ok(AssetSource::fetch(self.http.get(&entry.url).header("user-agent", &cfg.user_agent), range, ct))
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(HttpDirectory, HttpDirectory::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use axum::{Router, response::Html, routing::get};

    use super::*;
    use crate::source::DEFAULT_USER_AGENT;

    #[test]
    fn manifest_validates_and_declares_download_need() {
        let p = HttpDirectory::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(m.needs.iter().any(|n| n.capability == "download.submit"));
        let offer = m.offers.iter().find(|o| o.capability == "indexer.search").expect("indexer.search offer");
        assert_eq!(offer.tags, [protocol::HTTP, protocol::HTTPS]);
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn a_source_kept_out_of_the_library_is_an_indexer_for_its_media_type_only() {
        let source = |v: Value| DirectorySource::from_value(&v).unwrap();
        let files = source(json!({ "name": "Files", "url": "https://files.example/" }));
        assert!(files.library, "in the library unless set otherwise");
        for off in [json!(false), json!("no")] {
            let games = source(json!({ "name": "Games", "url": "https://games.example/", "library": off }));
            assert!(!games.library);
        }
        let games =
            source(json!({ "name": "G", "url": "https://games.example/", "media_type": "game", "library": false }));

        let m = manifest_for(&Config { sources: vec![files, games], ..Config::default() });
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(m.media_types.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["file"]);
        for t in ["file", "game"] {
            assert!(m.offer(service::INDEXER_SEARCH, Some(t), None).is_some(), "{t}");
        }
        assert!(m.offer(service::LIBRARY, Some("file"), None).is_some());
        assert_eq!(m.offer(service::LIBRARY, Some("game"), None), None);
        assert_eq!(m.offer(service::INDEXER_SEARCH, Some("movie"), None), None);
    }

    #[tokio::test]
    async fn crawls_mock_directory_and_supports_library_search_lookup_request_and_health() {
        let app = Router::new()
            .route(
                "/isos/",
                get(|| async {
                    Html(
                        r#"<html><body><pre>
<a href="../">../</a>
<a href="linux/">linux/</a>                           01-Nov-2026 12:00    -
<a href="SHA256SUMS">SHA256SUMS</a>                  01-Nov-2026 12:00   1024
</pre></body></html>"#,
                    )
                }),
            )
            .route(
                "/isos/linux/",
                get(|| async {
                    Html(
                        r#"<html><body><pre>
<a href="../">../</a>
<a href="alpine-standard.iso">alpine-standard.iso</a> 02-Nov-2026 08:30   200M
</pre></body></html>"#,
                    )
                }),
            );

        let url = palantarr_sdk::testing::serve(app).await;

        let cfg = Config {
            sources: vec![DirectorySource {
                name: "Mirror ISOs".into(),
                url: format!("{url}/isos/"),
                media_type: "file".into(),
                label: Some("Open files".into()),
                library: true,
                max_depth: 1,
                include: None,
                cover: None,
            }],
            user_agent: DEFAULT_USER_AGENT.into(),
        };
        let plugin = HttpDirectory::default();

        assert!(plugin.check_sources(&cfg).await.ok);

        let items = plugin.library_with(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|i| i.title == "SHA256SUMS"));
        assert!(items.iter().any(|i| i.title == "alpine-standard.iso"));

        let hits = plugin.search_with(&cfg, SearchQuery::new("alpine")).await.unwrap();
        assert_eq!(hits.len(), 1);
        let item_id = hits[0].item.id.clone();

        let looked_up = plugin.lookup_with(&cfg, "file", &item_id).await.unwrap().expect("found");
        assert!(looked_up.1.url.ends_with("/isos/linux/alpine-standard.iso"));

        let req = plugin
            .request_with(&cfg, ItemRef { media_type: "file".into(), item_id, ..Default::default() })
            .await
            .unwrap();
        assert_eq!(req.status, RequestStatus::Available);

        let by_url = plugin
            .indexer_search_with(
                &cfg,
                &IndexerSearchRequest {
                    query: "linux alpine".into(),
                    media_type: Some("file".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(by_url.results.len(), 1);
        assert_eq!(by_url.results[0].title, "alpine-standard.iso");

        let by_source = plugin
            .indexer_search_with(
                &cfg,
                &IndexerSearchRequest {
                    query: "mirror sha256".into(),
                    media_type: Some("file".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(by_source.results.len(), 1);
        assert_eq!(by_source.results[0].title, "SHA256SUMS");

        let miss = plugin
            .indexer_search_with(
                &cfg,
                &IndexerSearchRequest {
                    query: "nonexistent".into(),
                    media_type: Some("file".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert!(miss.results.is_empty());
    }

    fn offline_source() -> DirectorySource {
        DirectorySource {
            name: "Offline".into(),
            url: "http://127.0.0.1:1/".into(),
            media_type: "podcast".into(),
            label: None,
            library: true,
            max_depth: 0,
            include: None,
            cover: None,
        }
    }

    fn episode() -> AutoindexEntry {
        AutoindexEntry {
            name: "ep1.mp3".into(),
            href: "ep1.mp3".into(),
            url: "http://127.0.0.1:1/ep1.mp3".into(),
            is_dir: false,
            size_bytes: Some(123),
            modified: None,
            cover: None,
        }
    }

    #[test]
    fn a_files_version_is_what_its_listing_says_of_it_or_unknown() {
        let listed = |size, modified: Option<&str>| {
            AutoindexEntry { size_bytes: size, modified: modified.map(str::to_owned), ..episode() }.version()
        };
        let first = listed(Some(123), Some("2026-11-01 10:00"));
        assert!(first.is_some());
        assert_eq!(listed(Some(123), Some("2026-11-01 10:00")), first);
        assert_ne!(listed(Some(123), Some("2026-11-02 10:00")), first);
        assert_ne!(listed(Some(124), Some("2026-11-01 10:00")), first);
        assert_eq!(listed(Some(123), None), None, "a size alone doesn't say");
    }

    /// A plugin whose listing of the offline source was crawled `ago`.
    fn crawled(ago: Duration) -> HttpDirectory {
        let plugin = HttpDirectory::default();
        let at = Instant::now().checked_sub(ago).expect("the clock is past it");
        plugin
            .listings
            .lock()
            .expect("the listings lock is never poisoned in a test")
            .insert(listing_key(&offline_source(), DEFAULT_USER_AGENT), (at, vec![episode()]));
        plugin
    }

    #[tokio::test]
    async fn cached_listing_falls_back_to_stale_entries_when_refresh_fails() {
        let plugin = crawled(LISTING_TTL + Duration::from_secs(5));
        let got = plugin.cached_listing(&offline_source(), DEFAULT_USER_AGENT).await.unwrap();
        assert_eq!(got, vec![episode()]);
    }

    #[tokio::test]
    async fn an_old_listing_is_served_at_once_and_crawled_again_behind() {
        // The site answers once it's let.
        let site = Arc::new(tokio::sync::Semaphore::new(0));
        let let_go = site.clone();
        let page = || async move {
            drop(site.acquire().await);
            Html(r#"<a href="new.mp3">new.mp3</a>"#)
        };
        let url = format!("{}/", palantarr_sdk::testing::serve(Router::new().route("/", get(page))).await);
        let slow = DirectorySource { url, ..offline_source() };
        let plugin = HttpDirectory::default();
        let old = Instant::now().checked_sub(LISTING_TTL * 2).expect("the clock is past it");
        plugin.listings.lock().unwrap().insert(listing_key(&slow, DEFAULT_USER_AGENT), (old, vec![episode()]));

        let listed = async || {
            let files = plugin.cached_listing(&slow, DEFAULT_USER_AGENT).await.unwrap();
            files.into_iter().map(|f| f.name).collect::<Vec<_>>()
        };
        let at_once = palantarr_sdk::testing::comes("the old one, not waiting for the site", listed()).await;
        assert_eq!(at_once, [episode().name]);
        let_go.add_permits(1);
        let now = palantarr_sdk::testing::eventually(listed, |now| *now != at_once).await;
        assert_eq!(now, ["new.mp3"]);
    }

    /// Else the source would never be crawled behind an answer again.
    #[tokio::test]
    async fn a_crawl_behind_an_answer_that_panics_is_logged_and_made_again() {
        let logs = palantarr_sdk::testing::Logs::capture();
        let page = || async { Html(r#"<a href="new.mp3">new.mp3</a>"#) };
        let url = format!("{}/", palantarr_sdk::testing::serve(Router::new().route("/", get(page))).await);
        let source = DirectorySource { url, ..offline_source() };
        let plugin = HttpDirectory { http: palantarr_sdk::testing::faulty_client(), ..HttpDirectory::default() };
        let old = Instant::now().checked_sub(LISTING_TTL * 2).expect("the clock is past it");
        plugin.listings.lock().unwrap().insert(listing_key(&source, DEFAULT_USER_AGENT), (old, vec![episode()]));

        let listed = async || plugin.cached_listing(&source, DEFAULT_USER_AGENT).await.unwrap();
        assert_eq!(listed().await, [episode()]);
        let renewed = palantarr_sdk::testing::eventually(
            async || listed().await.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
            |names| names == &["new.mp3"],
        );
        assert_eq!(renewed.await, ["new.mp3"]);
        let said = logs.text();
        assert!(said.contains("the last listing stands") && said.contains(palantarr_sdk::under_way::FAULT), "{said}");
    }

    #[tokio::test]
    async fn a_listing_past_its_staleness_limit_is_a_failure_not_an_answer() {
        let plugin = crawled(STALE_MAX + Duration::from_secs(5));
        assert!(plugin.cached_listing(&offline_source(), DEFAULT_USER_AGENT).await.is_err());
    }

    #[test]
    fn a_crawl_evicts_listings_past_their_staleness_limit() {
        let plugin = crawled(STALE_MAX + Duration::from_secs(5));
        plugin.keep_listing("fresh".into(), vec![]);
        let keys: Vec<String> = plugin.listings.lock().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["fresh"]);
    }
}
