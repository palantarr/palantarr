//! palantarr-plugin-youtube-integration: subscribes to YouTube channels via
//! official public Atom RSS feeds (`https://www.youtube.com/feeds/videos.xml?channel_id={id}`),
//! with no API key and no HTML scraping; with one, searches all of YouTube
//! through its Data API (`search.list`, `videos.list`).
//!
//! Declares the `video` media type (`Library`, `Calendar`, `Search`, `Lookup`,
//! `Request`), offers `discover` (`recent` uploads), and hands off requested
//! videos to brokered `download.submit` (tag `"media-page"`). A video's
//! thumbnail is streamed from YouTube's through `/v1/images` (`video/<id>`).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, BrokerRequest, CalendarEntry, CalendarQuery, CheckOutcome,
    DiscoverItem, DiscoverList, DiscoverRequest, Discovered, DispatchMode, Doc, Field, FieldKind, ImageSize, Item,
    ItemRef, LastGood, LibraryQuery, Manifest, MediaType, NeededCapability, OfferedCapability, PluginCheck,
    RequestOutcome, RequestStatus, SearchQuery, SearchResult, Setting, SettingKind, http, image_ref,
    plugin::{required_text, text},
    runtime::{self, ImageResponse, Plugin, PluginError},
    service,
};
use palantarr_xml::Element;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ID: &str = "youtube-integration";
pub const VIDEO: &str = "video";
/// The `external_ids` scheme of a video's id: only this plugin names it.
pub const YOUTUBE: &str = "youtube";
const DEFAULT_FEED_BASE: &str = "https://www.youtube.com/feeds/videos.xml";
/// YouTube's Data API v3, which global search and a lookup by id ask with
/// an API key.
const DEFAULT_API_BASE: &str = "https://www.googleapis.com/youtube/v3";
/// How many videos one Data API search answers with.
const SEARCH_LIMIT: usize = 15;
/// Where YouTube serves its videos' thumbnails (`/vi/<id>/hqdefault.jpg`,
/// the one a feed names).
const DEFAULT_THUMBNAIL_BASE: &str = "https://i.ytimg.com";
/// The image reference a video's thumbnail is named by: `video/<id>`.
const THUMBNAIL_REF: &str = "video/";
const DEFAULT_USER_AGENT: &str = "palantarr-youtube-integration/0.1";
/// How long a channel's feed, once read, answers for it: YouTube's feeds
/// change slowly, and every library, calendar and search would read them.
const FEED_TTL: std::time::Duration = std::time::Duration::from_secs(600);
/// How long it still does while YouTube's feeds fail.
const FEED_KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// How many channels' feeds: more than an admin lists.
const FEEDS_KEPT: usize = 300;
/// The waits before asking again for a feed YouTube couldn't give (a 429
/// or a 5xx: its feeds answer 503 now and then), within a fan-out's time.
const FEED_RETRIES: [std::time::Duration; 2] =
    [std::time::Duration::from_millis(300), std::time::Duration::from_millis(1200)];

const VIDEO_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='4' width='20' height='16' rx='2'/%3E%3Cpolygon points='10 9 15 12 10 15 10 9'/%3E%3C/svg%3E";

/// One configured YouTube channel subscription.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub name: String,
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl ChannelConfig {
    pub fn from_value(v: &Value) -> Result<Self, PluginError> {
        let name = required_text(v, "name", "channel name")?.to_owned();
        let channel_id = required_text(v, "channel_id", "channel_id")?.to_owned();
        if !channel_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
            return Err(PluginError::BadRequest(format!("invalid YouTube channel_id {channel_id:?}")));
        }
        let label = text(v, "label").map(str::to_owned);
        let enabled = v.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        Ok(Self { name, channel_id, label, enabled })
    }
}

/// Resolved runtime configuration for YouTube integration.
#[derive(Clone, Debug)]
pub struct YouTubeConfig {
    pub channels: Vec<ChannelConfig>,
    pub user_agent: String,
    pub feed_base_url: String,
    pub api_base_url: String,
    /// The Data API's key: without one, nothing is asked of it.
    pub api_key: Option<String>,
    pub thumbnail_base_url: String,
}

