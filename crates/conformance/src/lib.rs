//! Checks a plugin against the contract over HTTP, whatever it's written
//! in: its health, its manifest as the server would take it, an answer of
//! the contract's shape from everything it declares and from the core
//! services it offers, an event of each kind it subscribes to, an error
//! that says why, and, once registered, calls without its key or with a
//! wrong one refused. An item's images, a discovered title's and a calendar
//! entry's are its own `/v1/images` references (`plugin-image:`), or none,
//! and each it gave, anywhere, is one it serves.
//! `identify` is held to more than its shape: an answer for each item asked,
//! once, its candidates of the media types it identifies, 0 to 100 sure,
//! best first. So is `file.tags`: an answer for each file, its tags a prefix
//! and a value, none as sure as of a file that was read. A `library` said to
//! be `everyones` answers two users alike.
//!
//! A viewer that opens as a session is started on an item of the plugin's
//! own library, streamed until its first picture, and ended ([`sessions`]).
//!
//! A [`StandIn`] for its server registers it first, so it's checked with
//! the key it was given.
//!
//! What a plugin says of a setting naming what it doesn't know is checked
//! apart, by settings that do ([`settings`]).
//!
//! Plugins are also checked together ([`fields_agree`]): what one declares
//! must not contradict what another does; and every library is browsed by a
//! field ([`libraries_browsed`]), each giving files its titles' ratings
//! ([`files_rated`]) and each taking requests what they are
//! ([`requests_described`]), and each fill in a slot there is ([`fills_placed`]).
//!
//! It checks shapes, not success: a service may answer an error, as long
//! as it's `{"error": "…"}`.
//!
//! What could act (`request`, for an unknown item, and the events) is sent
//! only with [`Writes::Send`]: against a live deployment, a notifier might
//! pass an event on.

mod files;
mod many;
mod sessions;
pub mod settings;

pub use files::{Reading, read_slowly};
pub use many::{Many, many};

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    routing::{get, post},
};
use chrono::{Days, Utc};
use palantarr_sdk::{
    ArtworkMatch, AssetsResponse, CalendarEntry, CatalogueLookup, CatalogueResults, CheckOutcome, DashboardTiles,
    DatasetRows, Discovered, DownloadQueue, ErrorBody, FileTags, Fill, FillContent, FillData, FromPlugin, GRANT_HEADER,
    HistoryPage, Identified, IndexerSearchResponse, Item, ItemRef, ItemStatus, KEY_HEADER, Manifest, PolicyAnswer,
    Progress, Registered, Registration, ReleaseScores, RequestOutcome, SHELL_SLOTS, SearchResult, StoredSettings,
    USER_HEADER, UserData, features, file_tag, parse_image_ref, service,
};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// One thing checked, and what's wrong with it, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub check: String,
    pub problem: Option<String>,
}

/// Whether the check sends what could act: `request` and the events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writes {
    /// Leaves them out: safe against a live deployment.
    Skip,
    /// Sends them: for a plugin with nothing real behind it.
    Send,
}

const UNKNOWN: &str = "palantarr-conformance-unknown";

/// Checks the plugin at `url`. `key`: the one its server gave it, sent on
/// every call, and checked to be required. `writes`: whether what could act
/// is sent.
pub async fn check(url: &str, key: Option<&str>, writes: Writes) -> Vec<Finding> {
    let plugin = Plugin::at(url, key);
    let mut findings = Findings::default();
    findings.note("healthz", plugin.call(Method::GET, "/healthz", None).await.and_then(|(s, _)| ok(s)));
    let Some(manifest) = manifest(&plugin, &mut findings).await else { return findings.0 };
    declared(&plugin, &manifest, &mut findings).await;
    services(&plugin, &manifest, writes, &mut findings).await;
    images(&plugin, writes, &mut findings).await;
    if writes == Writes::Send {
        events(&plugin, &manifest, &mut findings).await;
    }
    sessions::check(&plugin, &manifest, writes, &mut findings).await;
    if manifest.user_data {
        let taken = plugin.shape::<UserData>(Method::POST, "/v1/user-data/take", Some(json!({}))).await;
        findings.note("user-data", taken);
    }
    refusals(&plugin, &mut findings).await;
    findings.0
}

/// What's been checked so far.
#[derive(Default)]
struct Findings(Vec<Finding>);

impl Findings {
    fn note(&mut self, check: &str, result: Result<(), String>) {
        self.0.push(Finding { check: check.to_owned(), problem: result.err() });
    }
}

