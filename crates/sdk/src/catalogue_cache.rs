//! A catalogue's titles kept from its upstream: in the plugin's store, those
//! asked for last held in memory too (only there without a host), up to
//! [`HELD_BYTES`]; served while fresh, and served stale, noted, while the
//! upstream is down. The plugin says how a title is fetched and what it's
//! keyed by.

use std::{
    future::Future,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    CatalogueTitle, Setting, SettingKind, StoreBound,
    least_used::LeastUsed,
    plugin::PluginError,
    runtime::{self, Expect},
    settings::Resolved,
    sync::Locked,
};

/// The setting for how long a title is fresh, in hours.
pub const TTL_SETTING: &str = "cacheTtlHours";
pub const DEFAULT_TTL_HOURS: u64 = 24;
const COLLECTION: &str = "cache";
/// The most the titles in the store take, in MiB: tens of thousands.
const STORED_MB: u32 = 64;
/// The most the titles held in memory take, as JSON: a few thousand. The rest
/// are read from the store as they're asked for.
const HELD_BYTES: usize = 4 << 20;
/// What a title held takes beside its text and its key.
const BESIDE_ITS_TEXT: usize = 128;

/// The [`TTL_SETTING`] declaration: `what` is cached, `upstream` is where from.
pub fn ttl_setting(what: &str, upstream: &str) -> Setting {
    Setting::new(TTL_SETTING, "Keep details for (hours)", SettingKind::Number)
        .default_value(DEFAULT_TTL_HOURS)
        .describe(format!(
            "How long {what} details are kept before {upstream} is asked for them again, 1 to 720 hours. While it can't be reached, those kept are used."
        ))
}

/// [`TTL_SETTING`]'s value, 1 to 720 hours.
pub fn ttl_hours(settings: &Resolved) -> u64 {
    settings.number(TTL_SETTING).map(|n| (n.round() as i64).clamp(1, 720) as u64).unwrap_or(DEFAULT_TTL_HOURS)
}

/// The bound its plugin's manifest declares on what this keeps
/// ([`Manifest::store_bounds`](crate::Manifest::store_bounds)).
pub fn store_bound() -> StoreBound {
    StoreBound::new(COLLECTION, STORED_MB)
}

/// An answer as the store keeps it: a title, or another answer
/// ([`CatalogueCache::kept`]).
#[derive(Debug, Serialize, Deserialize)]
struct Cached<T> {
    title: T,
    cached_at: DateTime<Utc>,
}

/// An answer as memory holds it: as JSON, a fraction of what it takes read.
#[derive(Clone, Debug)]
struct Held {
    title: Arc<str>,
    cached_at: DateTime<Utc>,
    /// Found, not asked for yet: not in the store.
    found: bool,
}

/// See the module.
#[derive(Clone)]
pub struct CatalogueCache {
    held: Arc<Mutex<LeastUsed<String, Held>>>,
    stale: Arc<Mutex<Option<String>>>,
}

impl Default for CatalogueCache {
    fn default() -> Self {
        CatalogueCache { held: Arc::new(Mutex::new(LeastUsed::new(HELD_BYTES))), stale: Arc::default() }
    }
}

impl CatalogueCache {
    /// `title` under `key`, as if kept at `cached_at` (for tests).
    pub fn seed(&self, key: &str, title: CatalogueTitle, cached_at: DateTime<Utc>) {
        self.seed_kept(key, title, cached_at);
    }

    /// `answer` under `key`, as if kept at `cached_at` (for tests).
    pub fn seed_kept<T: Serialize>(&self, key: &str, answer: T, cached_at: DateTime<Utc>) {
        let title = serde_json::to_string(&answer).expect("a title is JSON");
        self.hold(key, Held { title: title.into(), cached_at, found: false });
    }

    fn hold(&self, key: &str, held: Held) {
        let size = key.len() + held.title.len() + BESIDE_ITS_TEXT;
        self.held.locked().insert(key.to_owned(), held, size);
    }

    /// Holds `title`, found by a search or a calendar, under `key` as of now:
    /// in memory alone until it's asked for itself, so what searches find
    /// doesn't put out of the store what's asked for.
    pub fn found(&self, key: &str, title: &CatalogueTitle) {
        let title = serde_json::to_string(title).expect("a title is JSON");
        self.hold(key, Held { title: title.into(), cached_at: Utc::now(), found: true });
    }

    async fn keep<T: Serialize>(&self, key: &str, answer: &T) {
        let title = match serde_json::to_string(answer) {
            Ok(title) => title,
            Err(e) => {
                crate::log::warn!(key = key, error = e; "a title that isn't JSON isn't kept");
                return;
            }
        };
        let entry = Cached { title: answer, cached_at: Utc::now() };
        self.hold(key, Held { title: title.into(), cached_at: entry.cached_at, found: false });
        Self::store(key, &entry).await;
    }

