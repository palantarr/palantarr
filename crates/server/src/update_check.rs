//! The Doctor's update check: the running version against the latest
//! published release.
//!
//! The source is `PALANTARR_UPDATE_CHECK`: a URL answering a release as JSON
//! (`tag_name` / `html_url`, or `version` / `url`), or `off`. Unset, it is
//! this project's own releases. The request carries nothing but itself: no
//! version, no instance, no user. The answer is kept for hours, a failure for
//! minutes, so the Doctor doesn't ask on every load; not reaching the source
//! is reported, never a failed check. A build that isn't a release (`local`,
//! a rolling tag) has nothing to compare and doesn't ask.

use std::{
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use palantarr_doctor::{Check, CheckResult, Severity};
use serde::Deserialize;
use tokio::sync::Mutex;

/// This project's own published releases.
pub const DEFAULT_SOURCE: &str = "https://api.github.com/repos/palantarr/palantarr/releases/latest";
/// How long a release found is believed.
const KEEP: Duration = Duration::from_secs(6 * 60 * 60);
/// How long before a failed ask is tried again.
const KEEP_FAILED: Duration = Duration::from_secs(15 * 60);
const TIMEOUT: Duration = Duration::from_secs(5);

/// Where releases are asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Off,
    Url(String),
}

impl Source {
    /// `PALANTARR_UPDATE_CHECK`: unset is [`DEFAULT_SOURCE`]; `off`, `false`,
    /// `0` or empty turn the check off.
    pub fn from_env() -> Self {
        Self::parse(std::env::var("PALANTARR_UPDATE_CHECK").ok().as_deref())
    }

    fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            None => Self::Url(DEFAULT_SOURCE.into()),
            Some("" | "off" | "false" | "0") => Self::Off,
            Some(url) => Self::Url(url.into()),
        }
    }
}

/// The latest release, as the source answers it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Release {
    #[serde(alias = "version")]
    pub tag_name: String,
    #[serde(alias = "url", default)]
    pub html_url: Option<String>,
}

type Answer = Result<Release, String>;

/// The last answer, and when it was had.
#[derive(Clone, Default)]
pub struct Cache(Arc<Mutex<Option<(Instant, Answer)>>>);

/// Process-wide: the Doctor is built per request, the answer outlives it.
static CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);
static HTTP: LazyLock<reqwest::Client> =
    LazyLock::new(|| reqwest::Client::builder().user_agent("palantarr").build().unwrap_or_default());

pub struct UpdateCheck {
    source: Source,
    running: String,
    http: reqwest::Client,
    cache: Cache,
    timeout: Duration,
}

impl UpdateCheck {
    /// From the environment, this build's version and the shared cache.
    pub fn from_env() -> Self {
        Self::new(Source::from_env(), crate::version::version(), HTTP.clone(), CACHE.clone(), TIMEOUT)
    }

    pub fn new(source: Source, running: String, http: reqwest::Client, cache: Cache, timeout: Duration) -> Self {
        Self { source, running, http, cache, timeout }
    }

    /// The cached answer while it's fresh, else the source's. Held across
    /// the ask, so concurrent Doctor loads ask once.
    async fn latest(&self, url: &str) -> Answer {
        let mut cached = self.cache.0.lock().await;
        if let Some((at, answer)) = cached.as_ref() {
            let keep = if answer.is_ok() { KEEP } else { KEEP_FAILED };
            if at.elapsed() < keep {
                return answer.clone();
            }
        }
        let answer = self.ask(url).await;
        *cached = Some((Instant::now(), answer.clone()));
        answer
    }

    async fn ask(&self, url: &str) -> Answer {
        let response = self
            .http
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(self.timeout)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url().to_string())?;
        crate::body::json::<Release>(response, crate::body::RELEASE_MAX).await
    }
}

/// `1.2.3`, `v1.2.3` or `1.2.3-rc.1` as comparable parts; a pre-release
/// sorts before its release. `None` for anything else (a rolling tag, a
/// local build).
fn parse_version(v: &str) -> Option<((u64, u64, u64), bool)> {
    let v = v.trim().strip_prefix('v').unwrap_or(v.trim());
    let (core, pre) = match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || pre == Some("") {
        return None;
    }
    Some(((major, minor, patch), pre.is_none()))
}