/// Its manifest, if it's one the server would take.
async fn manifest(plugin: &Plugin<'_>, findings: &mut Findings) -> Option<Manifest> {
    let manifest = plugin.answer::<Manifest>(Method::GET, "/v1/manifest", None).await.and_then(|m| match m {
        Some(m) if m.problems().is_empty() => Ok(m),
        Some(m) => Err(m.problems().join("; ")),
        None => Err("answered an error".into()),
    });
    match manifest {
        Ok(m) => {
            findings.note("manifest", Ok(()));
            findings.note("requires", names_its_features(&m));
            findings.note("fills-placed", fills_its_own_and_the_shells(&m));
            Some(m)
        }
        Err(e) => {
            findings.note("manifest", Err(e));
            None
        }
    }
}

/// Whether it says each feature it uses that a server without it must
/// refuse it for: unsaid, an older one drops it without a word. And no
/// other than this contract's servers have.
fn names_its_features(manifest: &Manifest) -> Result<(), String> {
    let lacks = features::lacking(&manifest.requires, features::known);
    if !lacks.is_empty() {
        return Err(features::refusal(&manifest.name, &lacks));
    }
    let unsaid: Vec<&str> =
        manifest.features_used().filter(|used| !manifest.requires.iter().any(|r| r == used)).collect();
    if unsaid.is_empty() { Ok(()) } else { Err(format!("uses {}, and doesn't say so", unsaid.join(", "))) }
}

/// Whether each of its fills for the shell or for itself is for a slot
/// there is. Another plugin's slot is checked with that plugin
/// ([`fills_placed`]).
fn fills_its_own_and_the_shells(manifest: &Manifest) -> Result<(), String> {
    let known = |owner: &str| owner == manifest.id || shell_owns(owner);
    let lost: Vec<String> = misplaced(manifest, std::slice::from_ref(manifest))
        .filter(|f| f.slot.split_once('.').is_some_and(|(owner, _)| known(owner)))
        .map(nowhere)
        .collect();
    if lost.is_empty() { Ok(()) } else { Err(lost.join("; ")) }
}

/// Whether slots of `owner` (what's before a slot's first `.`) are the
/// shell's.
fn shell_owns(owner: &str) -> bool {
    SHELL_SLOTS.iter().any(|(id, _)| id.split('.').next() == Some(owner))
}

/// The fills of `manifest` for a slot neither the shell nor any of `among`
/// has.
fn misplaced<'a>(manifest: &'a Manifest, among: &'a [Manifest]) -> impl Iterator<Item = &'a Fill> {
    manifest.fills.iter().filter(move |f| {
        !SHELL_SLOTS.iter().any(|(id, _)| *id == f.slot)
            && !among.iter().any(|m| m.slots.iter().any(|s| s.id == f.slot))
    })
}

fn nowhere(fill: &Fill) -> String {
    format!("fill {:?} is for slot {:?}, which isn't there: it's never shown", fill.id, fill.slot)
}

/// The fill of what a library was added last (the SDK's `recent_fill`).
const RECENT: &str = "recent";

/// Whether each line of a list says which title it's about, so the policies
/// can be asked of it.
fn names_its_titles(list: &FillData) -> Result<(), String> {
    let FillData::List { items } = list else { return Ok(()) };
    match items.iter().find(|l| l.item.is_none()) {
        Some(l) => Err(format!("{:?} doesn't say its `item`: shown to everyone, whatever their limits", l.title)),
        None => Ok(()),
    }
}

/// Its checks, the fills it answers with data, and its datasets.
async fn declared(plugin: &Plugin<'_>, manifest: &Manifest, findings: &mut Findings) {
    for c in &manifest.checks {
        findings.note(
            &format!("check {}", c.id),
            plugin.shape::<CheckOutcome>(Method::GET, &format!("/v1/checks/{}", c.id), None).await,
        );
    }
    for f in &manifest.fills {
        if matches!(f.content, FillContent::Stat | FillContent::List | FillContent::Stats) {
            let path = format!("/v1/fills/{}", f.id);
            let answer = plugin.answer::<FillData>(Method::GET, &path, None).await;
            let lists_titles = f.id == RECENT && manifest.offers(service::LIBRARY);
            findings.note(
                &format!("fill {}", f.id),
                answer.and_then(|a| a.filter(|_| lists_titles).map_or(Ok(()), |a| names_its_titles(&a))),
            );
        }
    }
    for d in &manifest.datasets {
        findings.note(
            &format!("dataset {}", d.id),
            plugin.shape::<DatasetRows>(Method::GET, &format!("/v1/datasets/{}", d.id), None).await,
        );
    }
}