impl Default for YouTubeConfig {
    fn default() -> Self {
        Self {
            channels: vec![],
            user_agent: DEFAULT_USER_AGENT.into(),
            feed_base_url: DEFAULT_FEED_BASE.into(),
            api_base_url: DEFAULT_API_BASE.into(),
            api_key: None,
            thumbnail_base_url: DEFAULT_THUMBNAIL_BASE.into(),
        }
    }
}

impl YouTubeConfig {
    pub fn now() -> Self {
        let s = runtime::settings();
        let channels = s
            .list("channels")
            .map(|entries| entries.iter().filter_map(|e| ChannelConfig::from_value(e).ok()).collect())
            .unwrap_or_default();
        let user_agent = s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned();
        let api_key = s.text("apiKey").map(str::to_owned);
        let at = |id: &str, default: &str| s.text(id).unwrap_or(default).trim_end_matches('/').to_owned();
        Self {
            channels,
            user_agent,
            feed_base_url: at("feedUrl", DEFAULT_FEED_BASE),
            api_base_url: at("apiUrl", DEFAULT_API_BASE),
            api_key,
            thumbnail_base_url: at("thumbnailUrl", DEFAULT_THUMBNAIL_BASE),
        }
    }
}

/// One parsed video entry from a YouTube Atom XML feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YouTubeVideo {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub published_at: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// YouTube channels source plugin.
#[derive(Clone)]
pub struct YouTube {
    http: http::Client,
    /// Each channel's feed as last read, by its URL; a failure isn't kept.
    feeds: LastGood<String, Vec<YouTubeVideo>>,
}

impl Default for YouTube {
    fn default() -> Self {
        Self::reading_every(FEED_TTL)
    }
}

impl YouTube {
    /// One asking for a channel's feed again after `fresh_for`.
    pub fn reading_every(fresh_for: std::time::Duration) -> Self {
        Self { http: http::Client::default(), feeds: LastGood::new(fresh_for, FEED_KEPT_FOR, FEEDS_KEPT) }
    }

    /// Tests the channel setting `entry` by reading its feed under `cfg`.
    pub async fn test_channel_with(&self, cfg: &YouTubeConfig, entry: &Value) -> Result<CheckOutcome, PluginError> {
        let ch = ChannelConfig::from_value(entry)?;
        Ok(match self.fetch_channel_feed(cfg, &ch).await {
            Ok(videos) => {
                CheckOutcome::ok(format!("Feed reachable for {} ({} recent video(s))", ch.name, videos.len()))
            }
            Err(e) => CheckOutcome::failed(e.to_string()),
        })
    }

    async fn fetch_channel_feed(
        &self,
        cfg: &YouTubeConfig,
        ch: &ChannelConfig,
    ) -> Result<Vec<YouTubeVideo>, PluginError> {
        let url = feed_url(cfg, ch);
        let mut waits = FEED_RETRIES.iter();
        let (status, body) = loop {
            let resp = self
                .http
                .get(&url)
                .header("User-Agent", &cfg.user_agent)
                .send()
                .await
                .map_err(|e| PluginError::Upstream(format!("channel {} feed failed: {e}", ch.name)))?;
            let status = resp.status();
            match waits.next() {
                Some(wait) if matches!(status, 429 | 500..=599) => {
                    tracing::info!(channel = %ch.name, status, "YouTube couldn't give the feed just now: asking again");
                    runtime::sleep(*wait).await;
                }
                _ => break (status, resp.text()),
            }
        };
        if !(200..300).contains(&status) {
            return Err(PluginError::Upstream(format!("channel {} feed returned HTTP {status}", ch.name)));
        }
        parse_atom_feed(&body, &ch.name)
            .map_err(|e| PluginError::Upstream(format!("channel {} feed is malformed: {e}", ch.name)))
    }

    /// `ch`'s feed: as read within [`FEED_TTL`], or read now; if that fails,
    /// the last one of [`FEED_KEPT_FOR`].
    async fn kept_feed(&self, cfg: &YouTubeConfig, ch: &ChannelConfig) -> Result<Vec<YouTubeVideo>, PluginError> {
        let url = feed_url(cfg, ch);
        self.feeds.get_or(url, &format!("channel {}", ch.name), self.fetch_channel_feed(cfg, ch)).await
    }

