//! The registries: the sources an admin set, and reading their indexes
//! (and the icons they name), cached a while.

use std::time::{Duration, Instant};

use palantarr_sdk::{
    CarriedIndex, Resolved, SettingSource,
    index::{self, BUNDLED_INDEX, DEFAULT_INDEX, Index, Listing, Named},
    runtime::{self},
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::Registry;

/// How long a fetched index is used before it's fetched again.
const FRESH: Duration = Duration::from_secs(600);

/// The most an index, and an icon, may be.
const INDEX_MAX: u64 = 4 << 20;

const ICON_MAX: u64 = 256 << 10;

/// The most a screenshot image may be.
const SCREENSHOT_MAX: u64 = 4 << 20;

/// One registry, as read.
#[derive(Debug, Clone, Serialize)]
pub struct Loaded {
    pub url: String,
    /// Why it couldn't be read, if it couldn't.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Said beside its listings, e.g. that they're the bundled copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Default keyless cosign signer declared by this registry, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signer: Option<index::Signer>,
    #[serde(skip)]
    pub listings: Vec<Listing>,
    /// The registries it names, read after the configured ones.
    #[serde(skip)]
    pub named: Vec<Named>,
}

/// A registry the store reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    /// Its plugins install without a verified signature.
    pub allow_unsigned: bool,
}

#[derive(Default)]
pub(crate) struct Cache {
    key: String,
    at: Option<Instant>,
    loaded: Vec<Loaded>,
}

impl Registry {
    /// Every configured registry, then those they name, from the cache
    /// while it's fresh.
    pub(crate) async fn registries(&self, refresh: bool) -> Vec<Loaded> {
        let settings = runtime::settings();
        let urls: Vec<String> = sources(&settings).into_iter().map(|s| s.url).collect();
        let key = cache_key(&settings, &urls);
        let mut cache = self.cache.lock().await;
        let fresh = cache.at.is_some_and(|at| at.elapsed() < FRESH) && cache.key == key;
        if !fresh || refresh {
            let mut loaded = vec![];
            for url in urls.iter().map(String::as_str) {
                loaded.push(if url == DEFAULT_INDEX { default_source(&settings).await } else { load(url).await });
            }
            let named = index::named(loaded.iter().flat_map(|l| &l.named), |url| urls.iter().any(|u| u == url));
            loaded.extend(futures::future::join_all(named.iter().map(async |r| held(r, load(&r.url).await))).await);
            *cache = Cache { key, at: Some(Instant::now()), loaded };
        }
        cache.loaded.clone()
    }
}

/// What the registry `named` lists, signed by who it's named with. Those
/// it names aren't followed.
fn held(named: &Named, read: Loaded) -> Loaded {
    let signer = Some(named.signer.clone());
    Loaded { signer, listings: named.held(read.listings), named: vec![], ..read }
}

/// What a read of `urls`, as `settings` name them, is kept under.
fn cache_key(settings: &Resolved, urls: &[String]) -> String {
    format!("{:?}\n{}", settings.sources.get("indexes"), urls.join("\n"))
}

/// palantarr's own registry: with no source set, a release's server gives
/// the release's own; else what it lists now, or the copy this build or the
/// server carries where it can't be read.
async fn default_source(settings: &Resolved) -> Loaded {
    let unset = !matches!(settings.sources.get("indexes"), Some(SettingSource::Env | SettingSource::Stored));
    if unset
        && let Some(carried) = carried_by_server().await
        && index::is_release(&carried.version)
    {
        let released = load_carried(&carried).await;
        if released.error.is_none() {
            return released;
        }
    }
    let now = load(DEFAULT_INDEX).await;
    if now.error.is_none() {
        return now;
    }
    let bundled = load(BUNDLED_INDEX).await;
    match carried_by_server().await {
        Some(carried) if bundled.error.is_some() => fallback(now, load_carried(&carried).await),
        _ => fallback(now, bundled),
    }
}

/// The index the server's build carries: a component has no files to read
/// one of its own from.
async fn carried_by_server() -> Option<CarriedIndex> {
    match runtime::host()?.carried_index().await {
        Ok(carried) => carried,
        Err(e) => {
            palantarr_sdk::log::warn!(error = e; "the server's own registry index can't be read");
            None
        }
    }
}