/// The services it offers, each asked about an item no one has, and
/// `identify` and its assets.
async fn services(plugin: &Plugin<'_>, manifest: &Manifest, writes: Writes, findings: &mut Findings) {
    let media_type = manifest.media_types.first().map_or(UNKNOWN, |m| m.id.as_str());
    for (name, payload) in asks(media_type) {
        if !manifest.offers(name) || (name == service::REQUEST && writes == Writes::Skip) {
            continue;
        }
        findings.note(name, answered(plugin, name, payload).await);
    }
    if manifest.offers.iter().any(|o| o.capability == service::LIBRARY && o.everyones) {
        findings.note("library everyones", alike(plugin).await);
    }
    if manifest.offers(service::IDENTIFY) {
        let answer =
            plugin.answer::<Identified>(Method::POST, "/v1/capabilities/identify", Some(identify_asked())).await;
        findings.note("identify", answer.and_then(|a| a.map_or(Ok(()), |a| identified(manifest, &a))));
    }
    if manifest.offers(service::FILE_TAGS) {
        let path = format!("/v1/capabilities/{}", service::FILE_TAGS);
        let asked = json!({ "files": identify_asked()["items"] });
        let answer = plugin.answer::<FileTags>(Method::POST, &path, Some(asked)).await;
        findings.note(service::FILE_TAGS, answer.and_then(|a| a.map_or(Ok(()), |a| tagged(&a))));
    }
    if manifest.offers(service::ASSETS) {
        let path = format!("/v1/assets/{media_type}/{UNKNOWN}");
        findings.note(service::ASSETS, plugin.shape::<AssetsResponse>(Method::GET, &path, None).await);
    }
}

/// Whether a library said to be everyone's is: two users are answered the
/// same. One that changed meanwhile isn't a difference between them.
async fn alike(plugin: &Plugin<'_>) -> Result<(), String> {
    let path = format!("/v1/capabilities/{}", service::LIBRARY);
    let asked = async |user| {
        let plugin = Plugin { user: Some(user), ..plugin.clone() };
        plugin.answer::<Value>(Method::POST, &path, Some(json!({}))).await
    };
    let (ada, bob) = (asked("ada@example.com").await?, asked("bob@example.com").await?);
    if ada == bob || asked("ada@example.com").await? != ada {
        return Ok(());
    }
    Err("said to be the same whoever asks, but two users were answered differently".into())
}

