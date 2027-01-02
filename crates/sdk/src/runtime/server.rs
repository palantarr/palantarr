//! The server, from the plugin's side: a [`Host`] to ask it for the merged
//! calendar, library and search, acting for the user the plugin was called
//! for.

use std::{
    sync::{Arc, Mutex, OnceLock, RwLock},
    time::Duration,
};

use axum::http::StatusCode;

#[cfg(doc)]
use super::serve;
use super::{caller, chain};
use crate::host::{HostError, answer};
use crate::log::recent::Recent;
use crate::sync::{Locked as _, RwLocked as _};
use crate::{
    GRANT_HEADER, InstallSource, Manifest, Registered, Registration, RegistrationRefused, Resolved, Setting,
    StoredSettings,
};

pub(super) static HOST: OnceLock<Host> = OnceLock::new();

/// The server's plugin API: registering, and the merged calendar, library
/// and search for the user the current call is for. The server leaves the
/// asking plugin out of what it merges, so a plugin never calls itself.
#[derive(Clone)]
pub struct Host {
    pub(super) inner: Arc<HostInner>,
}

impl Host {
    /// The server's plugin API at `server`, for a plugin it reaches at
    /// `advertise`, with the server's plugin token if it has one.
    pub fn new(server: &str, advertise: &str, token: Option<String>) -> Self {
        Self::build(server, advertise, token, None)
    }

    /// The same, for a plugin with this manifest: its settings are resolved
    /// now (from its environment and defaults), and again whenever what's
    /// stored for it changes.
    pub fn for_manifest(server: &str, advertise: &str, token: Option<String>, manifest: &Manifest) -> Self {
        let resolved = Resolved::from_env(&manifest.id, &manifest.settings, &Default::default());
        let settings = SettingsState {
            plugin: manifest.id.clone(),
            declared: manifest.settings.clone(),
            version: Mutex::new(None),
            resolved: RwLock::new(Arc::new(resolved)),
        };
        Self::build(server, advertise, token, Some(settings))
    }

    fn build(server: &str, advertise: &str, token: Option<String>, settings: Option<SettingsState>) -> Self {
        Host {
            inner: Arc::new(HostInner {
                http: reqwest::Client::new(),
                server: server.trim_end_matches('/').to_owned(),
                url: advertise.to_owned(),
                token,
                token_file: None,
                install: None,
                key: RwLock::new(None),
                features: Default::default(),
                settings,
                asked: Default::default(),
                stopped: Default::default(),
                registering: Default::default(),
                recent: Arc::new(Recent::to_tell()),
            }),
        }
    }

    /// Its own inner, to change before it's shared: a copy without the
    /// settings if it's shared already.
    fn owned(self) -> HostInner {
        Arc::try_unwrap(self.inner).unwrap_or_else(|arc| HostInner {
            http: arc.http.clone(),
            server: arc.server.clone(),
            url: arc.url.clone(),
            token: arc.token.clone(),
            token_file: arc.token_file.clone(),
            install: arc.install.clone(),
            key: RwLock::new(arc.key.reading().clone()),
            features: RwLock::new(arc.features.reading().clone()),
            settings: None,
            asked: Default::default(),
            stopped: Default::default(),
            registering: Default::default(),
            recent: arc.recent.clone(),
        })
    }

    /// Reports how this plugin was deployed when registering.
    pub fn with_install(self, install: Option<InstallSource>) -> Self {
        let mut inner = self.owned();
        inner.install = install;
        Host { inner: Arc::new(inner) }
    }

    /// Reads the token from `file` at each registration, when it wasn't
    /// given: it may be written after the plugin starts.
    pub fn with_token_file(self, file: std::path::PathBuf) -> Self {
        let mut inner = self.owned();
        inner.token_file = Some(file);
        Host { inner: Arc::new(inner) }
    }

    /// Tells the server, as it registers, what `recent` keeps: what the
    /// plugin logged as a warning or an error.
    pub fn with_recent(self, recent: Arc<Recent>) -> Self {
        let mut inner = self.owned();
        inner.recent = recent;
        Host { inner: Arc::new(inner) }
    }

    /// The server's plugin API it calls, e.g. `http://palantarr-server:8081`.
    pub fn server(&self) -> &str {
        &self.inner.server
    }

    /// The plugin's settings now.
    pub fn settings(&self) -> Arc<Resolved> {
        match &self.inner.settings {
            Some(st) => st.resolved.reading().clone(),
            None => Arc::new(Resolved::default()),
        }
    }