    pub async fn fetch_all_videos(
        &self,
        cfg: &YouTubeConfig,
    ) -> Result<Vec<(YouTubeVideo, Option<String>)>, PluginError> {
        let enabled: Vec<&ChannelConfig> = cfg.channels.iter().filter(|c| c.enabled).collect();
        let mut all = Vec::new();
        let mut last_err = None;
        let mut any_ok = false;

        for ch in &enabled {
            match self.kept_feed(cfg, ch).await {
                Ok(videos) => {
                    any_ok = true;
                    for v in videos {
                        all.push((v, ch.label.clone()));
                    }
                }
                Err(e) => {
                    tracing::warn!("{e}");
                    last_err = Some(e);
                }
            }
        }
        if !any_ok
            && !enabled.is_empty()
            && let Some(e) = last_err
        {
            return Err(e);
        }
        all.sort_by(|a, b| b.0.published_at.cmp(&a.0.published_at));
        Ok(all)
    }

    pub async fn library_with(&self, cfg: &YouTubeConfig, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(VIDEO) {
            return Ok(vec![]);
        }
        let videos = self.fetch_all_videos(cfg).await?;
        Ok(videos.into_iter().map(|(v, label)| video_to_item(&v, label.as_deref())).collect())
    }

    pub async fn calendar_with(
        &self,
        cfg: &YouTubeConfig,
        q: CalendarQuery,
    ) -> Result<Vec<CalendarEntry>, PluginError> {
        let videos = self.fetch_all_videos(cfg).await?;
        let mut entries = Vec::new();
        for (v, _) in videos {
            let Some(at) = parse_published_dt(&v.published_at) else {
                continue;
            };
            if at.date_naive() < q.start || at.date_naive() > q.end {
                continue;
            }
            entries.push(CalendarEntry {
                id: v.video_id.clone(),
                media_type: VIDEO.into(),
                title: v.title.clone(),
                subtitle: Some(v.channel.clone()),
                label: "Upload".into(),
                at,
                all_day: false,
                available: true,
                image: thumbnail_ref(&v),
                link: Some(v.url.clone()),
                content_rating: None,
                external_ids: BTreeMap::from([(YOUTUBE.into(), v.video_id.clone())]),
            });
        }
        Ok(entries)
    }

    /// Videos from the followed channels' feeds that match `q`, then, with
    /// an API key, YouTube's own search for it: what either found, the
    /// other's failure logged; only failures, them.
    pub async fn search_with(&self, cfg: &YouTubeConfig, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(VIDEO) {
            return Ok(vec![]);
        }
        let mut found = Vec::new();
        let mut failures = Vec::new();
        match self.fetch_all_videos(cfg).await {
            Ok(videos) => found.extend(
                videos
                    .into_iter()
                    .filter(|(v, _)| q.matches(&[Some(&v.title), Some(&v.channel), v.description.as_deref()])),
            ),
            Err(e) => failures.push(e),
        }
        let typed = q.q.trim();
        if let Some(key) = cfg.api_key.as_deref()
            && !typed.is_empty()
            && palantarr_sdk::outbound::http_scheme(typed).is_none()
        {
            let limit = SEARCH_LIMIT.to_string();
            let ask = [("part", "snippet"), ("type", "video"), ("maxResults", limit.as_str()), ("q", typed)];
            match self.data_api(cfg, key, "search", &ask).await {
                Ok(videos) => found.extend(videos.into_iter().map(|v| (v, None))),
                Err(e) => failures.push(e),
            }
        }
        let mut seen = std::collections::HashSet::new();
        found.retain(|(v, _)| seen.insert(v.video_id.clone()));
        let found = answered(found, &failures)?;
        Ok(found
            .into_iter()
            .map(|(v, label)| SearchResult { item: video_to_item(&v, label.as_deref()), in_library: false })
            .collect())
    }

    /// The video `id`, from the followed channels' feeds, else (with an API
    /// key) from YouTube's `videos.list`; `None` if neither has it, an
    /// error if neither could say.
    pub async fn item_with(&self, cfg: &YouTubeConfig, id: &str) -> Result<Option<Item>, PluginError> {
        let mut failures = Vec::new();
        match self.fetch_all_videos(cfg).await {
            Ok(videos) => {
                if let Some((v, label)) = videos.into_iter().find(|(v, _)| v.video_id == id) {
                    return Ok(Some(video_to_item(&v, label.as_deref())));
                }
            }
            Err(e) => failures.push(e),
        }
        let looked_up = match cfg.api_key.as_deref() {
            Some(key) if is_video_id(id) => {
                self.data_api(cfg, key, "videos", &[("part", "snippet"), ("id", id)]).await.unwrap_or_else(|e| {
                    failures.push(e);
                    vec![]
                })
            }
            _ => vec![],
        };
        Ok(answered(looked_up, &failures)?.first().map(|v| video_to_item(v, None)))
    }