/// What each service is asked, of its own media type, about an item no one
/// has: the core services, and the brokered ones by their payloads' shapes.
/// `llm` is asked a short question: an assistant with no model to ask says
/// why.
fn asks(media_type: &str) -> [(&'static str, Value); 20] {
    let today = Utc::now().date_naive();
    let month = today.checked_add_days(Days::new(30)).unwrap_or(today);
    let item = json!({ "media_type": media_type, "item_id": UNKNOWN });
    [
        (service::CALENDAR, json!({ "start": today.to_string(), "end": month.to_string() })),
        (service::LIBRARY, json!({})),
        (service::SEARCH, json!({ "q": "the" })),
        (service::REQUEST, item.clone()),
        (service::REQUEST_STATUS, json!([item])),
        (service::LOOKUP, item),
        (
            service::POLICY,
            json!({ "user": { "id": UNKNOWN, "group": "user" },
                    "items": [{ "plugin": UNKNOWN, "media_type": media_type, "item_id": UNKNOWN }] }),
        ),
        (service::ARTWORK, json!({ "items": [{ "media_type": media_type, "roles": ["cover"] }] })),
        (
            palantarr_sdk::LLM,
            json!(palantarr_sdk::LlmRequest {
                task: "conformance".into(),
                prompt: "Reply with the word OK.".into(),
                max_tokens: Some(5),
                ..Default::default()
            }),
        ),
        (service::INDEXER_SEARCH, json!({ "query": "the" })),
        (service::CATALOGUE_SEARCH, json!({ "query": "the" })),
        (service::CATALOGUE_LOOKUP, json!({ "id": UNKNOWN })),
        ("queue", json!({})),
        ("history", json!({})),
        (service::DISCOVER, json!({})),
        (service::DISCOVER_PERSONAL, json!({})),
        (service::REQUESTED, json!({})),
        ("progress", json!({})),
        (service::DASHBOARD_TILES, json!({})),
        (service::RELEASE_SCORE, json!({ "media_type": media_type, "releases": [] })),
    ]
}

/// Whether service `name`'s answer to `payload` has the contract's shape.
async fn answered(plugin: &Plugin<'_>, name: &str, payload: Value) -> Result<(), String> {
    let plugin = &Plugin { offering: true, ..plugin.clone() };
    let path = format!("/v1/capabilities/{name}");
    let asked = Some(payload);
    match name {
        service::CALENDAR => {
            let answer = plugin.answer::<Vec<CalendarEntry>>(Method::POST, &path, asked).await;
            answer
                .and_then(|a| served(a.iter().flatten().flat_map(|e| e.image.iter().map(move |image| (&e.id, image)))))
        }
        service::LIBRARY => {
            let answer = plugin.answer::<Vec<Item>>(Method::POST, &path, asked).await;
            answer.and_then(|a| served_images(a.iter().flatten()))
        }
        service::SEARCH => {
            let answer = plugin.answer::<Vec<SearchResult>>(Method::POST, &path, asked).await;
            answer.and_then(|a| served_images(a.iter().flatten().map(|r| &r.item)))
        }
        service::REQUEST => plugin.shape::<RequestOutcome>(Method::POST, &path, asked).await,
        service::REQUEST_STATUS => plugin.shape::<Vec<ItemStatus>>(Method::POST, &path, asked).await,
        service::REQUESTED => plugin.shape::<Vec<FromPlugin<ItemRef>>>(Method::POST, &path, asked).await,
        service::LOOKUP => {
            let answer = plugin.answer::<Option<Item>>(Method::POST, &path, asked).await;
            answer.and_then(|a| served_images(a.iter().flatten()))
        }
        service::POLICY => {
            let answer = plugin.answer::<PolicyAnswer>(Method::POST, &path, asked).await;
            answer.and_then(|a| each_once(a.map(|a| a.allowed.len())))
        }
        service::ARTWORK => {
            let answer = plugin.answer::<Vec<ArtworkMatch>>(Method::POST, &path, asked).await;
            answer.and_then(|a| each_once(a.map(|a| a.len())))
        }
        palantarr_sdk::LLM => plugin.shape::<palantarr_sdk::LlmAnswer>(Method::POST, &path, asked).await,
        service::INDEXER_SEARCH => plugin.shape::<IndexerSearchResponse>(Method::POST, &path, asked).await,
        service::CATALOGUE_SEARCH => plugin.shape::<CatalogueResults>(Method::POST, &path, asked).await,
        service::CATALOGUE_LOOKUP => plugin.shape::<CatalogueLookup>(Method::POST, &path, asked).await,
        service::QUEUE => plugin.shape::<DownloadQueue>(Method::POST, &path, asked).await,
        service::HISTORY => plugin.shape::<HistoryPage>(Method::POST, &path, asked).await,
        service::DISCOVER | service::DISCOVER_PERSONAL => {
            let answer = plugin.answer::<Discovered>(Method::POST, &path, asked).await;
            answer.and_then(|a| {
                let items = a.iter().flat_map(|d| &d.lists).flat_map(|l| &l.items);
                served(items.flat_map(|i| i.image.iter().map(move |image| (&i.id, image))))
            })
        }
        service::PROGRESS => plugin.shape::<Progress>(Method::POST, &path, asked).await,
        service::RELEASE_SCORE => plugin.shape::<ReleaseScores>(Method::POST, &path, asked).await,
        _ => plugin.shape::<DashboardTiles>(Method::POST, &path, asked).await,
    }
}

/// Whether each item's images (its own, its artwork's and its parts') are
/// references to its own `/v1/images` (`plugin-image:`), or none: a plugin
/// links no image elsewhere.
fn served_images<'a>(items: impl IntoIterator<Item = &'a Item>) -> Result<(), String> {
    served(items.into_iter().flat_map(|i| {
        let parts = part_images(&i.parts);
        i.image.iter().chain(i.artwork.values()).chain(parts).map(move |image| (&i.id, image))
    }))
}

/// The images of `parts` and theirs, all the way down.
fn part_images(parts: &[palantarr_sdk::ItemPart]) -> Vec<&String> {
    parts.iter().flat_map(|p| p.image.iter().chain(part_images(&p.parts))).collect()
}