    /// Whether the server has the feature `name` ([`crate::features`]): so,
    /// until it's answered a registration, taken or refused.
    pub fn has(&self, name: &str) -> bool {
        self.inner.features.reading().as_ref().is_none_or(|has| has.iter().any(|f| f == name))
    }

    /// Registers (again), keeping the key the server answers with, and
    /// fetching the plugin's stored settings if they changed. One at a time:
    /// each presents the key the one before was answered.
    pub async fn register(&self) -> Result<(), HostError> {
        let _one = self.inner.registering.lock().await;
        if self.inner.stopped.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(HostError::Server("stopping: not registering again".into()));
        }
        let answered = received(self.post_registration().await).await?;
        if let Ok(refused) = serde_json::from_slice::<RegistrationRefused>(answered.bytes()) {
            *self.inner.features.writing() = Some(refused.features);
        }
        let registered: Registered = answer(&answered)?;
        *self.inner.features.writing() = Some(registered.features);
        *self.inner.key.writing() = Some(registered.key);
        // Stopped while this was in flight: the key goes back, as `stopped`'s.
        if self.inner.stopped.load(std::sync::atomic::Ordering::SeqCst) {
            self.hand_back().await;
            return Err(HostError::Server("stopping: not registering again".into()));
        }
        if let Some(st) = &self.inner.settings {
            let known = *st.version.locked();
            if known != Some(registered.settings_version) {
                self.fetch_settings(st).await?;
                // Say at once where they come from now.
                if let Err(e) = self.post_registration().await {
                    tracing::warn!(error = %e, "where its settings come from isn't said yet: it is with the next registration");
                }
            }
        }
        Ok(())
    }

    /// Says, with its key, that it's stopping: its next instance, which has
    /// no key, registers at once rather than when this one goes quiet. It
    /// doesn't register again. Best effort: the server may be gone too.
    pub async fn stopped(&self) {
        self.inner.stopped.store(true, std::sync::atomic::Ordering::SeqCst);
        self.hand_back().await;
    }

    /// Tells the server it stopped, with the key it holds (taken: it's said
    /// once, by whichever of `stopped` and a registration in flight is last).
    async fn hand_back(&self) {
        let Some(key) = self.inner.key.writing().take() else { return };
        let req = self
            .inner
            .http
            .post(format!("{}/api/v1/plugins/stopped", self.inner.server))
            .bearer_auth(key)
            .timeout(Duration::from_secs(2));
        if let Err(e) = req.send().await {
            tracing::debug!(error = %e, "saying it stopped");
        }
    }

    async fn post_registration(&self) -> Result<reqwest::Response, reqwest::Error> {
        let i = &self.inner;
        let settings = i.settings.as_ref().map(|st| st.resolved.reading().sources.clone()).unwrap_or_default();
        let key = i.key.reading().clone();
        let recent = i.recent.after(0);
        let told = recent.last().map(|e| e.id);
        let logged = recent.into_iter().map(|e| e.logged).collect();
        let body = Registration { url: i.url.clone(), settings, install: i.install.clone(), key, logged };
        let mut req = i.http.post(format!("{}/api/v1/plugins", i.server)).json(&body).timeout(Duration::from_secs(10));
        let from_file = || {
            let text = std::fs::read_to_string(i.token_file.as_ref()?).ok()?;
            Some(text.trim().to_owned()).filter(|t| !t.is_empty())
        };
        if let Some(t) = i.token.clone().or_else(from_file) {
            req = req.bearer_auth(t);
        }
        let answered = crate::telemetry::inject_trace_headers(req).send().await?;
        if let Some(told) = told.filter(|_| answered.status().is_success()) {
            i.recent.forget_to(told);
        }
        Ok(answered)
    }

    async fn fetch_settings(&self, st: &SettingsState) -> Result<(), HostError> {
        // Straight after registering, with the key it just got: no need of
        // `send`'s re-registering.
        let key = self.inner.key.reading().clone().unwrap_or_default();
        let req = self
            .inner
            .http
            .get(format!("{}/api/v1/settings/plugin", self.inner.server))
            .bearer_auth(key)
            .timeout(Duration::from_secs(10));
        let r = crate::telemetry::inject_trace_headers(req).send().await;
        let stored: StoredSettings = answer(&received(r).await?)?;
        let resolved = Resolved::from_env(&st.plugin, &st.declared, &stored.values);
        let prev_sources = st.resolved.reading().sources.clone();
        if prev_sources != resolved.sources {
            tracing::info!(plugin = %st.plugin, sources = ?resolved.sources, version = stored.version, "plugin settings resolved");
        } else {
            tracing::debug!(plugin = %st.plugin, sources = ?resolved.sources, version = stored.version, "plugin settings resolved");
        }
        let missing = resolved.missing().iter().map(|need| need.join(" or ")).collect::<Vec<_>>().join(", ");
        if !missing.is_empty() {
            tracing::warn!(plugin = %st.plugin, %missing, "required settings missing: set them in the environment or in palantarr");
        }
        *st.resolved.writing() = Arc::new(resolved);
        *st.version.locked() = Some(stored.version);
        Ok(())
    }

    pub(crate) async fn send_body(
        &self,
        method: crate::http::Method,
        segments: &[&str],
        query: &[(String, String)],
        body: Option<crate::host::Body<'_>>,
        headers: &[(&str, String)],
        as_user: bool,
    ) -> Result<crate::http::Response, HostError> {
        let grant = if as_user { caller().map(|c| c.grant) } else { None };
        if self.inner.key.reading().is_none() {
            // The call goes on without a key, and is refused if it needs one.
            if let Err(e) = self.register().await {
                tracing::warn!(error = %e, "not registered with the server");
            }
        }
        let mut url = reqwest::Url::parse(&format!("{}/api/v1/", self.inner.server)).expect("the server URL is a URL");
        url.path_segments_mut().expect("an http URL").pop_if_empty().extend(segments);
        let method = match method {
            crate::http::Method::Get => reqwest::Method::GET,
            crate::http::Method::Head => reqwest::Method::HEAD,
            crate::http::Method::Post => reqwest::Method::POST,
            crate::http::Method::Put => reqwest::Method::PUT,
            crate::http::Method::Delete => reqwest::Method::DELETE,
            crate::http::Method::Patch => reqwest::Method::PATCH,
        };
        let send = || {
            let key = self.inner.key.reading().clone().unwrap_or_default();
            let mut req = self
                .inner
                .http
                .request(method.clone(), url.clone())
                .query(query)
                .bearer_auth(key)
                .timeout(Duration::from_secs(30));
            if let Some(g) = &grant {
                req = req.header(GRANT_HEADER, g);
            }
            for (k, v) in headers {
                req = req.header(*k, v);
            }
            req = match body {
                Some(crate::host::Body::Json(value)) => req.json(value),
                Some(crate::host::Body::Bytes(bytes)) => req.body(bytes.to_vec()),
                None => req,
            };
            crate::telemetry::inject_trace_headers(req).send()
        };
        let mut r = send().await;
        // A server that restarted has forgotten the key: register again and
        // retry once, rather than wait for the next heartbeat.
        if matches!(&r, Ok(r) if r.status() == StatusCode::UNAUTHORIZED) && self.register().await.is_ok() {
            r = send().await;
        }
        received(r).await
    }

    /// What's already answering further up, to pass on.
    pub(crate) fn chain(&self) -> Vec<(&'static str, String)> {
        chain()
    }
}