/// What the Doctor says, given the running version and the source's answer.
fn verdict(running: &str, answer: &Answer) -> CheckResult {
    let release = match answer {
        Err(e) => return CheckResult::ok(format!("Couldn't check for releases: {e}")),
        Ok(r) => r,
    };
    let latest = &release.tag_name;
    let link = release.html_url.clone();
    match (parse_version(running), parse_version(latest)) {
        (Some(have), Some(out)) if out > have => {
            CheckResult::failed(format!("{latest} is available (running {running})")).with_link(link)
        }
        (Some(_), Some(_)) => CheckResult::ok(format!("Up to date ({running})")),
        _ => CheckResult::ok(format!("The source's latest, {latest}, isn't a version to compare")).with_link(link),
    }
}

#[async_trait]
impl Check for UpdateCheck {
    fn id(&self) -> String {
        "update".into()
    }
    fn label(&self) -> String {
        "Updates".into()
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        match &self.source {
            Source::Off => CheckResult::ok("Not checked (PALANTARR_UPDATE_CHECK=off)"),
            // A local or rolling build has nothing to compare: don't ask.
            Source::Url(_) if parse_version(&self.running).is_none() => {
                CheckResult::ok(format!("Running {}, not a release: nothing to compare", self.running))
            }
            Source::Url(url) => verdict(&self.running, &self.latest(url).await),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Json, Router, http::StatusCode, routing::get};

    fn release(tag: &str) -> Answer {
        Ok(Release { tag_name: tag.into(), html_url: Some(format!("https://example.test/releases/{tag}")) })
    }

    #[test]
    fn the_source_defaults_to_this_projects_releases_and_turns_off() {
        assert_eq!(Source::parse(None), Source::Url(DEFAULT_SOURCE.into()));
        for off in ["off", "false", "0", "", " off "] {
            assert_eq!(Source::parse(Some(off)), Source::Off, "{off:?}");
        }
        assert_eq!(
            Source::parse(Some("https://mirror.test/latest.json")),
            Source::Url("https://mirror.test/latest.json".into())
        );
    }

    #[test]
    fn versions_compare_by_number_and_a_pre_release_comes_first() {
        assert_eq!(parse_version("v1.2.3"), Some(((1, 2, 3), true)));
        assert_eq!(parse_version("1.10.0"), Some(((1, 10, 0), true)));
        assert_eq!(parse_version("1.2.3-rc.1"), Some(((1, 2, 3), false)));
        assert!(parse_version("1.2.3-rc.1") < parse_version("1.2.3"));
        assert!(parse_version("1.9.0") < parse_version("1.10.0"));
        for not in ["local", "latest-main", "20261202-1530", "1.2", ""] {
            assert_eq!(parse_version(not), None, "{not:?}");
        }
    }

    #[test]
    fn up_to_date_when_running_the_latest_or_newer() {
        let r = verdict("1.2.3", &release("v1.2.3"));
        assert!(r.ok, "{}", r.message);
        assert!(r.message.contains("Up to date"), "{}", r.message);
        assert!(verdict("1.3.0", &release("v1.2.3")).ok);
    }

    #[test]
    fn an_update_is_a_warning_with_its_version_and_link() {
        let r = verdict("1.2.3", &release("v1.3.0"));
        assert!(!r.ok);
        assert!(r.message.contains("v1.3.0") && r.message.contains("1.2.3"), "{}", r.message);
        assert_eq!(r.link.as_deref(), Some("https://example.test/releases/v1.3.0"));
    }

    #[test]
    fn a_latest_that_isnt_a_version_is_said_without_a_warning() {
        let r = verdict("1.2.3", &release("nightly"));
        assert!(r.ok && r.message.contains("nightly"), "{}", r.message);
    }

    #[tokio::test]
    async fn a_build_that_isnt_a_release_asks_nothing() {
        let (url, asks) = source(StatusCode::OK, serde_json::json!({ "tag_name": "v9.0.0" }), Duration::ZERO).await;
        for running in ["local", "latest-main", "20261202-1530"] {
            let r = check(&url, running, &Cache::default(), TIMEOUT).run().await;
            assert!(r.ok && r.message.contains(running), "{}", r.message);
        }
        assert_eq!(asks.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn not_reaching_the_source_is_said_but_never_fails() {
        let r = verdict("1.2.3", &Err("connection refused".into()));
        assert!(r.ok);
        assert!(r.message.starts_with("Couldn't check"), "{}", r.message);
    }

    /// A release source on a local port, counting the asks.
    async fn source(status: StatusCode, body: serde_json::Value, delay: Duration) -> (String, Arc<AtomicUsize>) {
        let asks = Arc::new(AtomicUsize::new(0));
        let counted = asks.clone();
        let app = Router::new().route(
            "/latest",
            get(move || {
                let counted = counted.clone();
                let body = body.clone();
                async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(delay).await;
                    (status, Json(body))
                }
            }),
        );
        (format!("{}/latest", palantarr_sdk::testing::serve(app).await), asks)
    }

    fn check(url: &str, running: &str, cache: &Cache, timeout: Duration) -> UpdateCheck {
        UpdateCheck::new(Source::Url(url.into()), running.into(), reqwest::Client::new(), cache.clone(), timeout)
    }

    #[tokio::test]
    async fn asks_the_source_once_then_answers_from_the_cache() {
        let body = serde_json::json!({ "tag_name": "v2.0.0", "html_url": "https://example.test/r/v2.0.0" });
        let (url, asks) = source(StatusCode::OK, body, Duration::ZERO).await;
        let cache = Cache::default();
        let first = check(&url, "1.0.0", &cache, TIMEOUT).run().await;
        assert!(!first.ok && first.message.contains("v2.0.0"), "{}", first.message);
        let again = check(&url, "1.0.0", &cache, TIMEOUT).run().await;
        assert_eq!(again.message, first.message);
        assert_eq!(asks.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn one_who_leaves_while_the_source_is_asked_leaves_the_rest_an_answer() {
        let body = serde_json::json!({ "tag_name": "v2.0.0" });
        let (url, _) = source(StatusCode::OK, body, Duration::ZERO).await;
        let run = |cache: &Cache| {
            let check = check(&url, "1.0.0", cache, TIMEOUT);
            async move { check.run().await.message }
        };
        let begin = async || {
            let cache = Cache::default();
            (run(&cache), vec![run(&cache), run(&cache)])
        };
        let points = palantarr_sdk::testing::first_leaves(begin, |all| {
            assert!(all.iter().all(|said| said.contains("v2.0.0")), "{all:?}");
        });
        assert!(points.await > 1);
    }

    #[tokio::test]
    async fn reads_a_plain_version_and_url_too() {
        let body = serde_json::json!({ "version": "1.0.0", "url": "https://example.test/r/1.0.0" });
        let (url, _) = source(StatusCode::OK, body, Duration::ZERO).await;
        let r = check(&url, "1.0.0", &Cache::default(), TIMEOUT).run().await;
        assert!(r.ok && r.message.contains("Up to date"), "{}", r.message);
    }

    #[tokio::test]
    async fn an_upstream_error_or_a_slow_source_is_couldnt_check() {
        let (url, _) = source(StatusCode::INTERNAL_SERVER_ERROR, serde_json::json!({}), Duration::ZERO).await;
        let r = check(&url, "1.0.0", &Cache::default(), TIMEOUT).run().await;
        assert!(r.ok && r.message.starts_with("Couldn't check"), "{}", r.message);

        let body = serde_json::json!({ "tag_name": "v2.0.0" });
        let (url, _) = source(StatusCode::OK, body, Duration::from_secs(300)).await;
        let started = Instant::now();
        let r = check(&url, "1.0.0", &Cache::default(), Duration::from_millis(200)).run().await;
        assert!(r.ok && r.message.starts_with("Couldn't check"), "{}", r.message);
        assert!(started.elapsed() < Duration::from_secs(60), "not waited for");
    }

    #[tokio::test]
    async fn off_asks_nothing() {
        let (url, asks) = source(StatusCode::OK, serde_json::json!({ "tag_name": "v9.0.0" }), Duration::ZERO).await;
        let mut c = check(&url, "1.0.0", &Cache::default(), TIMEOUT);
        c.source = Source::Off;
        assert!(c.run().await.ok);
        assert_eq!(asks.load(Ordering::SeqCst), 0);
    }
}
