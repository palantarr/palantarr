//! palantarr-plugin-mangadex-integration: the MangaDex catalogue
//! (`https://api.mangadex.org`, no key) for comics.
//!
//! A [`Catalogue`]: `catalogue.search` and `catalogue.lookup` for `comic`, a manga's
//! title, aliases, year, overview, genres, the ids its links name, and,
//! looked up, the volumes and chapters MangaDex lists. Covers are streamed
//! from MangaDex's covers server through `GET /v1/images/cover/...`, never
//! kept. MangaDex asking palantarr to slow down (HTTP 429) is honoured: it
//! isn't asked again until the time it gives.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use chrono::{DateTime, Duration, TimeZone, Utc};
use palantarr_catalogue::{Catalogue, image_kept, manifest};
use palantarr_sdk::sync::Locked as _;
use palantarr_sdk::{
    CatalogueLookupRequest, CatalogueTitle, CheckOutcome, ContentRating, Doc, Field, FieldKind, FieldOption, ImageSize,
    ItemPart, Manifest, MediaType, PluginCheck, Setting, SettingKind, TitleAlias,
    catalogue_cache::{self, CatalogueCache},
    http,
    integration::{Configured, Integration},
    runtime::{self, ImageResponse, PluginError},
};
use palantarr_titles::{ids::is_uuid, media_type::COMIC};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

pub const ID: &str = "mangadex-integration";
/// The `external_ids` key of a MangaDex id.
pub use palantarr_titles::scheme::MANGADEX;
/// The `external_ids` keys of two catalogues a manga links: only this
/// plugin names them.
pub const MANGAUPDATES: &str = "mangaupdates";
pub const KITSU: &str = "kitsu";

const DEFAULT_API: &str = "https://api.mangadex.org";
const DEFAULT_COVERS: &str = "https://uploads.mangadex.org";
const DEFAULT_USER_AGENT: &str = "palantarr-mangadex-integration/0.1";
const DEFAULT_RATINGS: &str = "safe,suggestive";
const RATINGS: [(&str, &str); 4] =
    [("safe", "Safe"), ("suggestive", "Suggestive"), ("erotica", "Erotica"), ("pornographic", "Pornographic")];
const SITE: &str = "https://mangadex.org/title";
/// How long to wait when MangaDex says to and not until when.
const BACK_OFF_SECS: i64 = 60;

/// The ids a manga's `links` name, by the scheme palantarr shares them as.
const LINKED: [(&str, &str); 4] = [
    ("al", palantarr_titles::scheme::ANILIST),
    ("mal", palantarr_titles::scheme::MYANIMELIST),
    ("mu", MANGAUPDATES),
    ("kt", KITSU),
];

/// Alternative titles kept as aliases, besides the original language's.
const ALIAS_LANGUAGES: [&str; 4] = ["en", "ja-ro", "ko-ro", "zh-ro"];

#[derive(Clone, Debug)]
pub struct Config {
    pub api_url: String,
    pub covers_url: String,
    pub user_agent: String,
    /// MangaDex's content ratings searched.
    pub content_ratings: Vec<String>,
    pub cache_ttl_hours: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_url: DEFAULT_API.into(),
            covers_url: DEFAULT_COVERS.into(),
            user_agent: DEFAULT_USER_AGENT.into(),
            content_ratings: content_ratings(DEFAULT_RATINGS),
            cache_ttl_hours: catalogue_cache::DEFAULT_TTL_HOURS,
        }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            api_url: s.url("apiUrl").unwrap_or(DEFAULT_API).trim_end_matches('/').to_owned(),
            covers_url: s.url("coversUrl").unwrap_or(DEFAULT_COVERS).trim_end_matches('/').to_owned(),
            user_agent: s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned(),
            content_ratings: content_ratings(s.text("contentRatings").unwrap_or(DEFAULT_RATINGS)),
            cache_ttl_hours: catalogue_cache::ttl_hours(&s),
        }
    }
}