tokio::task_local! {
    /// The Host of the plugin answering this request: several plugins can
    /// share a process (palantarr's built-in ones).
    pub(super) static CURRENT: Option<Host>;
}

/// The plugin's settings now: from its environment, what an admin stored in
/// palantarr, and its defaults. Empty before [`serve`] starts.
pub fn settings() -> Arc<Resolved> {
    host().map(|h| h.settings()).unwrap_or_default()
}

/// Whether the server has the feature `name` ([`crate::features`]): so,
/// until it's answered a registration. A plugin that can do without one
/// leaves what uses it out of its manifest where this says no: refused for
/// it, it registers again without.
pub fn server_has(name: &str) -> bool {
    host().is_none_or(|h| h.has(name))
}

/// Spawns `task` in the background, still this plugin's: [`host`] in it is
/// the plugin's own, where several share a process (as built-in plugins
/// do), not whichever registered first. Use it, not `tokio::spawn`, for work
/// that outlives the call that started it.
pub fn spawn<F>(task: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    let host = CURRENT.try_with(Clone::clone).ok().flatten();
    tokio::spawn(CURRENT.scope(host, task))
}

/// Waits `d`: the same in both runtimes (in Wasm, the host's clock).
pub async fn sleep(d: std::time::Duration) {
    tokio::time::sleep(d).await;
}

/// Runs `task` as `host`'s plugin: [`host`] in it is that one. For
/// tests, and for work done for a plugin outside its calls.
pub async fn within<F: std::future::Future>(host: Host, task: F) -> F::Output {
    CURRENT.scope(Some(host), task).await
}

/// The server this plugin registers with, once [`serve`] has started.
pub fn host() -> Option<Host> {
    CURRENT.try_with(Clone::clone).ok().flatten().or_else(|| HOST.get().cloned())
}