    async fn store<T: Serialize>(key: &str, entry: &Cached<T>) {
        if let Some(host) = runtime::host() {
            // told: logged as it's written.
            let _ = host.store().put(COLLECTION, key, entry, Expect::Any).await;
        }
    }

    async fn get(&self, key: &str) -> Option<Held> {
        let hit = self.held.locked().get(key).cloned();
        if let Some(mut hit) = hit {
            if hit.found {
                hit.found = false;
                self.hold(key, hit.clone());
                let title: serde_json::Value = serde_json::from_str(&hit.title).expect("held as JSON");
                Self::store(key, &Cached { title, cached_at: hit.cached_at }).await;
            }
            return Some(hit);
        }
        let host = runtime::host()?;
        let doc = host.store().get::<Cached<serde_json::Value>>(COLLECTION, key).await;
        let doc =
            doc.inspect_err(|e| crate::log::warn!(key = key, error = e; "a kept title can't be read: asked again"));
        let Cached { title, cached_at } = doc.ok().flatten()?.value;
        let held = Held { title: title.to_string().into(), cached_at, found: false };
        self.hold(key, held.clone());
        Some(held)
    }

    /// The title under `key`: kept, if younger than `ttl_hours`; otherwise
    /// `fetch`ed and kept. When `fetch` fails, a title kept before is
    /// served and noted ([`Self::checked`]).
    pub async fn lookup(
        &self,
        key: &str,
        ttl_hours: u64,
        fetch: impl Future<Output = Result<Option<CatalogueTitle>, PluginError>>,
    ) -> Result<Option<CatalogueTitle>, PluginError> {
        self.kept(key, ttl_hours, fetch).await
    }

    /// Any answer under `key` (a list of titles, say), kept as
    /// [`Self::lookup`] keeps a title. One kept in another shape is asked
    /// again.
    pub async fn kept<T: Serialize + serde::de::DeserializeOwned>(
        &self,
        key: &str,
        ttl_hours: u64,
        fetch: impl Future<Output = Result<Option<T>, PluginError>>,
    ) -> Result<Option<T>, PluginError> {
        let held = self.get(key).await.and_then(|c| Some((serde_json::from_str::<T>(&c.title).ok()?, c.cached_at)));
        let fresh = held
            .as_ref()
            .is_some_and(|(_, at)| Utc::now().signed_duration_since(*at) < Duration::hours(ttl_hours as i64));
        let kept = held.map(|(answer, _)| answer);
        if fresh {
            return Ok(kept);
        }
        match fetch.await {
            Ok(Some(answer)) => {
                self.keep(key, &answer).await;
                Ok(Some(answer))
            }
            Ok(None) => Ok(None),
            Err(err) => match kept {
                Some(stale) => {
                    if let Ok(mut note) = self.stale.lock() {
                        *note = Some(format!("serving stale cached metadata: {err}"));
                    }
                    Ok(Some(stale))
                }
                None => Err(err),
            },
        }
    }

    /// The upstream answered: nothing is served stale.
    pub fn reached(&self) {
        if let Ok(mut note) = self.stale.lock() {
            *note = None;
        }
    }