/// The ratings `contentRatings` names, as its options are written.
pub fn content_ratings(text: &str) -> Vec<String> {
    text.split(',').map(str::to_owned).collect()
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("apiUrl", "MangaDex API URL", SettingKind::Url)
            .default_value(DEFAULT_API)
            .describe("MangaDex's API"),
        Setting::new("coversUrl", "MangaDex covers URL", SettingKind::Url)
            .default_value(DEFAULT_COVERS)
            .describe("MangaDex's covers server"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("Generic User-Agent sent with MangaDex requests (MangaDex requires one)"),
        Setting::new("contentRatings", "Content ratings", SettingKind::Text)
            .options(RATINGS)
            .several()
            .default_value(DEFAULT_RATINGS)
            .describe("The MangaDex content ratings searched"),
        catalogue_cache::ttl_setting("manga", "MangaDex"),
    ]
}

// ── MangaDex's answers ───────────────────────────────────────────────────────

/// A map of strings, or none: MangaDex writes an empty map as `[]`, and
/// some as `null`.
fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect(),
        _ => BTreeMap::new(),
    })
}

#[derive(Debug, Default, Deserialize)]
struct Found {
    #[serde(default)]
    data: Vec<Manga>,
}

#[derive(Debug, Deserialize)]
struct Entity {
    data: Manga,
}

#[derive(Debug, Default, Deserialize)]
struct Manga {
    id: String,
    #[serde(default)]
    attributes: Attributes,
    #[serde(default)]
    relationships: Vec<Related>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attributes {
    #[serde(default, deserialize_with = "strings")]
    title: BTreeMap<String, String>,
    #[serde(default)]
    alt_titles: Vec<Value>,
    #[serde(default, deserialize_with = "strings")]
    description: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "strings")]
    links: BTreeMap<String, String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    last_volume: Option<String>,
    #[serde(default)]
    last_chapter: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    content_rating: Option<String>,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    tags: Vec<Tag>,
}

#[derive(Debug, Default, Deserialize)]
struct Tag {
    #[serde(default)]
    attributes: TagAttributes,
}

#[derive(Debug, Default, Deserialize)]
struct TagAttributes {
    #[serde(default, deserialize_with = "strings")]
    name: BTreeMap<String, String>,
    #[serde(default)]
    group: String,
}

#[derive(Debug, Default, Deserialize)]
struct Related {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    attributes: Option<Value>,
}

impl Manga {
    /// The names of those related to it as `kind` (`author`, `artist`), each
    /// once: named only where MangaDex was asked to include them.
    fn named(&self, kind: &str) -> Vec<&str> {
        let related = self.relationships.iter().filter(|r| r.kind == kind);
        palantarr_sdk::distinct(related.filter_map(|r| r.attributes.as_ref()?.get("name")?.as_str()))
    }
}

/// What a manga is asked with: its cover, and who wrote and drew it.
const INCLUDES: [(&str, &str); 3] = [("includes[]", "cover_art"), ("includes[]", "author"), ("includes[]", "artist")];