pub(super) struct HostInner {
    http: reqwest::Client,
    /// The server's plugin API, e.g. `http://palantarr-server:8081`.
    pub(super) server: String,
    /// Where the server reaches the plugin.
    pub(super) url: String,
    pub(super) token: Option<String>,
    /// Read for the token at each registration, when there's no `token`.
    pub(super) token_file: Option<std::path::PathBuf>,
    pub(super) install: Option<InstallSource>,
    pub(super) key: RwLock<Option<String>>,
    /// What the server said it has; none, it hasn't yet.
    features: RwLock<Option<Vec<String>>>,
    settings: Option<SettingsState>,
    /// The server asked it to register (`POST /v1/registration`).
    pub(super) asked: tokio::sync::Notify,
    /// It said it stopped: it never registers again.
    stopped: std::sync::atomic::AtomicBool,
    /// Held while registering: one registration at a time.
    registering: tokio::sync::Mutex<()>,
    /// What it logged that the server has still to be told.
    recent: Arc<Recent>,
}

/// A plugin's settings as the runtime keeps them.
struct SettingsState {
    plugin: String,
    declared: Vec<Setting>,
    /// The stored settings' version last fetched.
    version: Mutex<Option<u64>>,
    resolved: RwLock<Arc<Resolved>>,
}

/// A reqwest answer as the plugin API reads it.
async fn received(r: Result<reqwest::Response, reqwest::Error>) -> Result<crate::http::Response, HostError> {
    let r = r.map_err(|e| HostError::Server(e.to_string()))?;
    crate::http::Response::read(r).await.map_err(|e| HostError::Server(e.to_string()))
}

#[cfg(test)]
mod tests {

    use crate::host::Expect;

    use super::*;

    /// A user a call is made for, with a grant.
    fn ada() -> crate::plugin::Caller {
        crate::plugin::Caller {
            user: "ada@example.com".into(),
            name: String::new(),
            group: String::new(),
            permissions: vec![],
            grant: "grant".into(),
        }
    }