    /// YouTube's Data API `method` asked `query` with `key` (in a header,
    /// never the URL), its videos.
    async fn data_api(
        &self,
        cfg: &YouTubeConfig,
        key: &str,
        method: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<YouTubeVideo>, PluginError> {
        let failed = |why: String| PluginError::Upstream(format!("YouTube Data API {method}: {why}"));
        let resp = self
            .http
            .get(format!("{}/{method}", cfg.api_base_url.trim_end_matches('/')))
            .query_pairs(query)
            .header("x-goog-api-key", key)
            .header("User-Agent", &cfg.user_agent)
            .send()
            .await
            .map_err(|e| failed(e.to_string()))?;
        let answer: Option<Value> = serde_json::from_str(&resp.text()).ok();
        if !resp.is_success() {
            let why = answer.as_ref().and_then(|a| a.pointer("/error/message")).and_then(Value::as_str);
            return Err(failed(format!(
                "returned HTTP {}{}",
                resp.status(),
                why.map(|w| format!(" ({w})")).unwrap_or_default()
            )));
        }
        parse_data_api(&answer.ok_or_else(|| failed("answered with something other than JSON".into()))?).map_err(failed)
    }

    pub async fn request_with(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        if item.media_type != VIDEO {
            return Err(PluginError::BadRequest(format!("youtube-integration only handles media_type {VIDEO:?}")));
        }
        let vid = item.item_id.trim();
        if !is_video_id(vid) {
            return Err(PluginError::BadRequest(format!("invalid YouTube video id {vid:?}")));
        }
        let watch_url = watch_url(vid);

        if let Some(h) = runtime::host() {
            let broker = h
                .call_capability(
                    &BrokerRequest::new(service::DOWNLOAD_SUBMIT)
                        .media_type(VIDEO)
                        .tag(palantarr_sdk::protocol::MEDIA_PAGE)
                        .payload(json!({
                            "url": watch_url,
                            "name": vid,
                            "media_type": VIDEO,
                        })),
                )
                .await;
            if let Ok(resp) = broker
                && let Some(ans) = resp.answers.into_iter().next()
            {
                let dl_id = ans.payload.get("id").and_then(Value::as_str).unwrap_or("queued");
                return Ok(RequestOutcome {
                    status: RequestStatus::Requested,
                    message: Some(format!("Submitted to yt-dlp downloader ({dl_id})")),
                });
            }
        }

        Ok(RequestOutcome {
            status: RequestStatus::Requested,
            message: Some(format!("Video URL ready for download: {watch_url}")),
        })
    }

    pub async fn discover_with(&self, cfg: &YouTubeConfig, payload: Value) -> Result<Value, PluginError> {
        let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        if !req.wants_media(VIDEO) || !req.wants_list("recent") {
            return Ok(json!(Discovered::default()));
        }
        let limit = req.limit_or(15, 50);
        let videos = self.fetch_all_videos(cfg).await?;
        let items = videos
            .into_iter()
            .take(limit)
            .map(|(v, _)| DiscoverItem {
                image: thumbnail_ref(&v),
                year: palantarr_sdk::year_of(&v.published_at),
                external_ids: BTreeMap::from([(YOUTUBE.to_owned(), v.video_id.clone())]),
                id: v.video_id,
                media_type: VIDEO.into(),
                title: v.title,
                subtitle: Some(v.channel),
                in_library: true,
                link: Some(v.url),
                overview: v.description,
                content_rating: None,
            })
            .collect();
        Ok(json!(Discovered {
            lists: vec![DiscoverList { id: "recent".into(), label: "Recent YouTube uploads".into(), items }],
            ..Default::default()
        }))
    }

    /// A video's thumbnail, for `video/<id>`, as YouTube serves it; `None`
    /// for another reference.
    pub async fn image_with(&self, cfg: &YouTubeConfig, reference: &str) -> Result<Option<ImageResponse>, PluginError> {
        let Some(url) = thumbnail_url(&cfg.thumbnail_base_url, reference) else {
            return Ok(None);
        };
        let resp =
            self.http.get(url).header("User-Agent", &cfg.user_agent).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }

    pub async fn check_channels_with(&self, cfg: &YouTubeConfig) -> CheckOutcome {
        let enabled: Vec<&ChannelConfig> = cfg.channels.iter().filter(|c| c.enabled).collect();
        if enabled.is_empty() {
            return CheckOutcome::ok("no enabled YouTube channels configured yet");
        }
        let mut ok_count = 0usize;
        let mut video_count = 0usize;
        let mut errs = Vec::new();
        for ch in &enabled {
            match self.fetch_channel_feed(cfg, ch).await {
                Ok(videos) => {
                    ok_count += 1;
                    video_count += videos.len();
                }
                Err(e) => errs.push(format!("{}: {e}", ch.name)),
            }
        }
        if errs.is_empty() {
            CheckOutcome::ok(format!("{ok_count} YouTube channel feed(s) reachable ({video_count} recent video(s))"))
        } else {
            CheckOutcome::failed(format!("{ok_count}/{} feeds ok; errors: {}", enabled.len(), errs.join("; ")))
        }
    }
}

#[async_trait]
impl Plugin for YouTube {
    fn manifest(&self) -> Manifest {
        let mut mt = MediaType::new(VIDEO, "Videos").icon(VIDEO_ICON).browsed_by("channel");
        mt.fields = vec![
            Field::new("channel", "Channel", FieldKind::Enum),
            Field::new("published_at", "Published", FieldKind::Date),
            Field::new("video_id", "Video ID", FieldKind::Text),
        ];
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Source],
            id: ID.into(),
            name: "YouTube".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![mt],
            offers: vec![OfferedCapability::new(service::LIBRARY).everyones(), OfferedCapability::new(service::CALENDAR), OfferedCapability::new(service::SEARCH), OfferedCapability::new(service::LOOKUP), OfferedCapability::new(service::REQUEST), OfferedCapability::new(service::DISCOVER).media_type(VIDEO), OfferedCapability::new(service::ARTWORK).media_type(VIDEO)],
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec![YOUTUBE.into()],
            allowed_hosts: vec!["www.youtube.com".into(), "i.ytimg.com".into(), "www.googleapis.com".into()],
            needs: vec![
                NeededCapability::new(service::DOWNLOAD_SUBMIT)
                    .required()
                    .mode(DispatchMode::One)
                    .reason("Hand off requested YouTube videos to yt-dlp-integration."),
            ],
            settings: vec![
                Setting::new("channels", "YouTube channels", SettingKind::List)
            .example("[{\"name\":\"Blender Studio\",\"channel_id\":\"UCWWybvw9jnpOdJq_6wTHryA\",\"label\":\"Open Movies\",\"enabled\":true}]")
                    .describe("YouTube channels to follow via official Atom RSS feeds.")
                    .fields(vec![
                        Setting::new("name", "Channel name", SettingKind::Text)
                            .required()
                            .describe("Display name (e.g. Blender Studio)"),
                        Setting::new("channel_id", "Channel ID", SettingKind::Text)
                            .required()
                            .describe("YouTube UC... channel ID (e.g. UCWWybvw9jnpOdJq_6wTHryA)"),
                        Setting::new("label", "Category / label", SettingKind::Text)
                            .describe("Optional grouping label"),
                        Setting::new("enabled", "Enabled", SettingKind::Bool)
                            .default_value(true)
                            .describe("Whether to poll this channel's Atom feed"),
                    ])
                    .testable(),
                Setting::new("userAgent", "User-Agent", SettingKind::Text)
                    .default_value(DEFAULT_USER_AGENT)
                    .describe("Generic HTTP User-Agent sent when fetching YouTube Atom feeds"),
                Setting::new("apiKey", "YouTube Data API key", SettingKind::Secret).describe(
                    "Optional YouTube Data API v3 key: with one, search finds videos across YouTube, not only the followed channels",
                ),
                Setting::new("feedUrl", "Feeds URL", SettingKind::Url)
                    .default_value(DEFAULT_FEED_BASE)
                    .describe("Where channels' Atom feeds are"),
                Setting::new("apiUrl", "Data API URL", SettingKind::Url)
                    .default_value(DEFAULT_API_BASE)
                    .describe("Where YouTube's Data API is"),
                Setting::new("thumbnailUrl", "Thumbnails URL", SettingKind::Url)
                    .default_value(DEFAULT_THUMBNAIL_BASE)
                    .describe("Where videos' thumbnails are"),
            ],
            checks: vec![PluginCheck { id: "channels".into(), label: "YouTube channel feeds".into() }],
            docs: vec![Doc::operating("YouTube", "YouTube follows the channels your administrator has set up and shows their uploads as Videos."), Doc::administering(
                "YouTube",
                "Subscribe to YouTube channels via official Atom RSS feeds, search YouTube with a Data API key, and send requested videos to yt-dlp.",
            )],
            ..Default::default()
        }
    }

    async fn library(&self, query: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.library_with(&YouTubeConfig::now(), query).await
    }

    async fn calendar(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.calendar_with(&YouTubeConfig::now(), query).await
    }

    async fn search(&self, query: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.search_with(&YouTubeConfig::now(), query).await
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != VIDEO {
            return Ok(None);
        }
        self.item_with(&YouTubeConfig::now(), id).await
    }

    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_with(item).await
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req.covers(YOUTUBE, |id| is_video_id(id).then(|| image_ref(format!("{THUMBNAIL_REF}{id}")))))
    }

    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.image_with(&YouTubeConfig::now(), reference).await
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "channels" => Ok(self.check_channels_with(&YouTubeConfig::now()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        if id != "channels" {
            return Err(PluginError::Unsupported);
        }
        self.test_channel_with(&YouTubeConfig::now(), &entry).await
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DISCOVER => self.discover_with(&YouTubeConfig::now(), payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(YouTube, YouTube::default());

/// Parses an official YouTube channel Atom XML feed into [`YouTubeVideo`] records.
pub fn parse_atom_feed(xml: &str, fallback_channel: &str) -> Result<Vec<YouTubeVideo>, String> {
    let doc = palantarr_xml::parse(xml).map_err(|e| e.to_string())?;
    let text = |el: &Element, name: &str| el.find(name).map(|e| e.text().trim().to_owned());
    Ok(doc
        .descendants()
        .filter(|e| e.name == "entry")
        .filter_map(|entry| {
            let video_id = text(entry, "yt:videoId")
                .or_else(|| text(entry, "id").and_then(|s| s.strip_prefix("yt:video:").map(str::to_owned)))
                .filter(|s| !s.is_empty())?;
            let title = text(entry, "title").unwrap_or_else(|| video_id.clone());
            let channel =
                entry.find("author").and_then(|a| text(a, "name")).unwrap_or_else(|| fallback_channel.to_owned());
            let published_at = text(entry, "published").unwrap_or_default();
            let description = text(entry, "media:description").filter(|s| !s.is_empty());
            let thumbnail = entry.find("media:thumbnail").and_then(|t| t.attr("url")).map(str::to_owned);
            let url = entry
                .descendants()
                .filter(|e| e.name == "link" && e.attr("rel").is_none_or(|r| r == "alternate"))
                .find_map(|l| l.attr("href"))
                .map_or_else(|| watch_url(&video_id), str::to_owned);
            Some(YouTubeVideo { video_id, title, channel, published_at, url, thumbnail, description })
        })
        .collect())
}

/// What `found` from a plugin's sources, beside the `failures` of the
/// rest, answers: what was found, each failure logged; with nothing found,
/// the failures.
fn answered<T>(found: Vec<T>, failures: &[PluginError]) -> Result<Vec<T>, PluginError> {
    for e in failures {
        tracing::warn!("{e}");
    }
    if found.is_empty() && !failures.is_empty() {
        return Err(PluginError::Upstream(failures.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")));
    }
    Ok(found)
}

/// Where YouTube plays the video `id`.
fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// Whether `id` is a video id: letters, digits, `-` and `_`.
fn is_video_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// A video's thumbnail, when its feed names one, as its own image
/// reference: streamed, never linked.
fn thumbnail_ref(v: &YouTubeVideo) -> Option<String> {
    v.thumbnail.as_ref().map(|_| image_ref(format!("{THUMBNAIL_REF}{}", v.video_id)))
}

/// Where YouTube's thumbnails at `base` keep the one `reference` names;
/// `None` for another reference.
fn thumbnail_url(base: &str, reference: &str) -> Option<String> {
    let id = reference.strip_prefix(THUMBNAIL_REF).filter(|id| is_video_id(id))?;
    Some(format!("{}/vi/{id}/hqdefault.jpg", base.trim_end_matches('/')))
}

/// `ch`'s feed's URL under `cfg`.
fn feed_url(cfg: &YouTubeConfig, ch: &ChannelConfig) -> String {
    let sep = if cfg.feed_base_url.contains('?') { "&" } else { "?" };
    format!("{}{sep}channel_id={}", cfg.feed_base_url, ch.channel_id)
}

fn video_to_item(v: &YouTubeVideo, label: Option<&str>) -> Item {
    let mut fields = BTreeMap::new();
    fields.insert("channel".into(), json!(v.channel));
    fields.insert("published_at".into(), json!(v.published_at));
    fields.insert("video_id".into(), json!(v.video_id));
    if let Some(lbl) = label {
        fields.insert("label".into(), json!(lbl));
    }
    Item {
        id: v.video_id.clone(),
        media_type: VIDEO.into(),
        title: v.title.clone(),
        subtitle: Some(v.channel.clone()),
        overview: v.description.clone(),
        image: thumbnail_ref(v),
        link: Some(v.url.clone()),
        available: false,
        external_ids: BTreeMap::from([(YOUTUBE.into(), v.video_id.clone())]),
        fields,
        ..Default::default()
    }
}

fn parse_published_dt(ts: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(ts.trim()).ok().map(|dt| dt.with_timezone(&Utc))
}

/// The videos in a YouTube Data API answer: `search.list`'s (each
/// `id.videoId`) or `videos.list`'s (each `id`), titles and text unescaped
/// (the API sends them HTML-escaped); anything else listed is skipped. An
/// error if it lists nothing.
pub fn parse_data_api(answer: &Value) -> Result<Vec<YouTubeVideo>, String> {
    let items = answer.get("items").and_then(Value::as_array).ok_or("the answer lists no items")?;
    Ok(items
        .iter()
        .filter_map(|it| {
            let id = it
                .pointer("/id/videoId")
                .or_else(|| it.get("id"))
                .and_then(Value::as_str)
                .filter(|id| is_video_id(id))?;
            let snippet = it.get("snippet")?;
            let text = |key: &str| {
                snippet
                    .get(key)
                    .and_then(Value::as_str)
                    .map(|t| palantarr_xml::unescape(t.trim()))
                    .filter(|t| !t.is_empty())
            };
            let thumbnail = ["high", "medium", "default"]
                .iter()
                .find_map(|size| snippet.pointer(&format!("/thumbnails/{size}/url")).and_then(Value::as_str))
                .map(str::to_owned);
            Some(YouTubeVideo {
                video_id: id.to_owned(),
                title: text("title")?,
                channel: text("channelTitle").unwrap_or_default(),
                published_at: text("publishedAt").unwrap_or_default(),
                url: watch_url(id),
                thumbnail,
                description: text("description"),
            })
        })
        .take(SEARCH_LIMIT)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid() {
        let p = YouTube::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.media_types.len(), 1);
        assert_eq!(m.media_types[0].id, VIDEO);
        assert!(p.doc_file("README.md").is_some());
        assert_eq!(m.allowed_hosts, ["www.youtube.com", "i.ytimg.com", "www.googleapis.com"]);
    }

    #[test]
    fn data_api_corpus_matches_expected() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            answer: Value,
            #[serde(default)]
            expect_error: bool,
            #[serde(default)]
            expected: Vec<YouTubeVideo>,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/search_corpus.json")).unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let got = parse_data_api(&case.answer);
            if case.expect_error {
                assert!(got.is_err(), "corpus case {} expected an error, got {got:?}", case.name);
            } else {
                assert_eq!(got, Ok(case.expected), "corpus case {}", case.name);
            }
        }
    }

    #[test]
    fn atom_corpus_matches_expected() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            xml: String,
            #[serde(default)]
            expect_error: bool,
            #[serde(default)]
            expected: Vec<YouTubeVideo>,
        }
        let raw = include_str!("../tests/atom_corpus.json");
        let cases: Vec<Case> = serde_json::from_str(raw).unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let got = parse_atom_feed(&case.xml, "Fallback");
            if case.expect_error {
                assert!(got.is_err(), "corpus case {} expected an error, got {got:?}", case.name);
            } else {
                assert_eq!(got, Ok(case.expected), "corpus case {}", case.name);
            }
        }
    }
}