// ── Mapping ──────────────────────────────────────────────────────────────────

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// What a manga is called in its original language: manga, manhwa, manhua,
/// else a comic.
fn format_of(original_language: Option<&str>) -> &'static str {
    match original_language {
        Some("ja") => "manga",
        Some("ko") => "manhwa",
        Some("zh" | "zh-hk") => "manhua",
        _ => "comic",
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Its description without the links MangaDex adds below a `---` rule.
fn overview(description: &BTreeMap<String, String>) -> Option<String> {
    let text = description.get("en")?;
    let body = text.lines().take_while(|l| l.trim() != "---").collect::<Vec<_>>().join("\n");
    Some(body.trim().to_owned()).filter(|b| !b.is_empty())
}

/// A volume's or chapter's count as MangaDex writes it (`"3"`, `"10.5"`), as a number.
fn count(written: Option<&str>) -> Option<Value> {
    let n: f64 = written?.trim().parse().ok().filter(|n: &f64| n.is_finite() && *n > 0.0)?;
    Some(if n.fract() == 0.0 { json!(n as u64) } else { json!(n) })
}

/// How MangaDex rates a manga, and the youngest age that suits: 18 for
/// `erotica` and `pornographic`, 16 for `suggestive`, none said for `safe`.
fn rating_of(written: Option<&str>) -> Option<ContentRating> {
    let rating = written.map(str::trim).filter(|r| !r.is_empty())?;
    let min_age = match rating {
        "erotica" | "pornographic" => Some(18),
        "suggestive" => Some(16),
        _ => None,
    };
    ContentRating::of(Some(capitalised(rating)), min_age)
}

fn title_of(m: Manga) -> CatalogueTitle {
    let credits: Vec<(&str, Vec<String>)> = [("author", "author"), ("artist", "artist")]
        .into_iter()
        .map(|(field, kind)| (field, m.named(kind).into_iter().map(str::to_owned).collect()))
        .collect();
    let a = m.attributes;
    let alt: Vec<(String, String)> = a
        .alt_titles
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|o| o.iter().filter_map(|(lang, t)| Some((lang.clone(), t.as_str()?.trim().to_owned()))))
        .filter(|(_, t)| !t.is_empty())
        .collect();
    let main = a
        .title
        .get_key_value("en")
        .or_else(|| a.title.iter().next())
        .map(|(lang, t)| (lang.clone(), t.trim().to_owned()))
        .unwrap_or_default();
    // English, else the main title.
    let title = match a.title.contains_key("en") {
        true => main.1.clone(),
        false => alt.iter().find(|(lang, _)| lang == "en").map(|(_, t)| t.clone()).unwrap_or(main.1.clone()),
    };
    let original = a.original_language.as_deref();
    let mut aliases: Vec<TitleAlias> = vec![];
    let wanted = |lang: &str| ALIAS_LANGUAGES.contains(&lang) || Some(lang) == original;
    for (lang, t) in std::iter::once(main).chain(alt.into_iter().filter(|(lang, _)| wanted(lang))) {
        if !t.is_empty() && t != title && !aliases.iter().any(|a| a.title == t) {
            aliases.push(TitleAlias::new(t).lang(language_tag(&lang)));
        }
    }
    let format = format_of(original);
    let subtitle = [Some(capitalised(format)), a.year.map(|y| y.to_string())].into_iter().flatten().collect::<Vec<_>>();
    let mut external_ids = BTreeMap::from([(MANGADEX.to_owned(), m.id.clone())]);
    for (key, scheme) in LINKED {
        if let Some(id) = a.links.get(key).map(|v| v.trim()).filter(|v| !v.is_empty() && !v.contains('/')) {
            external_ids.insert(scheme.to_owned(), id.to_owned());
        }
    }
    let genres = a
        .tags
        .iter()
        .filter(|t| t.attributes.group == "genre")
        .filter_map(|t| t.attributes.name.get("en").cloned())
        .collect();
    let image = m
        .relationships
        .iter()
        .filter(|r| r.kind == "cover_art")
        .find_map(|r| r.attributes.as_ref()?.get("fileName")?.as_str().map(str::to_owned))
        .filter(|f| is_safe_file_name(f) && is_uuid(&m.id))
        .map(|f| palantarr_sdk::image_ref(format!("cover/{}/{f}", m.id)));
    let mut fields = BTreeMap::from([("format".to_owned(), json!(format))]);
    if let Some(n) = count(a.last_volume.as_deref()) {
        fields.insert("volumes".into(), n);
    }
    if let Some(n) = count(a.last_chapter.as_deref()) {
        fields.insert("chapters".into(), n);
    }
    if let Some(s) = a.status.as_deref().filter(|s| !s.is_empty()) {
        fields.insert("publication".into(), json!(capitalised(s)));
    }
    for (field, names) in credits.into_iter().filter(|(_, n)| !n.is_empty()) {
        fields.insert(field.into(), json!(names));
    }
    CatalogueTitle {
        id: m.id.clone(),
        media_type: COMIC.into(),
        title,
        subtitle: Some(subtitle.join(" · ")),
        year: a.year,
        overview: overview(&a.description),
        image,
        link: Some(format!("{SITE}/{}", m.id)),
        genres,
        content_rating: rating_of(a.content_rating.as_deref()),
        external_ids,
        aliases,
        fields,
        ..Default::default()
    }
}