/// That index as a registry at its address, where its icons are.
async fn load_carried(carried: &CarriedIndex) -> Loaded {
    let url = index::published_at(&carried.version);
    let read = listed(&url, &carried.index).await;
    let note = format!("The plugins of palantarr {}, as its server carries them.", carried.version);
    Loaded { note: Some(note), ..as_read(&url, read) }
}

/// The sources the settings name, in order, once each.
pub fn sources(s: &palantarr_sdk::Resolved) -> Vec<Source> {
    let mut out: Vec<Source> = vec![];
    for e in s.list("indexes").unwrap_or_default() {
        let Some(url) = palantarr_sdk::plugin::text(e, "url") else {
            continue;
        };
        if out.iter().any(|o| o.url == url) {
            continue;
        }
        let allow_unsigned = e.get("allowUnsigned").and_then(Value::as_bool).unwrap_or(false);
        out.push(Source { url: url.to_owned(), allow_unsigned });
    }
    out
}

/// Each source as the page lists it: how it was read, how many plugins it
/// lists, who signs them and whether unsigned installs are allowed.
pub fn source_rows(loaded: &[Loaded], sources: &[Source]) -> Vec<Value> {
    loaded
        .iter()
        .map(|r| {
            let allow_unsigned = sources.iter().any(|s| s.url == r.url && s.allow_unsigned);
            // As it serializes (nothing for what it hasn't), with its count
            // and switch.
            let mut row = serde_json::to_value(r).unwrap_or_default();
            row["plugins"] = json!(r.listings.len());
            row["allow_unsigned"] = json!(allow_unsigned);
            row
        })
        .collect()
}

/// An index, from a URL or a file, with its icons made `data:` URLs.
pub async fn load(location: &str) -> Loaded {
    let read = match read(location, INDEX_MAX).await {
        Ok(text) => listed(location, &text).await,
        Err(e) => Err(e.why),
    };
    as_read(location, read)
}

fn as_read(location: &str, read: Result<Index, String>) -> Loaded {
    let (error, index) = match read {
        Ok(index) => (None, Some(index)),
        Err(e) => (Some(e), None),
    };
    let (signer, listings, named) = index.map(|i| (i.signer, i.plugins, i.registries)).unwrap_or_default();
    Loaded { url: location.into(), error, note: None, signer, listings, named }
}

/// palantarr's own registry couldn't be read: the copy this build shipped
/// with instead, saying so. Without a readable copy, the original failure.
pub fn fallback(primary: Loaded, bundled: Loaded) -> Loaded {
    if bundled.error.is_some() {
        return primary;
    }
    let why = primary.error.unwrap_or_default();
    Loaded {
        note: Some(format!(
            "{} couldn't be read ({why}): showing the list this release shipped with.",
            told(&primary.url)
        )),
        ..bundled
    }
}

/// `url` as told to users: without credentials, query or fragment.
fn told(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            if path.is_empty() { format!("{scheme}://{host}") } else { format!("{scheme}://{host}/{path}") }
        }
        None => url.to_owned(),
    }
}

/// The index `text`, at `location`, with its icons made `data:` URLs.
async fn listed(location: &str, text: &str) -> Result<Index, String> {
    let mut index = Index::parse(text)?;
    let problems = index.problems();
    if !problems.is_empty() {
        return Err(format!("not a valid index: {}", problems.join("; ")));
    }
    // Once one's host doesn't answer, no other is waited for.
    let mut answering = true;
    for l in &mut index.plugins {
        l.icon = if answering || l.icon.starts_with("data:") {
            icon(location, &l.icon).await.unwrap_or_else(|Unreachable| {
                answering = false;
                String::new()
            })
        } else {
            String::new()
        };
    }
    Ok(index)
}