    /// A writer the test can read back.
    #[derive(Clone, Default)]
    struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_store_write_that_fails_is_logged_not_lost_without_a_word() {
        let logs = Captured::default();
        let writer = logs.clone();
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt().with_writer(move || writer.clone()).with_ansi(false).finish(),
        );
        // A server that isn't there.
        let host = Host::new("http://127.0.0.1:9", "http://127.0.0.1:9", None);
        let wrote =
            host.store().put("history", "film-42", &serde_json::json!({ "secret": "hunter2" }), Expect::Any).await;
        assert!(wrote.is_err());
        let gone = host.store().delete("history", "film-43", Expect::Any).await;
        assert!(gone.is_err());
        let text = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
        assert!(text.contains("store write failed") && text.contains("history") && text.contains("film-42"), "{text}");
        assert!(text.contains("film-43"), "{text}");
        assert!(!text.contains("hunter2"), "a value is never logged: {text}");
    }

    #[tokio::test]
    async fn a_task_spawned_while_answering_keeps_the_plugins_host() {
        // Several plugins share a process: a task must know whose it is.
        let mine = Host::new("http://server-a", "http://plugin-a", None);
        let seen = CURRENT
            .scope(Some(mine), async { spawn(async { host().map(|h| h.inner.server.clone()) }).await.unwrap() })
            .await;
        assert_eq!(seen.as_deref(), Some("http://server-a"));
    }

    /// A merged view is asked for only the media types the plugin wants,
    /// as one `media_types` list; none asked, every type.
    #[tokio::test]
    async fn the_merged_views_are_asked_for_the_media_types_wanted() {
        use crate::testing::{Answer, Upstream};
        let server = Upstream::start(|_| {
            Answer::json(serde_json::json!({
                "key": "k", "settings_version": 0, "start": "2026-12-01", "end": "2026-12-31",
                "entries": [], "items": [], "results": [], "fields": [], "failures": [],
                "rows": [], "total": 0, "offset": 50, "limit": 25,
                "facets": { "media_types": {}, "plugins": {}, "fields": {} },
            }))
        })
        .await;
        let host = Host::new(server.url(), "http://plugin", None);
        let ada = ada();
        let month = crate::CalendarQuery::month(2026, 12).unwrap();
        super::super::CALLER
            .scope(Some(ada), async {
                host.library_page(&["zine", "map"], Some("tide"), 50, 25).await.unwrap();
                host.search("tide", &["zine", "map"]).await.unwrap();
                host.calendar(month, &["map"]).await.unwrap();
                host.search("tide", &[]).await.unwrap();
            })
            .await;
        let paged = server.asked().into_iter().find(|a| a.path == "/api/v1/library/page").expect("a page asked for");
        let page_of = ["q", "offset", "limit"].map(|k| paged.query_value(k));
        assert_eq!(page_of, [Some("tide".into()), Some("50".into()), Some("25".into())]);
        let asked: Vec<_> = server
            .asked()
            .into_iter()
            .filter(|a| !a.path.starts_with("/api/v1/plugins"))
            .map(|a| (a.path.clone(), a.query_value("media_types"), a.query_value("media_type")))
            .collect();
        let of = |path: &str, types: Option<&str>| (path.to_owned(), types.map(str::to_owned), None);
        assert_eq!(
            asked,
            [
                of("/api/v1/library/page", Some("zine,map")),
                of("/api/v1/search", Some("zine,map")),
                of("/api/v1/calendar", Some("map")),
                of("/api/v1/search", None),
            ]
        );
    }

    /// Every item, read a page at a time, the sources that didn't answer
    /// once.
    #[tokio::test]
    async fn the_whole_library_is_read_a_page_at_a_time() {
        use crate::testing::{Answer, Upstream};
        const TOTAL: usize = 700;
        let server = Upstream::start(|asked| {
            let offset: usize = asked.query_value("offset").and_then(|o| o.parse().ok()).unwrap_or(0);
            let rows: Vec<_> = (offset..(offset + 500).min(TOTAL))
                .map(|i| serde_json::json!({ "plugin": "p", "id": i.to_string(), "media_type": "zine", "title": "t" }))
                .collect();
            Answer::json(serde_json::json!({
                "fields": [], "rows": rows, "total": TOTAL, "offset": offset, "limit": 500,
                "facets": { "media_types": {}, "plugins": {}, "fields": {} },
                "failures": [{ "plugin": "down", "error": "unreachable" }],
            }))
        })
        .await;
        let host = Host::new(server.url(), "http://plugin", None);
        let (items, failures) =
            super::super::CALLER.scope(Some(ada()), async { host.whole_library(&["zine"]).await.unwrap() }).await;
        assert_eq!(items.len(), TOTAL);
        assert_eq!(items[TOTAL - 1].item.id, (TOTAL - 1).to_string());
        assert_eq!(failures.len(), 1);
        let offsets: Vec<_> = server
            .asked()
            .into_iter()
            .filter(|a| a.path == "/api/v1/library/page")
            .map(|a| a.query_value("offset"))
            .collect();
        assert_eq!(offsets, [Some("0".into()), Some("500".into())]);
    }

    /// A plugin's own list, asked of the policies for the caller: what they
    /// allow, in order; none when they can't answer; all with no caller.
    #[tokio::test]
    async fn visible_keeps_what_the_policies_allow() {
        use crate::testing::{Answer, Upstream};
        let failing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server = Upstream::start({
            let failing = failing.clone();
            move |asked| {
                if failing.load(std::sync::atomic::Ordering::SeqCst) {
                    return Answer::status(502);
                }
                let items: Vec<crate::PolicyItem> = serde_json::from_value(asked.json()).unwrap_or_default();
                Answer::json(items.iter().map(|i| i.item_id != "hidden").collect::<Vec<_>>())
            }
        })
        .await;
        let host = Host::new(server.url(), "http://plugin", None);
        let ada = ada();
        let ask = |id: &&str| crate::PolicyItem {
            plugin: "p".into(),
            media_type: "zine".into(),
            item_id: (*id).into(),
            ..Default::default()
        };
        let titles = || vec!["shown", "hidden", "also"];
        let seen = CURRENT.scope(Some(host.clone()), async {
            let unasked = crate::plugin::visible(titles(), ask).await;
            let asked = super::super::CALLER.scope(Some(ada.clone()), crate::plugin::visible(titles(), ask)).await;
            failing.store(true, std::sync::atomic::Ordering::SeqCst);
            let unanswered = super::super::CALLER.scope(Some(ada), crate::plugin::visible(titles(), ask)).await;
            (unasked, asked, unanswered)
        });
        let (unasked, asked, unanswered) = seen.await;
        assert_eq!(unasked, titles(), "no caller: no one to ask for");
        assert_eq!(asked, ["shown", "also"]);
        assert!(unanswered.is_empty(), "{unanswered:?}");
        let asked: Vec<_> = server.asked().into_iter().filter(|a| !a.path.starts_with("/api/v1/plugins")).collect();
        assert!(asked.iter().all(|a| a.is("POST", "/api/v1/policy/check")), "only the policies asked");
    }
}