/// MangaDex's language code as a BCP-47 tag: its romanisations
/// (`ja-ro`) are the language in Latin script (`ja-Latn`).
fn language_tag(code: &str) -> String {
    code.strip_suffix("-ro").map_or_else(|| code.to_owned(), |lang| format!("{lang}-Latn"))
}

/// Where `written` (a volume's or chapter's number) sorts: unnumbered last.
fn place(written: &str) -> f64 {
    written.parse().ok().filter(|n: &f64| n.is_finite()).unwrap_or(f64::INFINITY)
}

/// The entries of `v`, a map or (as MangaDex writes some) an array.
fn entries(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Object(o)) => o.values().collect(),
        Some(Value::Array(a)) => a.iter().collect(),
        _ => vec![],
    }
}

/// The volumes and chapters MangaDex lists (`/manga/{id}/aggregate`), as
/// parts: each volume (`volume`) with its chapters (`issue`) in order;
/// chapters in no volume after them.
fn parts(aggregate: &Value) -> Vec<ItemPart> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("none").trim().to_owned();
    let chapters = |volume: &Value| {
        let mut out: Vec<String> = entries(volume.get("chapters")).into_iter().map(|c| text(c, "chapter")).collect();
        out.sort_by(|a, b| place(a).total_cmp(&place(b)));
        out.dedup();
        out.into_iter()
            .map(|ch| match ch.as_str() {
                "none" => ItemPart {
                    id: "ch-none".into(),
                    label: "Unnumbered chapter".into(),
                    kind: Some("issue".into()),
                    ..Default::default()
                },
                n => ItemPart {
                    id: format!("ch-{n}"),
                    label: format!("Chapter {n}"),
                    kind: Some("issue".into()),
                    ..Default::default()
                }
                .numbered(n),
            })
            .collect::<Vec<_>>()
    };
    let mut volumes: Vec<&Value> = entries(aggregate.get("volumes"));
    volumes.sort_by(|a, b| place(&text(a, "volume")).total_cmp(&place(&text(b, "volume"))));
    let mut out = vec![];
    let mut loose = vec![];
    for v in volumes {
        match text(v, "volume").as_str() {
            "none" => loose.extend(chapters(v)),
            n => out.push(
                ItemPart {
                    id: format!("vol-{n}"),
                    label: format!("Volume {n}"),
                    kind: Some("volume".into()),
                    parts: chapters(v),
                    ..Default::default()
                }
                .numbered(n),
            ),
        }
    }
    out.extend(loose);
    out
}

fn comic_fields() -> Vec<Field> {
    let formats = ["manga", "manhwa", "manhua", "comic"].map(|f| FieldOption::new(f).label(capitalised(f))).to_vec();
    vec![
        Field::new("format", "Format", FieldKind::Enum).with_options(formats),
        Field::new("volumes", "Volumes", FieldKind::Number),
        Field::new("chapters", "Chapters", FieldKind::Number),
        Field::new("publication", "Publication", FieldKind::Text),
        Field::genre(),
        Field::author(),
        Field::artist(),
    ]
}

// ── The plugin ───────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
pub struct MangaDex {
    http: http::Client,
    cache: CatalogueCache,
    /// Not to ask MangaDex again before this: it said so (HTTP 429).
    wait_until: Arc<Mutex<Option<DateTime<Utc>>>>,
}

/// When MangaDex said to ask again, as of `now`: its
/// `X-RateLimit-Retry-After` (a Unix time), else `Retry-After` (seconds),
/// else a minute.
fn retry_at(resp: &http::Response, now: DateTime<Utc>) -> DateTime<Utc> {
    let number = |name: &str| resp.header(name).and_then(|v| v.trim().parse::<i64>().ok());
    number("x-ratelimit-retry-after")
        .and_then(|at| Utc.timestamp_opt(at, 0).single())
        .or_else(|| number("retry-after").map(|secs| now + Duration::seconds(secs)))
        .filter(|at| *at > now)
        .unwrap_or(now + Duration::seconds(BACK_OFF_SECS))
        .min(now + Duration::hours(1))
}