/// An icon as a `data:` URL; empty if it can't be read (the store shows a
/// placeholder), unless it's that its host doesn't answer.
async fn icon(base: &str, icon: &str) -> Result<String, Unreachable> {
    if icon.starts_with("data:") {
        return Ok(icon.into());
    }
    let Some(at) = index::resolve(base, icon) else {
        return Ok(String::new());
    };
    match read(&at, ICON_MAX).await {
        Ok(svg) if svg.contains("<svg") => Ok(index::svg_data_url(&svg)),
        Err(Unread { unreachable: true, .. }) => Err(Unreachable),
        _ => Ok(String::new()),
    }
}

/// A host that doesn't answer.
struct Unreachable;

/// Why something wasn't read, and whether its host didn't answer at all.
struct Unread {
    why: String,
    unreachable: bool,
}

impl From<String> for Unread {
    fn from(why: String) -> Self {
        Unread { why, unreachable: false }
    }
}

/// The text of a plugin's Helm values file, at `url`.
pub(crate) async fn values_file(url: &str) -> Result<String, String> {
    read(url, INDEX_MAX).await.map_err(|e| e.why)
}

/// A screenshot's bytes and MIME type, resolved against `base`.
pub async fn screenshot_bytes(base: &str, src: &str) -> Result<(Vec<u8>, &'static str), String> {
    let at = index::resolve(base, src).ok_or_else(|| format!("disallowed screenshot path '{src}'"))?;
    let mime = index::screenshot_type(src).ok_or_else(|| format!("unsupported screenshot type '{src}'"))?;
    let bytes = read_bytes(&at, SCREENSHOT_MAX).await.map_err(|e| e.why)?;
    Ok((bytes, mime))
}

async fn read_bytes(location: &str, max: u64) -> Result<Vec<u8>, Unread> {
    if location.starts_with("http://") || location.starts_with("https://") {
        let res = palantarr_sdk::http::Client::new()
            .get(location)
            .timeout(Duration::from_secs(10))
            .max_bytes(max)
            .send()
            .await
            .map_err(|e| Unread { why: format!("couldn't fetch it: {e}"), unreachable: true })?;
        if !res.is_success() {
            return Err(format!("it answered {}", res.status()).into());
        }
        Ok(res.into_bytes())
    } else {
        Ok(read_file_bytes(location.trim_start_matches("file://"), max)?)
    }
}

async fn read(location: &str, max: u64) -> Result<String, Unread> {
    let bytes = read_bytes(location, max).await?;
    Ok(String::from_utf8(bytes).map_err(|e| format!("couldn't read it: {e}"))?)
}

/// A local file (the check tool, a mounted registry): read in place. A
/// WebAssembly component has no files: its indexes are URLs.
#[cfg(not(target_arch = "wasm32"))]
fn read_file_bytes(path: &str, max: u64) -> Result<Vec<u8>, String> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > max) {
        return Err(format!("couldn't read it: over {max} bytes"));
    }
    std::fs::read(path).map_err(|e| format!("couldn't read it: {e}"))
}

#[cfg(target_arch = "wasm32")]
fn read_file_bytes(_: &str, _: u64) -> Result<Vec<u8>, String> {
    Err("a file can't be read here: give a registry's URL".into())
}

#[cfg(test)]
impl Registry {
    /// One that has just read `loaded`.
    pub(crate) async fn having_read(loaded: Vec<Loaded>) -> Self {
        let registry = Registry::new();
        let settings = runtime::settings();
        let urls: Vec<String> = sources(&settings).into_iter().map(|s| s.url).collect();
        let key = cache_key(&settings, &urls);
        *registry.cache.lock().await = Cache { key, at: Some(Instant::now()), loaded };
        registry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings, settings_for, tests::listing};

    fn resolved(stored: &[(&str, Value)], env: Option<&str>) -> palantarr_sdk::Resolved {
        let stored = stored.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        let env = env.map(str::to_owned);
        palantarr_sdk::Resolved::resolve("registry", &settings(), &stored, |n| {
            (n == "PALANTARR_REGISTRY_INDEXES").then(|| env.clone()).flatten()
        })
    }

    #[test]
    fn with_no_sources_set_the_store_reads_palantarrs_own() {
        assert_eq!(sources(&resolved(&[], None)), [Source { url: DEFAULT_INDEX.into(), allow_unsigned: false }]);
    }