/// Whether each `(id, image)` is a `plugin-image:` reference.
fn served<'a>(images: impl IntoIterator<Item = (&'a String, &'a String)>) -> Result<(), String> {
    match images.into_iter().find(|(_, image)| parse_image_ref(image).is_none()) {
        Some((id, image)) => Err(format!("item {id:?}'s image {image:?} isn't a plugin-image: reference")),
        None => Ok(()),
    }
}

/// How many of the images a live plugin gave are asked for: its upstream is
/// somebody's.
const LIVE_IMAGES: usize = 10;

/// Whether each image it gave is one it serves: a picture, or an error that
/// says why its upstream didn't give it. One it doesn't know is never seen.
async fn images(plugin: &Plugin<'_>, writes: Writes, findings: &mut Findings) {
    let given = plugin.images.lock().map(|g| g.clone()).unwrap_or_default();
    if given.is_empty() {
        return;
    }
    let asked = if writes == Writes::Skip { LIVE_IMAGES } else { usize::MAX };
    let mut wrong = vec![];
    for (image, from) in given.iter().take(asked) {
        if let Err(e) = served_image(plugin, image).await {
            wrong.push(format!("{image:?}, from {from}: {e}"));
        }
    }
    findings.note("images", if wrong.is_empty() { Ok(()) } else { Err(wrong.join("; ")) });
}

/// Whether the plugin serves its own `image`, asked as the server asks.
async fn served_image(plugin: &Plugin<'_>, image: &str) -> Result<(), String> {
    let reference = parse_image_ref(image).unwrap_or_default();
    let path: Vec<String> = reference.split('/').map(palantarr_sdk::http::encode_component).collect();
    let r = plugin.send(Method::GET, &format!("/v1/images/{}", path.join("/")), None).await?;
    let status = r.status();
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let bytes = r.bytes().await.map_err(|e| format!("a broken answer: {e}"))?;
    match status {
        s if s.is_success() && !kind.starts_with("image/") => Err(format!("answered as {kind:?}, no image")),
        s if s.is_success() && bytes.is_empty() => Err("an empty image".into()),
        s if s.is_success() => Ok(()),
        s if s.is_server_error() && s != StatusCode::NOT_IMPLEMENTED => says_why(s, &String::from_utf8_lossy(&bytes)),
        s => Err(format!("answered {s}")),
    }
}

/// Every image reference in `value`, wherever it is, into `given` as from
/// `path`.
fn collect_images(value: &Value, path: &str, given: &mut BTreeMap<String, String>) {
    match value {
        Value::String(s) if parse_image_ref(s).is_some() => {
            given.entry(s.clone()).or_insert_with(|| path.to_owned());
        }
        Value::Array(a) => a.iter().for_each(|v| collect_images(v, path, given)),
        Value::Object(o) => o.values().for_each(|v| collect_images(v, path, given)),
        _ => {}
    }
}

/// An event about nothing, of each kind it subscribes to.
async fn events(plugin: &Plugin<'_>, manifest: &Manifest, findings: &mut Findings) {
    for subscribed in &manifest.subscriptions {
        let kind = match subscribed.strip_suffix('*') {
            Some(prefix) => format!("{prefix}{UNKNOWN}"),
            None => subscribed.clone(),
        };
        let event = json!({ "id": UNKNOWN, "kind": kind, "plugin": UNKNOWN, "media_type": UNKNOWN,
                            "item_id": UNKNOWN, "payload": {}, "at": Utc::now() });
        let result = plugin.call(Method::POST, "/v1/events", Some(event)).await.and_then(|(status, text)| match status
            .is_success()
        {
            true => Ok(()),
            false => says_why(status, &text),
        });
        findings.note(&format!("event {kind}"), result);
    }
}

/// An unknown service refused, and, with a key, a call without it or with
/// a wrong one.
async fn refusals(plugin: &Plugin<'_>, findings: &mut Findings) {
    let unknown = format!("/v1/capabilities/{UNKNOWN}");
    findings.note(
        "an unknown service",
        plugin.answer::<Value>(Method::POST, &unknown, Some(json!({}))).await.and_then(|a| match a {
            None => Ok(()),
            Some(_) => Err("answered as if it offered it".into()),
        }),
    );
    if let Some(key) = plugin.key {
        let wrong = format!("{key}-not");
        for (check, shown, how) in
            [("the key", None, "without it"), ("a wrong key", Some(wrong.as_str()), "with a wrong key")]
        {
            let caller = Plugin { key: shown, ..plugin.clone() };
            findings.note(
                check,
                caller.call(Method::POST, &unknown, Some(json!({}))).await.and_then(|(s, _)| match s {
                    StatusCode::UNAUTHORIZED => Ok(()),
                    s => Err(format!("a call {how} answered {s}, not 401")),
                }),
            );
        }
    }
}