impl MangaDex {
    /// `GET <api><path>`, unless MangaDex said to wait.
    async fn get(&self, c: &Config, path: &str, query: &[(&str, &str)]) -> Result<http::Response, PluginError> {
        let now = Utc::now();
        if let Some(until) = *self.wait_until.locked()
            && until > now
        {
            return Err(PluginError::limited(
                format!("MangaDex asked to wait until {}", until.to_rfc3339()),
                Some(until),
            ));
        }
        let resp = self
            .http
            .get(format!("{}{path}", c.api_url))
            .query_pairs(query)
            .header("user-agent", &c.user_agent)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|e| e.failed("MangaDex request"))?;
        if resp.status() == 429 {
            let until = retry_at(&resp, now);
            *self.wait_until.locked() = Some(until);
            let error = format!("MangaDex is rate limiting: asked to wait until {}", until.to_rfc3339());
            return Err(PluginError::limited(error, Some(until)));
        }
        Ok(resp)
    }

    async fn json<T: serde::de::DeserializeOwned>(
        &self,
        c: &Config,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, PluginError> {
        let resp = self.get(c, path, query).await?.answered(&format!("MangaDex {path}"))?;
        self.cache.reached();
        resp.json().map_err(|e| PluginError::Upstream(format!("unexpected MangaDex answer: {e}")))
    }

    pub async fn search_with(&self, c: &Config, query: &str, limit: usize) -> Result<Vec<CatalogueTitle>, PluginError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(vec![]);
        }
        let limit = limit.clamp(1, 100).to_string();
        let mut asked = vec![("title", query), ("limit", limit.as_str())];
        asked.extend(INCLUDES);
        asked.push(("order[relevance]", "desc"));
        asked.extend(c.content_ratings.iter().map(|r| ("contentRating[]", r.as_str())));
        let found: Found = self.json(c, "/manga", &asked).await?;
        Ok(found.data.into_iter().map(title_of).collect())
    }

    /// The manga `id`, with its volumes and chapters: none if MangaDex has
    /// no such manga. Its chapters failing fails it, the title without them
    /// left in `partial`.
    async fn fetch(
        &self,
        c: &Config,
        id: &str,
        partial: &mut Option<CatalogueTitle>,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        let path = format!("/manga/{id}");
        let resp = self.get(c, &path, &INCLUDES).await?;
        if resp.status() == 404 {
            return Ok(None);
        }
        let resp = resp.answered(&format!("MangaDex {path}"))?;
        self.cache.reached();
        let found: Entity =
            resp.json().map_err(|e| PluginError::Upstream(format!("unexpected MangaDex answer: {e}")))?;
        let mut title = title_of(found.data);
        match self.json::<Value>(c, &format!("{path}/aggregate"), &[]).await {
            Ok(aggregate) => {
                title.parts = parts(&aggregate);
                Ok(Some(title))
            }
            Err(e) => {
                *partial = Some(title);
                Err(e)
            }
        }
    }

    /// The manga `id`, kept or fetched: one whose chapters failed is
    /// answered without them, but not kept (a title kept before is served
    /// instead).
    pub async fn lookup_with(&self, c: &Config, id: &str) -> Result<Option<CatalogueTitle>, PluginError> {
        let id = id.trim().to_ascii_lowercase();
        if !is_uuid(&id) {
            return Ok(None);
        }
        let mut partial = None;
        let got = self.cache.lookup(&id, c.cache_ttl_hours, self.fetch(c, &id, &mut partial)).await;
        got.or_else(|e| partial.map(Some).ok_or(e))
    }

    /// `cover/<manga id>/<file>`, from the covers server: its 256 or 512
    /// pixel copy, or the original in full.
    pub async fn image_with(
        &self,
        c: &Config,
        path: &str,
        size: ImageSize,
    ) -> Result<Option<ImageResponse>, PluginError> {
        let mut segments = path.split('/');
        let (Some("cover"), Some(manga), Some(file), None) =
            (segments.next(), segments.next(), segments.next(), segments.next())
        else {
            return Ok(None);
        };
        if !is_uuid(manga) || !is_safe_file_name(file) {
            return Err(PluginError::BadRequest("not a MangaDex cover".into()));
        }
        let (file, fallback) = match size {
            ImageSize::Thumb => (format!("{file}.256.jpg"), "image/jpeg"),
            ImageSize::Card => (format!("{file}.512.jpg"), "image/jpeg"),
            ImageSize::Full if file.ends_with(".png") => (file.to_owned(), "image/png"),
            ImageSize::Full => (file.to_owned(), "image/jpeg"),
        };
        let resp = self
            .http
            .get(format!("{}/covers/{manga}/{file}", c.covers_url))
            .header("user-agent", &c.user_agent)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("MangaDex cover fetch failed: {e}")))?;
        image_kept(resp, fallback)
    }

    pub async fn check_upstream_with(&self, c: &Config) -> CheckOutcome {
        let answered = async {
            let resp = self.get(c, "/ping", &[]).await?;
            match resp.is_success() && resp.text().trim() == "pong" {
                true => Ok(()),
                false => Err(PluginError::Upstream(format!("MangaDex /ping returned HTTP {}", resp.status()))),
            }
        };
        match answered.await {
            Ok(()) => {
                self.cache.reached();
                CheckOutcome { ok: true, message: format!("MangaDex answered at {}", c.api_url) }
            }
            Err(e) => CheckOutcome { ok: false, message: self.cache.checked(&e) },
        }
    }
}