    #[test]
    fn a_releases_store_lists_the_releases_own_plugins() {
        let release =
            palantarr_sdk::Resolved::resolve("registry", &settings_for("1.2.0"), &Default::default(), |_| None);
        assert_eq!(sources(&release), [Source { url: BUNDLED_INDEX.into(), allow_unsigned: false }]);
    }

    #[test]
    fn sources_are_a_list_each_maybe_allowing_unsigned_installs() {
        let stored = json!([
            { "url": "https://a.example/index.yaml", "allowUnsigned": true },
            { "url": "file:///srv/b.yaml" },
            { "url": "https://a.example/index.yaml" },
        ]);
        assert_eq!(
            sources(&resolved(&[("indexes", stored)], None)),
            [
                Source { url: "https://a.example/index.yaml".into(), allow_unsigned: true },
                Source { url: "file:///srv/b.yaml".into(), allow_unsigned: false },
            ]
        );
    }

    #[test]
    fn the_environment_names_sources_as_comma_separated_urls_and_wins() {
        let env = resolved(
            &[("indexes", json!([{ "url": "https://ignored.example/i.yaml" }]))],
            Some("file:///a.yaml, https://b.example/i.yaml"),
        );
        let urls: Vec<_> = sources(&env).into_iter().map(|s| s.url).collect();
        assert_eq!(urls, ["file:///a.yaml", "https://b.example/i.yaml"]);
    }

    #[test]
    fn each_source_says_how_it_was_read_and_what_it_allows() {
        let read = Loaded {
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![listing("x"), listing("y")],
            named: vec![],
        };
        let broken = Loaded {
            url: "b".into(),
            error: Some("404".into()),
            note: None,
            signer: None,
            listings: vec![],
            named: vec![],
        };
        let srcs =
            [Source { url: "a".into(), allow_unsigned: true }, Source { url: "b".into(), allow_unsigned: false }];
        let rows = source_rows(&[read, broken], &srcs);
        assert_eq!((rows[0]["plugins"].clone(), rows[0]["allow_unsigned"].clone()), (json!(2), json!(true)));
        // One that was read says nothing of an error, a note or a signer it hasn't.
        assert!(["error", "note", "signer"].iter().all(|k| rows[0].get(k).is_none()), "{}", rows[0]);
        assert_eq!((rows[1]["error"].clone(), rows[1]["allow_unsigned"].clone()), (json!("404"), json!(false)));
    }