/// One answer for the one item asked; an error that says why is an answer.
fn each_once(answered: Option<usize>) -> Result<(), String> {
    match answered {
        None | Some(1) => Ok(()),
        Some(n) => Err(format!("answered {n} for the one item asked")),
    }
}

/// What `identify` is asked: a film's release, an episode's, and nothing.
const IDENTIFY_NAMES: [&str; 3] =
    ["A.Made.Up.Film.2010.1080p.BluRay.x264-GROUP.mkv", "A.Made.Up.Show.S01E02.720p.WEB.h264-GROUP.mkv", UNKNOWN];

fn identify_asked() -> Value {
    let items: Vec<Value> =
        IDENTIFY_NAMES.iter().enumerate().map(|(i, name)| json!({ "key": i.to_string(), "name": name })).collect();
    json!({ "items": items })
}

/// Whether `keys` are those of [`IDENTIFY_NAMES`], each once.
fn each_named<'a>(keys: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut keys: Vec<&str> = keys.collect();
    keys.sort_unstable();
    let asked: Vec<String> = (0..IDENTIFY_NAMES.len()).map(|i| i.to_string()).collect();
    if keys == asked { Ok(()) } else { Err(format!("answered keys {keys:?}, asked {asked:?}: each once")) }
}

/// What's wrong with `answer` to `file.tags`, asked of the files
/// [`IDENTIFY_NAMES`], if anything.
fn tagged(answer: &FileTags) -> Result<(), String> {
    each_named(answer.files.iter().map(|f| f.key.as_str()))?;
    for file in &answer.files {
        if let Some(t) = file.tags.iter().find(|t| t.confidence > 100 || t.parts().is_none()) {
            return Err(format!(
                "file {}: {:?}, {}: a prefix, a colon and a value, 0 to 100",
                file.key, t.tag, t.confidence
            ));
        }
        if file.tags.windows(2).any(|w| w[0].confidence < w[1].confidence) {
            return Err(format!("file {}: tags not surest first", file.key));
        }
        // Asked of by name: none of it was read.
        if let Some(t) = file.tags.iter().find(|t| t.confidence >= file_tag::READ) {
            return Err(format!("file {}: {} at {}, as if its bytes were read", file.key, t.tag, t.confidence));
        }
    }
    Ok(())
}

/// What's wrong with `answer` to [`identify_asked`], if anything.
fn identified(manifest: &Manifest, answer: &Identified) -> Result<(), String> {
    each_named(answer.items.iter().map(|i| i.key.as_str()))?;
    for item in &answer.items {
        for c in &item.candidates {
            if c.confidence > 100 {
                return Err(format!("item {}: confidence {}, over 100", item.key, c.confidence));
            }
            if manifest.offer(service::IDENTIFY, Some(&c.media_type), None).is_none() {
                return Err(format!("item {}: a {} candidate, which it doesn't identify", item.key, c.media_type));
            }
        }
        if item.candidates.windows(2).any(|w| w[0].confidence < w[1].confidence) {
            return Err(format!("item {}: candidates not best first", item.key));
        }
    }
    Ok(())
}

/// A stand-in for a plugin's server: answers its registration with a key,
/// its settings with what it was given, its store with nothing in it, and
/// nothing else.
pub struct StandIn {
    url: String,
    registered: tokio::sync::watch::Receiver<Option<Result<Registration, String>>>,
}

/// The key a [`StandIn`] gives.
const STAND_IN_KEY: &str = "palantarr-conformance-key";

impl StandIn {
    /// Listening on `addr` (port 0: any).
    pub async fn start(addr: &str, settings: BTreeMap<String, Value>) -> std::io::Result<Self> {
        let listener = tokio::net::TcpListener::bind(addr).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let (tell, registered) = tokio::sync::watch::channel(None);
        let stored = StoredSettings { version: 1, values: settings };
        let app = Router::new()
            .route(
                "/api/v1/plugins",
                post(move |body: String| async move {
                    let _ = tell.send(Some(serde_json::from_str::<Registration>(&body).map_err(|e| e.to_string())));
                    Json(Registered { key: STAND_IN_KEY.into(), settings_version: 1, features: features::names() })
                }),
            )
            .route("/api/v1/settings/plugin", get(move || async move { Json(stored) }))
            .route("/api/v1/store/{scope}/{collection}", get(|| async { Json(json!({ "items": [] })) }));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(StandIn { url, registered })
    }