impl Configured for MangaDex {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for MangaDex {
    fn manifest(&self) -> Manifest {
        let mut comic = MediaType::new(COMIC, "Comics").icon(palantarr_sdk::icon::SPEECH);
        comic.fields = comic_fields();
        Manifest {
            allowed_hosts: vec!["api.mangadex.org".into(), "uploads.mangadex.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "MangaDex reachable".into() }],
            docs: vec![
                Doc::operating("MangaDex", "MangaDex supplies manga information and covers."),
                Doc::administering("MangaDex", "A keyless manga catalogue for comics: search, lookup and covers."),
            ],
            ..manifest::<Self>(ID, "MangaDex", env!("CARGO_PKG_VERSION"), vec![comic], vec![], &[])
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        self.check_upstream_with(c).await
    }
}

#[async_trait]
impl Catalogue for MangaDex {
    async fn search(
        &self,
        c: &Config,
        query: &str,
        media_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        if media_type.is_some_and(|mt| mt != COMIC) {
            return Ok(vec![]);
        }
        self.search_with(c, query, limit).await
    }

    /// By its MangaDex id (`external_ids.mangadex`, else `id`); an id
    /// that isn't MangaDex's is none, unasked.
    async fn lookup(&self, c: &Config, req: CatalogueLookupRequest) -> Result<Option<CatalogueTitle>, PluginError> {
        if !req.wants_media(COMIC) {
            return Ok(None);
        }
        match req.external_ids.get(MANGADEX).or(req.id.as_ref()) {
            Some(id) => self.lookup_with(c, id).await,
            None => Ok(None),
        }
    }

    async fn title(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, PluginError> {
        if media_type != COMIC {
            return Ok(None);
        }
        self.lookup_with(c, id).await
    }

    async fn image(&self, c: &Config, path: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.image_with(c, path, size).await
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_catalogue::Provider<MangaDex>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_catalogue::brokered;
    use palantarr_sdk::testing::{Answer, Upstream};

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = MangaDex::default();
        let m = p.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(p.doc_file("README.md").is_some());
        assert_eq!(m.offer("catalogue.search", Some(COMIC), None), Some(0));
        assert_eq!(m.offer("discover", Some(COMIC), None), None, "no discover lists");
        assert_eq!(m.offer(palantarr_sdk::service::CALENDAR, None, None), None, "no calendar");
    }

    #[test]
    fn a_romanisation_is_its_language_in_latin_script() {
        assert_eq!(
            (language_tag("ja-ro"), language_tag("ja"), language_tag("pt-br")),
            ("ja-Latn".into(), "ja".into(), "pt-br".into())
        );
    }

    #[test]
    fn content_ratings_are_picked_from_mangadex_s() {
        let picked = settings().into_iter().find(|s| s.id == "contentRatings").unwrap();
        let accepted = picked.accept(&json!(" Safe, erotica")).unwrap();
        assert_eq!(content_ratings(accepted.as_str().unwrap()), ["safe", "erotica"]);
        assert_eq!(picked.accept(&json!("safe, nonsense")), None);
        let age = |r: &str| rating_of(Some(r)).unwrap().min_age;
        assert_eq!(["safe", "suggestive", "erotica", "pornographic"].map(age), [None, Some(16), Some(18), Some(18)]);
        assert_eq!(rating_of(None), None);
    }

    #[test]
    fn the_links_mangadex_adds_are_left_out_of_the_overview() {
        let d = BTreeMap::from([("en".to_owned(), "A story.\n\n---\n**Links:**\n- [Shop](https://x)".to_owned())]);
        assert_eq!(overview(&d).as_deref(), Some("A story."));
    }

    #[test]
    fn its_authors_and_artists_are_its_tags() {
        let m: Manga = serde_json::from_value(json!({
            "id": "c071276e-abd4-4711-8b14-544431eb152a",
            "attributes": { "title": { "en": "Lanterns" } },
            "relationships": [
                { "type": "author", "attributes": { "name": "Ann One" } },
                { "type": "artist", "attributes": { "name": "Ann One" } },
                { "type": "artist", "attributes": { "name": "Bo Two" } },
                { "type": "artist" },
                { "type": "cover_art", "attributes": { "fileName": "a.jpg" } }
            ]
        }))
        .unwrap();
        let t = title_of(m);
        assert_eq!((&t.fields["author"], &t.fields["artist"]), (&json!(["Ann One"]), &json!(["Ann One", "Bo Two"])));
        assert!(comic_fields().contains(&Field::author()) && comic_fields().contains(&Field::artist()));
    }

    #[test]
    fn empty_maps_written_as_arrays_read_as_empty() {
        let m: Manga = serde_json::from_value(json!({
            "id": "c071276e-abd4-4711-8b14-544431eb152a",
            "attributes": { "title": { "ko": "제목" }, "description": [], "links": null, "originalLanguage": "ko" }
        }))
        .unwrap();
        let t = title_of(m);
        assert_eq!((t.title.as_str(), t.overview), ("제목", None));
        assert_eq!(t.fields["format"], "manhwa");
        assert_eq!(t.external_ids.len(), 1);
    }

    #[test]
    fn volumes_hold_their_chapters_in_order_and_loose_chapters_follow() {
        let got = parts(&json!({ "volumes": {
            "none": { "volume": "none", "chapters": { "12": { "chapter": "12" } } },
            "10": { "volume": "10", "chapters": [{ "chapter": "2" }] },
            "2": { "volume": "2", "chapters": { "1.5": { "chapter": "1.5" }, "1": { "chapter": "1" } } }
        }}));
        let ids: Vec<_> = got.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["vol-2", "vol-10", "ch-12"]);
        assert_eq!((got[0].number, got[0].kind.as_deref()), (Some(2), Some("volume")));
        let chapters: Vec<_> = got[0].parts.iter().map(|p| (p.number, p.position)).collect();
        assert_eq!(chapters, [(Some(1), None), (None, Some(1.5))]);
        assert!(parts(&json!({ "result": "ok", "volumes": [] })).is_empty());
    }

    #[tokio::test]
    async fn covers_are_streamed_from_the_covers_server_at_the_size_asked() {
        let covers = Upstream::start(|_| Answer::text("image/jpeg", b"jpeg".to_vec())).await;
        let c = Config { covers_url: covers.url().into(), ..Config::default() };
        let p = MangaDex::default();
        let path = "cover/c071276e-abd4-4711-8b14-544431eb152a/b4b6.jpg";
        for size in [ImageSize::Thumb, ImageSize::Card, ImageSize::Full] {
            let img = p.image_with(&c, path, size).await.unwrap().unwrap();
            assert_eq!(
                (img.body.as_slice(), img.cache_control.as_deref()),
                (&b"jpeg"[..], Some("public, max-age=86400"))
            );
        }
        let asked: Vec<String> = covers.asked().iter().map(|a| a.path.clone()).collect();
        let at = "/covers/c071276e-abd4-4711-8b14-544431eb152a";
        assert_eq!(
            asked,
            [format!("{at}/b4b6.jpg.256.jpg"), format!("{at}/b4b6.jpg.512.jpg"), format!("{at}/b4b6.jpg")]
        );
        assert!(covers.asked().iter().all(|a| a.header("user-agent") == Some(DEFAULT_USER_AGENT)));
        assert!(p.image_with(&c, "cover/not-a-manga/x.jpg", ImageSize::Card).await.is_err());
        assert!(p.image_with(&c, "banner/x", ImageSize::Card).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn rate_limited_it_waits_as_told_before_asking_again() {
        let until = (Utc::now() + Duration::seconds(30)).timestamp();
        let api =
            Upstream::start(move |_| Answer::status(429).with_header("x-ratelimit-retry-after", &until.to_string()))
                .await;
        let c = Config { api_url: api.url().into(), ..Config::default() };
        let p = MangaDex::default();
        let first = p.search_with(&c, "Look Back", 3).await.unwrap_err().to_string();
        assert!(first.contains("rate limiting"), "{first}");
        let second = p.search_with(&c, "Look Back", 3).await.unwrap_err().to_string();
        assert!(second.contains("asked to wait"), "{second}");
        assert_eq!(api.asked().len(), 1, "not asked again while told to wait");
    }

    #[tokio::test]
    async fn a_title_whose_chapters_failed_is_answered_but_not_kept() {
        const ID: &str = "c071276e-abd4-4711-8b14-544431eb152a";
        let limited = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let still = limited.clone();
        let api = Upstream::start(move |a| {
            if !a.path.ends_with("/aggregate") {
                let attributes = json!({ "title": { "en": "Look Back" }, "description": [], "originalLanguage": "ja" });
                Answer::json(json!({ "result": "ok", "data": { "id": ID, "attributes": attributes } }))
            } else if still.load(std::sync::atomic::Ordering::SeqCst) {
                Answer::status(429)
            } else {
                Answer::json(json!({ "volumes": { "1": { "volume": "1", "chapters": { "1": { "chapter": "1" } } } } }))
            }
        })
        .await;
        let c = Config { api_url: api.url().into(), ..Config::default() };
        let p = MangaDex::default();
        let first = p.lookup_with(&c, ID).await.unwrap().unwrap();
        assert_eq!((first.title.as_str(), first.parts.len()), ("Look Back", 0));
        limited.store(false, std::sync::atomic::Ordering::SeqCst);
        *p.wait_until.locked() = None;
        let again = p.lookup_with(&c, ID).await.unwrap().unwrap();
        assert_eq!(again.parts.len(), 1, "asked again, not the title without its chapters");
    }

    #[tokio::test]
    async fn an_id_not_mangadex_s_is_none_unasked() {
        let api = Upstream::start(|_| Answer::status(500)).await;
        let c = Config { api_url: api.url().into(), ..Config::default() };
        let p = MangaDex::default();
        for asked in [json!({ "id": "18166" }), json!({ "external_ids": { "comicvine": "18166" } }), json!({})] {
            assert_eq!(brokered(&p, &c, "catalogue.lookup", asked).await.unwrap(), json!({ "item": null }));
        }
        assert!(api.asked().is_empty());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_catalogue::brokered;
    use palantarr_corpus::{Case, Upstream, outcome};

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(p: &MangaDex, c: &Config, case: &Case) -> Value {
        match case.call.as_str() {
            "check.upstream" => json!(p.check_upstream_with(c).await),
            "catalogue.search" | "catalogue.lookup" => outcome(brokered(p, c, &case.call, case.input.clone()).await),
            other => panic!("{}: no call {other}", case.case),
        }
    }

    #[tokio::test]
    async fn held_to_what_mangadex_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config { api_url: up.url().into(), ..Config::default() };
        let p = MangaDex::default();
        up.hold(async |case| call(&p, &c, case).await).await;
    }
}