    #[tokio::test]
    async fn an_index_file_is_read_with_its_icons_inlined() {
        let tmp = palantarr_sdk::testing::TempDir::new("registry");
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(dir.join("icons/x.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        std::fs::write(
            dir.join("index.yaml"),
            "version: 1\nplugins:\n  - {id: x, name: X, description: d, kind: native, status: planned, icon: icons/x.svg}\n",
        )
        .unwrap();
        let loaded = load(dir.join("index.yaml").to_str().unwrap()).await;
        assert_eq!(loaded.error, None);
        assert!(loaded.listings[0].icon.starts_with("data:image/svg+xml,%3Csvg"), "{}", loaded.listings[0].icon);
        let missing = load(dir.join("nope.yaml").to_str().unwrap()).await;
        assert!(missing.error.unwrap().starts_with("couldn't read it"));
    }

    #[test]
    fn a_registry_another_names_is_signed_as_its_named_and_names_none() {
        let signer = index::Signer::new("https://issuer.example", "theirs");
        let named = Named { url: "https://registry.example/i.yaml".into(), signer: signer.clone() };
        let theirs = Loaded {
            signer: Some(index::Signer::new("https://issuer.example", "another")),
            listings: vec![Listing { signer: Some(index::Signer::new("https://else.example", "x")), ..listing("x") }],
            named: vec![named.clone()],
            error: None,
            ..unread(&named.url, "")
        };
        let shown = held(&named, theirs);
        assert_eq!((shown.signer, shown.listings[0].signer.as_ref(), shown.named.len()), (Some(signer), None, 0));
        // One that can't be read is still shown, with why.
        assert_eq!(held(&named, unread(&named.url, "it answered 404")).error.as_deref(), Some("it answered 404"));
    }

    #[tokio::test]
    async fn a_releases_carried_index_is_listed_at_its_tag() {
        let entry = "{id: x, name: X, description: d, kind: native, status: planned, icon: 'data:image/svg+xml,x'}";
        let carried = CarriedIndex { version: "1.2.0".into(), index: format!("version: 1\nplugins:\n  - {entry}\n") };
        let loaded = load_carried(&carried).await;
        assert_eq!((loaded.error, loaded.listings.len()), (None, 1));
        assert!(loaded.url.contains("/v1.2.0/registry/"), "its pictures are the release's: {}", loaded.url);
        assert!(loaded.note.unwrap().contains("1.2.0"));
    }

    #[tokio::test]
    async fn icons_on_a_host_that_doesnt_answer_are_asked_for_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}/index.yaml", listener.local_addr().unwrap());
        let count = asked.clone();
        tokio::spawn(async move {
            // Takes the call and hangs up.
            while let Ok((gone, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                drop(gone);
            }
        });
        let entry = |id: &str| {
            format!("  - {{id: {id}, name: X, description: d, kind: native, status: planned, icon: icons/x.svg}}\n")
        };
        let text = format!("version: 1\nplugins:\n{}", ["a", "b", "c", "d"].map(entry).concat());
        let listings = listed(&at, &text).await.unwrap().plugins;
        assert!(listings.len() == 4 && listings.iter().all(|l| l.icon.is_empty()));
        // One icon, its client's retries included.
        assert!(asked.load(Ordering::SeqCst) < 4, "{asked:?}");
    }

    #[tokio::test]
    async fn screenshot_bytes_reads_local_images_and_rejects_traversal() {
        let tmp = palantarr_sdk::testing::TempDir::new("registry-shots");
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("screenshots")).unwrap();
        std::fs::write(dir.join("screenshots/a.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let base = dir.join("index.yaml");
        let (bytes, mime) = screenshot_bytes(base.to_str().unwrap(), "screenshots/a.png").await.unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");
        assert!(screenshot_bytes(base.to_str().unwrap(), "../a.png").await.is_err());
        assert!(screenshot_bytes(base.to_str().unwrap(), "screenshots/missing.png").await.is_err());
        // Never SVG, which the server's image proxy refuses.
        std::fs::write(dir.join("screenshots/b.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        assert!(screenshot_bytes(base.to_str().unwrap(), "screenshots/b.svg").await.is_err());
    }

    /// `url`, unread for `error`.
    fn unread(url: &str, error: &str) -> Loaded {
        Loaded { url: url.into(), error: Some(error.into()), note: None, signer: None, listings: vec![], named: vec![] }
    }

    #[test]
    fn an_unreadable_default_falls_back_to_the_bundled_copy_and_says_so() {
        let failed = unread(DEFAULT_INDEX, "it answered 404");
        let bundled = Loaded { error: None, listings: vec![listing("one")], ..unread(BUNDLED_INDEX, "") };
        let shown = fallback(failed.clone(), bundled);
        assert_eq!((shown.url.as_str(), shown.error, shown.listings.len()), (BUNDLED_INDEX, None, 1));
        assert!(shown.note.unwrap().contains("it answered 404"));

        // No bundled copy either: the original failure stands.
        let none = unread(BUNDLED_INDEX, "no file");
        assert_eq!(fallback(failed, none).error.as_deref(), Some("it answered 404"));
    }

    #[test]
    fn a_fallback_note_names_the_registry_without_its_credentials_or_query() {
        let failed = unread("https://ada:hunter2@registry.example/index.yaml?token=s3cret", "it answered 404");
        let bundled = Loaded { error: None, listings: vec![listing("one")], ..unread(BUNDLED_INDEX, "") };
        let note = fallback(failed, bundled).note.unwrap();
        assert!(note.contains("https://registry.example/index.yaml"), "{note}");
        assert!(!note.contains("hunter2") && !note.contains("s3cret") && !note.contains("ada"), "{note}");
    }
}