    /// Asks the plugin at `url`, registered with it, for each of `titles`
    /// ([`many`]).
    pub async fn many(&self, url: &str, titles: std::ops::Range<usize>) -> Result<Many, String> {
        many(url, Some(STAND_IN_KEY), titles).await
    }

    /// Has `readers` read a file of the plugin at `url`, registered with it
    /// ([`read_slowly`]).
    pub async fn read_slowly(&self, url: &str, readers: usize) -> Result<Option<Reading>, String> {
        read_slowly(url, Some(STAND_IN_KEY), readers).await
    }

    /// Where a plugin registers with it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits up to `within` for the plugin at `url` to register and take
    /// its key, then [`check`]s it with that key.
    pub async fn check(&self, url: &str, within: Duration, writes: Writes) -> Vec<Finding> {
        let mut registered = self.registered.clone();
        let problem = match tokio::time::timeout(within, registered.wait_for(Option::is_some)).await {
            Ok(Ok(r)) => r.as_ref().and_then(|r| r.as_ref().err()).map(|e| format!("not a registration: {e}")),
            _ => Some(format!("didn't register within {within:?}")),
        };
        if problem.is_some() {
            return vec![Finding { check: "registers".into(), problem }];
        }
        // It has the key once it refuses calls without it; the check
        // finds it if it never does.
        let plugin = Plugin::at(url, None);
        let unknown = format!("/v1/capabilities/{UNKNOWN}");
        // told: by the check below, which asks the same.
        let _ = tokio::time::timeout(within, async {
            while !matches!(
                plugin.call(Method::POST, &unknown, Some(json!({}))).await,
                Ok((StatusCode::UNAUTHORIZED, _))
            ) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        let mut findings = vec![Finding { check: "registers".into(), problem: None }];
        findings.extend(check(url, Some(STAND_IN_KEY), writes).await);
        findings
    }
}

/// Whether `manifests` agree on their fields: a finding for each field
/// declared two ways within a media type, or one saying none is.
pub fn fields_agree(manifests: &[Manifest]) -> Vec<Finding> {
    let conflicts = palantarr_sdk::field_conflicts(manifests);
    if conflicts.is_empty() {
        return vec![Finding { check: "fields-agree".into(), problem: None }];
    }
    conflicts.iter().map(|c| Finding { check: "fields-agree".into(), problem: Some(c.to_string()) }).collect()
}

/// Whether each of `manifests` offering a library names a field to browse
/// each media type of it by ([`palantarr_sdk::MediaType::browse_by`]): a
/// finding for each that doesn't, or one saying all do.
pub fn libraries_browsed(manifests: &[Manifest]) -> Vec<Finding> {
    let finding = |problem| Finding { check: "libraries-browsed".into(), problem };
    let listed = |m: &Manifest, t: &str| {
        let mut offers = m.offers.iter().filter(|o| o.capability == palantarr_sdk::service::LIBRARY);
        offers.any(|o| o.media_types.is_empty() || o.media_types.iter().any(|of| of == t))
    };
    let unnamed: Vec<Finding> = manifests
        .iter()
        .flat_map(|m| m.media_types.iter().map(move |t| (m, t)))
        .filter(|(m, t)| t.browse_by.is_none() && listed(m, &t.id))
        .map(|(m, t)| finding(Some(format!("{}: media type {:?} names no browse_by", m.id, t.id))))
        .collect();
    if unnamed.is_empty() { vec![finding(None)] } else { unnamed }
}

/// Whether each of `manifests` listing titles and giving their files
/// (`assets`) also says what one is (`lookup`): without it the server can't
/// tell its rating, so an age limit doesn't hold on its files. A finding for
/// each that doesn't, or one saying all do.
pub fn files_rated(manifests: &[Manifest]) -> Vec<Finding> {
    looked_up(manifests, "files-rated", "assets without lookup, so no rating holds on them", |m| {
        m.offers(service::LIBRARY) && m.offers(service::ASSETS)
    })
}

/// Whether each of `manifests` taking requests also says what a title is
/// (`lookup`): the server checks a request by it, so without it one that's
/// shown as there to ask for may be refused. A finding for each that
/// doesn't, or one saying all do.
pub fn requests_described(manifests: &[Manifest]) -> Vec<Finding> {
    let lacking = "request without lookup, so a limit can refuse what it shows";
    looked_up(manifests, "requests-described", lacking, |m| m.offers(service::REQUEST))
}

/// `check`: whether each of `manifests` that `needs` it offers `lookup`,
/// one that doesn't `lacking` it.
fn looked_up(manifests: &[Manifest], check: &str, lacking: &str, needs: impl Fn(&Manifest) -> bool) -> Vec<Finding> {
    let finding = |problem| Finding { check: check.into(), problem };
    let without: Vec<Finding> = manifests
        .iter()
        .filter(|m| needs(m) && !m.offers(service::LOOKUP))
        .map(|m| finding(Some(format!("{}: offers {lacking}", m.id))))
        .collect();
    if without.is_empty() { vec![finding(None)] } else { without }
}

/// Whether each fill of `manifests` is for a slot the shell or one of them
/// has: a finding for each that isn't, or one saying all are.
pub fn fills_placed(manifests: &[Manifest]) -> Vec<Finding> {
    let finding = |problem| Finding { check: "fills-placed".into(), problem };
    let lost: Vec<Finding> = manifests
        .iter()
        .flat_map(|m| misplaced(m, manifests).map(move |f| finding(Some(format!("{}: {}", m.id, nowhere(f))))))
        .collect();
    if lost.is_empty() { vec![finding(None)] } else { lost }
}

/// The findings, a line each.
pub fn report(findings: &[Finding]) -> String {
    findings
        .iter()
        .map(|f| match &f.problem {
            None => format!("ok   {}\n", f.check),
            Some(p) => format!("FAIL {}: {p}\n", f.check),
        })
        .collect()
}

#[derive(Clone)]
struct Plugin<'a> {
    url: &'a str,
    key: Option<&'a str>,
    http: reqwest::Client,
    /// Asked for what it offers: answering it's unsupported (501) fails.
    offering: bool,
    /// Whom it's asked for, as the server says it; no one when `None`.
    user: Option<&'a str>,
    /// The images it gave, each with the path that first did.
    images: Arc<Mutex<BTreeMap<String, String>>>,
}

impl<'a> Plugin<'a> {
    fn at(url: &'a str, key: Option<&'a str>) -> Self {
        Plugin { url, key, http: reqwest::Client::new(), offering: false, user: None, images: Arc::default() }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> Result<reqwest::Response, String> {
        let req = self.asking(method, path);
        body.iter().fold(req, |req, b| req.json(b)).send().await.map_err(|e| format!("no answer: {e}"))
    }

    /// `path`, the part of it `range` says.
    async fn ranged(&self, path: &str, range: &str) -> Result<reqwest::Response, String> {
        self.asking(Method::GET, path).header("range", range).send().await.map_err(|e| format!("no answer: {e}"))
    }

    fn asking(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.request(method, format!("{}{path}", self.url));
        if let Some(k) = self.key {
            req = req.header(KEY_HEADER, k);
        }
        if let Some(user) = self.user {
            req = req.header(USER_HEADER, user).header(GRANT_HEADER, UNKNOWN);
        }
        req
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<(StatusCode, String), String> {
        let r = self.send(method, path, body).await?;
        let status = r.status();
        Ok((status, r.text().await.map_err(|e| format!("a broken answer: {e}"))?))
    }

    /// Its answer as a `T`; `None` for an error that says why.
    async fn answer<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Option<T>, String> {
        let (status, text) = self.call(method, path, body).await?;
        if status.is_success() {
            if let (Ok(value), Ok(mut given)) = (serde_json::from_str(&text), self.images.lock()) {
                collect_images(&value, path.trim_start_matches("/v1/"), &mut given);
            }
            return serde_json::from_str(&text).map(Some).map_err(|e| format!("not the contract's shape: {e}"));
        }
        if self.offering && status == StatusCode::NOT_IMPLEMENTED {
            return Err(format!("offered, but answered {status}"));
        }
        says_why(status, &text).map(|()| None)
    }

    async fn shape<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<Value>) -> Result<(), String> {
        self.answer::<T>(method, path, body).await.map(|_| ())
    }
}

/// Whether an error's `text` is `{"error": "…"}`.
fn says_why(status: StatusCode, text: &str) -> Result<(), String> {
    match serde_json::from_str::<ErrorBody>(text) {
        Ok(_) => Ok(()),
        Err(_) => Err(format!("answered {status} without {{\"error\": \"…\"}}")),
    }
}

fn ok(status: StatusCode) -> Result<(), String> {
    match status.is_success() {
        true => Ok(()),
        false => Err(format!("answered {status}")),
    }
}