    /// A failed upstream check's message: `err`, and whether stale titles
    /// are being served.
    pub fn checked(&self, err: &PluginError) -> String {
        match self.stale.lock().ok().and_then(|n| n.clone()) {
            Some(note) => format!("{err} ({note})"),
            None => err.to_string(),
        }
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;

    fn title(name: &str) -> CatalogueTitle {
        CatalogueTitle { id: "1".into(), media_type: "thing".into(), title: name.into(), ..Default::default() }
    }

    fn down() -> PluginError {
        PluginError::Upstream("upstream returned HTTP 503".into())
    }

    #[tokio::test]
    async fn a_fresh_title_is_served_without_asking() {
        let cache = CatalogueCache::default();
        cache.seed("k", title("Kept"), Utc::now());
        let got = cache.lookup("k", 24, async { panic!("asked") }).await.unwrap();
        assert_eq!(got.unwrap().title, "Kept");
    }

    #[tokio::test]
    async fn a_lapsed_title_is_fetched_and_kept() {
        let cache = CatalogueCache::default();
        cache.seed("k", title("Old"), Utc::now() - Duration::hours(48));
        let got = cache.lookup("k", 24, async { Ok(Some(title("New"))) }).await.unwrap();
        assert_eq!(got.unwrap().title, "New");
        let again = cache.lookup("k", 24, async { panic!("asked") }).await.unwrap();
        assert_eq!(again.unwrap().title, "New");
    }

    #[tokio::test]
    async fn while_the_upstream_is_down_a_lapsed_title_is_served_and_noted() {
        let cache = CatalogueCache::default();
        cache.seed("k", title("Old"), Utc::now() - Duration::hours(48));
        let got = cache.lookup("k", 24, async { Err(down()) }).await.unwrap();
        assert_eq!(got.unwrap().title, "Old");
        assert_eq!(
            cache.checked(&down()),
            "upstream: upstream returned HTTP 503 (serving stale cached metadata: upstream: upstream returned HTTP 503)"
        );
        cache.reached();
        assert_eq!(cache.checked(&down()), "upstream: upstream returned HTTP 503");
    }

    #[tokio::test]
    async fn with_nothing_kept_the_failure_is_the_answer() {
        let cache = CatalogueCache::default();
        assert!(cache.lookup("k", 24, async { Err(down()) }).await.is_err());
        assert_eq!(cache.lookup("k", 24, async { Ok(None) }).await.unwrap(), None);
    }

    #[tokio::test]
    async fn any_answer_is_kept_as_a_title_is() {
        let cache = CatalogueCache::default();
        let got = cache.kept("tagged:genre:x", 24, async { Ok(Some(vec![title("A"), title("B")])) }).await.unwrap();
        assert_eq!(got.map(|t| t.len()), Some(2));
        let again: Option<Vec<CatalogueTitle>> =
            cache.kept("tagged:genre:x", 24, async { panic!("asked") }).await.unwrap();
        assert_eq!(again.unwrap()[1].title, "B");
        let lapsed = CatalogueCache::default();
        lapsed.seed_kept("k", vec![title("Old")], Utc::now() - Duration::hours(48));
        let stale: Option<Vec<CatalogueTitle>> = lapsed.kept("k", 24, async { Err(down()) }).await.unwrap();
        assert_eq!(stale.unwrap()[0].title, "Old", "served stale while the upstream is down");
    }

    /// A title that takes about 2 KiB.
    fn long(n: usize) -> CatalogueTitle {
        CatalogueTitle { id: n.to_string(), overview: Some("x".repeat(2 << 10)), ..title(&format!("Title {n}")) }
    }

    #[tokio::test]
    async fn however_many_titles_are_asked_for_memory_holds_so_much() {
        let cache = CatalogueCache::default();
        for n in 0..10_000 {
            cache.found(&n.to_string(), &long(n));
        }
        let mut held = cache.held.locked();
        let kept: usize = (0..10_000).filter_map(|n| held.get(n.to_string().as_str()).map(|h| h.title.len())).sum();
        assert!(kept <= HELD_BYTES, "{kept}");
        assert!(kept > HELD_BYTES / 2, "{kept}: it holds what there's room for");
        assert!(held.get("9999").is_some() && held.get("0").is_none(), "those asked for last");
    }

    #[cfg(feature = "testing")]
    #[tokio::test]
    async fn a_title_memory_let_go_is_the_stores_and_isnt_asked_for_again() {
        let server = crate::testing::FakeServer::start().await;
        server
            .within(async {
                let cache = CatalogueCache::default();
                cache.lookup("first", 24, async { Ok(Some(long(0))) }).await.unwrap();
                for n in 1..=(HELD_BYTES >> 11) {
                    cache.seed(&n.to_string(), long(n), Utc::now());
                }
                assert!(cache.held.locked().get("first").is_none(), "let go");
                let got = cache.lookup("first", 24, async { panic!("asked") }).await.unwrap();
                assert_eq!(got.unwrap().title, "Title 0");
                let stale = cache.lookup("first", 0, async { Err(down()) }).await.unwrap();
                assert_eq!(stale.unwrap().title, "Title 0", "served stale while the upstream is down");
            })
            .await;
    }

    #[cfg(feature = "testing")]
    #[tokio::test]
    async fn a_title_found_is_stored_once_its_asked_for() {
        let server = crate::testing::FakeServer::start().await;
        let stored = async || server.host().store().list_all::<serde_json::Value>(COLLECTION, "", None).await.unwrap();
        server
            .within(async {
                let cache = CatalogueCache::default();
                cache.found("a", &title("Asked for"));
                cache.found("b", &title("Found alone"));
                for _ in 0..2 {
                    let got = cache.lookup("a", 24, async { panic!("asked") }).await.unwrap();
                    assert_eq!(got.unwrap().title, "Asked for");
                }
            })
            .await;
        let keys: Vec<_> = stored().await.into_iter().map(|d| (d.key, d.version)).collect();
        assert_eq!(keys, [("a".to_owned(), 1)], "once, and nothing of what was only found");
    }

    #[test]
    fn the_ttl_is_one_to_720_hours_and_a_day_by_default() {
        let declared = [ttl_setting("film", "Upstream")];
        let with = |v| Resolved::resolve("p", &declared, &BTreeMap::from([(TTL_SETTING.to_owned(), v)]), |_| None);
        assert_eq!(ttl_hours(&Resolved::resolve("p", &declared, &BTreeMap::new(), |_| None)), 24);
        assert_eq!(ttl_hours(&with(json!(0))), 1);
        assert_eq!(ttl_hours(&with(json!(5000))), 720);
        assert_eq!(ttl_hours(&with(json!(6))), 6);
    }
}
