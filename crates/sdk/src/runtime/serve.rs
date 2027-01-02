//! Serving a plugin and keeping it registered, until it is told to stop.

use std::{sync::Arc, time::Duration};

use axum::Router;

use super::{Config, EVENTS_AT_ONCE, HOST, Handling, Host, InstancePlugin, routes};
use crate::plugin::Plugin;
use crate::{Manifest, REGISTER_EVERY_SECS};

/// How long a stopping plugin waits for requests in flight (an asset
/// stream, a slow upstream) before it stops anyway.
pub const DRAIN: Duration = Duration::from_secs(10);

/// How often a plugin registers when asked to, at most.
const ASKED_AT_MOST_EVERY: Duration = Duration::from_secs(1);

/// A plugin bound to a loopback port, not yet serving: its URL is known
/// before it registers (palantarr marks its built-in plugins by it).
pub struct Bound {
    listener: tokio::net::TcpListener,
    /// Where it's reached, e.g. `http://127.0.0.1:41234`.
    pub url: String,
}

impl Bound {
    /// Serves `plugin` and keeps it registered with the plugins' API at
    /// `server`, in the background, until stopped. Its own Host answers its
    /// requests.
    pub fn serve<P: Plugin>(self, plugin: P, server: &str, token: Option<String>) -> Served {
        let manifest = plugin.manifest();
        for problem in manifest.problems() {
            tracing::error!(plugin = %manifest.id, "manifest: {problem}");
        }
        let host = Host::for_manifest(server, &self.url, token, &manifest);
        let app = routes(Arc::new(plugin), Some(host.clone()), Handling::new(EVENTS_AT_ONCE));
        let registering = tokio::spawn(register_loop(manifest.id.clone(), host.clone()));
        let id = manifest.id;
        let serving = tokio::spawn(async move {
            if let Err(e) = axum::serve(self.listener, app).await {
                tracing::error!(plugin = %id, error = %e, "stopped serving");
            }
        });
        Served { host, tasks: vec![registering, serving] }
    }
}

/// A plugin served in the background, by [`Bound::serve`].
pub struct Served {
    /// The plugin's own Host.
    pub host: Host,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Served {
    /// Stops serving it and registering it.
    pub fn stop(self) {
        for t in self.tasks {
            t.abort();
        }
    }
}

/// `--healthcheck`: asks `url` (a `/healthz`) and says whether it answered
/// 2xx within a few seconds. For container healthchecks on images with no
/// shell: the binary asks itself.
pub async fn healthcheck(url: &str) -> bool {
    match reqwest::Client::builder().timeout(Duration::from_secs(4)).build() {
        Ok(c) => c.get(url).send().await.is_ok_and(|r| r.status().is_success()),
        Err(_) => false,
    }
}

/// Run with `--healthcheck`: exits 0 if this process's `/healthz` on `port`
/// answers, 1 if not. Otherwise returns, to start as usual.
pub async fn exit_if_healthcheck(port: u16) {
    if std::env::args().skip(1).any(|a| a == "--healthcheck") {
        let ok = healthcheck(&format!("http://127.0.0.1:{port}/healthz")).await;
        std::process::exit(if ok { 0 } else { 1 });
    }
}

/// Serves `plugin` until ctrl-c or SIGTERM (or prints what `--manifest`,
/// `--env`, `--ui-file`, `--doc-file`, `--answer`, `--fill` or `--app` ask
/// for instead), registering with the server
/// every [`REGISTER_EVERY_SECS`]. Honors `PALANTARR_PLUGIN_ID` and
/// `PALANTARR_PLUGIN_NAME` from `config` so one binary/image can run multiple
/// instances side by side.
pub async fn serve<P: Plugin>(plugin: P, config: Config) -> std::io::Result<()> {
    exit_if_healthcheck(config.listen.port()).await;
    let plugin = InstancePlugin::new(plugin, config.instance_id.clone(), config.instance_name.clone());
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(out) = instead(&plugin, &args).await {
        use std::io::Write;
        return out.and_then(|out| std::io::stdout().write_all(&out));
    }
    let manifest = plugin.manifest();
    let id = manifest.id.clone();
    let recent = Arc::new(crate::log::recent::Recent::to_tell());
    let _telemetry = crate::telemetry::init(&format!("palantarr-plugin-{id}"), recent.clone());
    say_problems(&manifest);
    let host = host_for(&config, &manifest).map(|h| h.with_recent(recent));
    if let Some(host) = &host {
        let _ = HOST.set(host.clone());
        tokio::spawn(register_loop(id.clone(), host.clone()));
    }
    serve_as(Arc::new(plugin), &id, config.listen, host).await
}

/// Binds a plugin to a free loopback port.
pub async fn bind() -> std::io::Result<Bound> {
    bind_at(0).await
}

/// Binds a plugin to loopback's `port`: where it was reached before, for
/// one starting again.
pub async fn bind_at(port: u16) -> std::io::Result<Bound> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let url = format!("http://{}", listener.local_addr()?);
    Ok(Bound { listener, url })
}

/// Once the process is told to stop: Ctrl-C, or SIGTERM where there is one.
pub async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            () = ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    ctrl_c().await;
}

/// Once Ctrl-C is pressed. What can't listen for it would stop as it starts,
/// as if told to: it says why instead.
async fn ctrl_c() {
    pressed(tokio::signal::ctrl_c().await);
}

fn pressed(heard: std::io::Result<()>) {
    heard.expect("Ctrl-C handler");
}

/// What `plugin` prints instead of serving, when `args` ask for it
/// ([`printed`], [`answered`]).
async fn instead<P: Plugin>(plugin: &P, args: &[String]) -> Option<std::io::Result<Vec<u8>>> {
    match printed(plugin, args) {
        Some(out) => Some(out),
        None => answered(plugin, args).await,
    }
}

/// What `plugin` prints instead of serving, asked by `args`: how the
/// generated files are made from the plugins themselves.
///
/// - `--manifest`: its manifest, its uses complete (the registry index)
/// - `--env`: each setting's id and variable (the deployment files)
/// - `--ui-file <path>`, `--doc-file <path>`: the UI file or doc it serves
///   at `path` (the static demo)
fn printed<P: Plugin>(plugin: &P, args: &[String]) -> Option<std::io::Result<Vec<u8>>> {
    let json = |v: serde_json::Result<String>| v.map(|t| format!("{t}\n").into_bytes()).map_err(std::io::Error::other);
    let manifest = plugin.manifest();
    match args {
        [a, ..] if a == "--manifest" => {
            let manifest = manifest.naming_features();
            Some(json(serde_json::to_string(&Manifest { uses: manifest.uses(), ..manifest })))
        }
        [a, ..] if a == "--env" => {
            Some(json(serde_json::to_string(&crate::settings::env_names(&manifest.id, &manifest.settings))))
        }
        [a, path, ..] if a == "--ui-file" || a == "--doc-file" => Some(
            if a == "--ui-file" { plugin.ui_file(path) } else { plugin.doc_file(path) }
                .map(|f| f.body.to_vec())
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("no such file {path:?}"))),
        ),
        _ => None,
    }
}

/// What `plugin` answers, printed instead of serving when `args` ask: how
/// a plugin with fixed answers (a demo) makes the static demo's.
///
/// - `--answer <capability> <payload>`: its answer to the capability
/// - `--fill <id> <context>`: the fill, for a [`FillContext`](crate::FillContext)
/// - `--app <path>`: its app's answer to a `GET`
async fn answered<P: Plugin>(plugin: &P, args: &[String]) -> Option<std::io::Result<Vec<u8>>> {
    fn parsed<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, crate::plugin::PluginError> {
        serde_json::from_str(text).map_err(|e| crate::plugin::PluginError::BadRequest(format!("not JSON: {e}")))
    }
    let answer = match args {
        [a, capability, payload, ..] if a == "--answer" => match parsed(payload) {
            Ok(payload) => crate::plugin::answer(plugin, capability, payload).await,
            Err(e) => Err(e),
        },
        [a, id, context, ..] if a == "--fill" => match parsed(context) {
            Ok(context) => plugin
                .fill(id, context)
                .await
                .and_then(|f| serde_json::to_value(f).map_err(|e| crate::plugin::PluginError::Upstream(e.to_string()))),
            Err(e) => Err(e),
        },
        [a, path, ..] if a == "--app" => {
            plugin
                .app(crate::AppRequest {
                    method: "GET".into(),
                    path: path.clone(),
                    query: Default::default(),
                    body: None,
                })
                .await
        }
        _ => return None,
    };
    Some(
        answer
            .map_err(std::io::Error::other)
            .and_then(|v| serde_json::to_vec_pretty(&v).map_err(std::io::Error::other))
            .map(|mut out| {
                out.push(b'\n');
                out
            }),
    )
}

/// The server refuses a manifest with problems: says so here, where the
/// plugin's author will look.
fn say_problems(manifest: &Manifest) {
    for problem in manifest.problems() {
        tracing::error!(plugin = %manifest.id, "manifest: {problem}");
    }
}

/// The [`Host`] a plugin registers with, when `config` names a server.
fn host_for(config: &Config, manifest: &Manifest) -> Option<Host> {
    let Some(server) = &config.server else {
        tracing::warn!("PALANTARR_SERVER_URL unset: serving without registering, to this machine only");
        return None;
    };
    let host = Host::for_manifest(server, &config.advertise, config.token.clone(), manifest)
        .with_install(config.install.clone());
    Some(match &config.token_file {
        Some(file) => host.with_token_file(file.clone()),
        None => host,
    })
}

/// Serves `plugin` at `listen` until ctrl-c or SIGTERM, telling `host` (if
/// registered) it stopped.
async fn serve_as<P: Plugin>(
    plugin: Arc<P>,
    id: &str,
    listen: std::net::SocketAddr,
    host: Option<Host>,
) -> std::io::Result<()> {
    let listen = listening(listen, host.as_ref().map(|h| h.inner.url.as_str()));
    let host_at_stop = host.clone();
    let handling = Handling::new(EVENTS_AT_ONCE);
    let app = routes(plugin, host, handling.clone());
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(plugin = %id, %listen, "serving");
    let stop = async move {
        shutdown().await;
        if let Some(host) = host_at_stop {
            host.stopped().await;
        }
    };
    let served = serve_until(listener, app, stop, DRAIN).await;
    if !handling.settled(DRAIN).await {
        tracing::warn!(?DRAIN, "stopping with events still being handled");
    }
    served
}

/// Where to listen: as configured when it's registered at an address
/// (`advertised`) others may call. At one of this machine's own, only this
/// machine calls it; and without a server nothing checks who calls (no key)
/// or trusts who they say they are, so only this machine may.
fn listening(listen: std::net::SocketAddr, advertised: Option<&str>) -> std::net::SocketAddr {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    if listen.ip().is_loopback() || advertised.is_some_and(|url| !names_this_machine(url)) {
        return listen;
    }
    let local = match listen.ip() {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
    };
    std::net::SocketAddr::new(local, listen.port())
}

/// Whether `url`'s host is this machine's own name or address for itself.
fn names_this_machine(url: &str) -> bool {
    match url::Url::parse(url).ok().as_ref().and_then(url::Url::host) {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Serves `app` until `stop`, then gives requests in flight `drain` to
/// finish: a download that never ends doesn't hold the plugin up.
async fn serve_until(
    listener: tokio::net::TcpListener,
    app: Router,
    stop: impl std::future::Future<Output = ()>,
    drain: Duration,
) -> std::io::Result<()> {
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    let serving = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = rx.wait_for(|s| *s).await;
        })
        .into_future();
    tokio::pin!(serving);
    tokio::select! {
        r = &mut serving => return r,
        () = stop => {}
    }
    let _ = tx.send(true);
    match tokio::time::timeout(drain, serving).await {
        Ok(r) => r,
        Err(_) => {
            tracing::warn!(?drain, "stopping with requests still open");
            Ok(())
        }
    }
}

/// How long to wait before registering again: the heartbeat after a
/// success; after a failure (the server restarting), from a second, doubling
/// up to the heartbeat, so a plugin is back soon after the server is.
fn next_registration(ok: bool, last_wait: Option<Duration>) -> Duration {
    let beat = Duration::from_secs(REGISTER_EVERY_SECS);
    match (ok, last_wait) {
        (true, _) => beat,
        (false, Some(w)) => (w * 2).min(beat),
        (false, None) => Duration::from_secs(1).min(beat),
    }
}

async fn register_loop(id: String, host: Host) {
    let mut last_ok = None;
    let mut wait: Option<Duration> = None;
    loop {
        let result = host.register().await;
        // Log changes, not every heartbeat.
        let ok = result.is_ok();
        if last_ok != Some(ok) {
            let server = &host.inner.server;
            match result {
                Ok(()) => tracing::info!(plugin = %id, %server, "registered"),
                Err(e) => tracing::warn!(plugin = %id, %server, error = %e, "registration failed; retrying"),
            }
        }
        // A failure after a success starts the backoff over.
        let failing = last_ok == Some(false);
        last_ok = Some(ok);
        let w = next_registration(ok, wait.filter(|_| failing));
        wait = Some(w);
        // Asked to register sooner, not more than once a second.
        let floor = ASKED_AT_MOST_EVERY.min(w);
        tokio::time::sleep(floor).await;
        tokio::select! {
            () = tokio::time::sleep(w - floor) => {}
            () = host.inner.asked.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{http::StatusCode, routing::get};

    use crate::plugin::{PluginError, UiFile};
    use crate::runtime::install_from_vars;
    use crate::{KEY_HEADER, Registration};

    use super::*;

    #[test]
    fn a_plugin_prints_its_manifest_settings_and_ui_files_when_asked() {
        struct P;
        #[async_trait::async_trait]
        impl Plugin for P {
            fn manifest(&self) -> Manifest {
                let mut m = Manifest { id: "acme".into(), name: "Acme".into(), ..Default::default() };
                m.settings = vec![crate::Setting::new("apiKey", "Key", crate::SettingKind::Secret)];
                m
            }
            fn ui_file(&self, path: &str) -> Option<UiFile> {
                (path == "acme.js").then(|| UiFile::module("export {};"))
            }
            fn doc_file(&self, path: &str) -> Option<UiFile> {
                (path == "README.md").then(|| UiFile::markdown("# Acme"))
            }
        }
        let run = |args: &[&str]| printed(&P, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        let text = |args: &[&str]| String::from_utf8(run(args).unwrap().unwrap()).unwrap();

        assert!(run(&[]).is_none(), "nothing asked: it serves");
        assert!(text(&["--manifest"]).contains("\"id\":\"acme\""));
        assert_eq!(text(&["--env"]), "[[\"apiKey\",\"PALANTARR_ACME_API_KEY\"]]\n");
        assert_eq!(text(&["--ui-file", "acme.js"]), "export {};");
        assert!(run(&["--ui-file", "nope.js"]).unwrap().is_err());
        assert_eq!(text(&["--doc-file", "README.md"]), "# Acme");
    }

    #[tokio::test]
    async fn a_plugin_prints_its_answers_when_asked() {
        struct P;
        #[async_trait::async_trait]
        impl Plugin for P {
            fn manifest(&self) -> Manifest {
                Manifest { id: "acme".into(), name: "Acme".into(), ..Default::default() }
            }
            async fn library(&self, q: crate::LibraryQuery) -> Result<Vec<crate::Item>, PluginError> {
                let media_type = q.media_type.unwrap_or_else(|| "film".into());
                Ok(vec![crate::Item { id: "1".into(), media_type, title: "A Film".into(), ..Default::default() }])
            }
            async fn fill(&self, id: &str, c: crate::FillContext) -> Result<crate::FillData, PluginError> {
                let value = format!("{id} {}", c.item_id.unwrap_or_default());
                Ok(crate::FillData::Stat { value, caption: None, tone: None, link: None })
            }
            async fn app(&self, r: crate::AppRequest) -> Result<serde_json::Value, PluginError> {
                Ok(serde_json::json!({ "method": r.method, "path": r.path }))
            }
        }
        let run = async |args: &[&str]| answered(&P, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).await;
        let json = async |args: &[&str]| -> serde_json::Value {
            serde_json::from_slice(&run(args).await.unwrap().unwrap()).unwrap()
        };

        assert!(run(&["--manifest"]).await.is_none(), "not an answer: printed or served");
        assert_eq!(json(&["--answer", "library", "{}"]).await[0]["media_type"], "film");
        assert_eq!(json(&["--answer", "library", r#"{"media_type":"show"}"#]).await[0]["media_type"], "show");
        assert!(run(&["--answer", "library", "not json"]).await.unwrap().is_err());
        assert!(run(&["--answer", "calendar", "{}"]).await.unwrap().is_err(), "its payload is checked");
        assert_eq!(json(&["--fill", "wanted", r#"{"item_id":"7"}"#]).await["value"], "wanted 7");
        assert_eq!(json(&["--app", "consoles"]).await, serde_json::json!({ "method": "GET", "path": "consoles" }));

        let either = async |args: &[&str]| instead(&P, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).await;
        assert!(either(&["--manifest"]).await.unwrap().is_ok(), "printed");
        assert!(either(&["--app", "consoles"]).await.unwrap().is_ok(), "answered");
        assert!(either(&[]).await.is_none(), "nothing asked: it serves");
    }

    #[test]
    fn without_a_server_it_answers_only_this_machine() {
        let at = |a: &str| a.parse::<std::net::SocketAddr>().unwrap();
        assert_eq!(listening(at("0.0.0.0:8080"), None), at("127.0.0.1:8080"));
        assert_eq!(listening(at("[::]:8080"), None), at("[::1]:8080"));
        assert_eq!(listening(at("10.1.2.3:8080"), None), at("127.0.0.1:8080"));
        assert_eq!(listening(at("127.0.0.1:9000"), None), at("127.0.0.1:9000"));
    }

    #[test]
    fn registered_it_listens_as_widely_as_the_address_it_gives() {
        let any = "0.0.0.0:8080".parse::<std::net::SocketAddr>().unwrap();
        let here = "127.0.0.1:8080".parse().unwrap();
        for url in
            ["http://acme:8080", "http://10.1.2.3:8080", "http://plugin.localhost.example.com:8080", "not an address"]
        {
            assert_eq!(listening(any, Some(url)), any, "{url}: as configured");
        }
        for url in ["http://localhost:8080", "http://127.0.0.1:18100/", "http://[::1]:8080"] {
            assert_eq!(listening(any, Some(url)), here, "{url}: only this machine can call it");
        }
    }

    /// How many times a plugin registered with `server`.
    fn registrations(server: &crate::testing::Upstream) -> usize {
        server.asked().iter().filter(|a| a.is("POST", "/api/v1/plugins")).count()
    }

    /// Whether a plugin registers with `server` `n` times within seconds.
    async fn registered_at_least(server: &crate::testing::Upstream, n: usize) -> bool {
        crate::testing::eventually(|| async { registrations(server) }, |got| *got >= n).await >= n
    }

    fn a_config(server: Option<&str>) -> Config {
        Config {
            listen: "0.0.0.0:8080".parse().unwrap(),
            server: server.map(str::to_owned),
            advertise: "http://acme:8080".into(),
            token: Some("t".into()),
            token_file: None,
            install: None,
            instance_id: None,
            instance_name: None,
        }
    }

    #[test]
    fn it_registers_only_with_a_server_named_and_as_configured() {
        let manifest = Manifest { id: "acme".into(), ..Default::default() };
        assert!(host_for(&a_config(None), &manifest).is_none(), "no server: nothing to register with");

        let host = host_for(&a_config(Some("http://palantarr:8081/")), &manifest).unwrap();
        assert_eq!(host.server(), "http://palantarr:8081");
        assert_eq!(host.inner.url, "http://acme:8080");
        assert_eq!(host.inner.token.as_deref(), Some("t"));
        assert!(host.inner.token_file.is_none());
        assert!(host.inner.install.is_none());

        let mut config = a_config(Some("http://palantarr:8081"));
        config.token_file = Some("token".into());
        config.install = install_from_vars(Some("helm"), Some("acme".into()), Some("media".into()));
        let host = host_for(&config, &manifest).unwrap();
        assert_eq!(host.inner.token_file.as_deref(), Some(std::path::Path::new("token")));
        assert_eq!(host.inner.install, config.install);
    }

    #[tokio::test]
    async fn asked_to_register_it_registers_now_not_at_the_heartbeat() {
        use crate::testing::{Answer, Upstream};
        struct P;
        #[async_trait::async_trait]
        impl Plugin for P {
            fn manifest(&self) -> Manifest {
                Manifest { id: "acme".into(), name: "Acme".into(), ..Default::default() }
            }
        }
        let server = Upstream::start(|_| Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 }))).await;
        let bound = bind().await.unwrap();
        let url = bound.url.clone();
        let served = bound.serve(P, server.url(), None);
        let soon = |n: usize| registered_at_least(&server, n);
        assert!(soon(1).await, "registers on start");

        // Keyless: a server that restarted has no key to show.
        let asked = reqwest::Client::new().post(format!("{url}/v1/registration")).send().await.unwrap();
        assert_eq!(asked.status(), StatusCode::ACCEPTED);
        assert!(soon(2).await, "registers again within seconds, not at the heartbeat");
        served.stop();
    }

    /// Called with a key it doesn't hold, the server has issued it one it
    /// never got: it registers again within seconds, not at the heartbeat.
    #[tokio::test]
    async fn called_with_a_key_it_doesnt_hold_it_registers_again() {
        use crate::testing::{Answer, Upstream};
        let server = Upstream::start(|a| match a.is("GET", "/api/v1/settings/plugin") {
            true => Answer::json(serde_json::json!({ "version": 0, "values": {} })),
            false => Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 })),
        })
        .await;
        let bound = bind().await.unwrap();
        let url = bound.url.clone();
        let served = bound.serve(Quiet, server.url(), None);
        let soon = |n: usize| registered_at_least(&server, n);
        assert!(soon(1).await, "registers on start");
        // Its settings fetched, it says again where they come from.
        assert!(soon(2).await);
        let registered = registrations(&server);

        let call = |key: &str| reqwest::Client::new().get(format!("{url}/v1/key")).header(KEY_HEADER, key).send();
        assert_eq!(call("k").await.unwrap().status(), StatusCode::NO_CONTENT, "holds k");
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(registrations(&server), registered, "its own key: nothing to do");

        assert_eq!(call("lost").await.unwrap().status(), StatusCode::UNAUTHORIZED);
        assert!(soon(registered + 1).await, "registers again within seconds");
        served.stop();
    }

    /// One registration at a time (the heartbeat, a call needing a key, the
    /// server asking): the next presents the key the last was answered, so
    /// the server never finds it without a key that's still on its way.
    #[tokio::test]
    async fn its_registrations_never_overlap() {
        use crate::testing::{Answer, Upstream};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (counting, highest) = (now.clone(), most.clone());
        let server = Upstream::serving(move |a| {
            let (now, most) = (counting.clone(), highest.clone());
            async move {
                if a.is("POST", "/api/v1/plugins") {
                    most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                }
                Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 }))
            }
        })
        .await;
        let host = Host::new(server.url(), "http://plugin", None);
        let (a, b) = tokio::join!(host.register(), host.register());
        a.unwrap();
        b.unwrap();
        assert_eq!(most.load(Ordering::SeqCst), 1);
        let presented: Vec<_> = server
            .asked()
            .into_iter()
            .filter(|a| a.is("POST", "/api/v1/plugins"))
            .map(|a| serde_json::from_slice::<Registration>(&a.body).unwrap().key)
            .collect();
        assert_eq!(presented, [None, Some("k".to_owned())], "the second shows the first's key");
    }

    /// What it logs as a warning goes with its next registration, again until
    /// the server took it, and once.
    #[tokio::test]
    async fn its_warnings_are_told_to_the_server_as_it_registers() {
        use crate::testing::{Answer, Upstream};
        use tracing_subscriber::layer::SubscriberExt as _;
        let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let answers = up.clone();
        let server = Upstream::start(move |_| {
            if answers.load(std::sync::atomic::Ordering::SeqCst) {
                Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 }))
            } else {
                Answer { status: 500, ..Answer::json(serde_json::json!({ "error": "starting" })) }
            }
        })
        .await;
        let recent = Arc::new(crate::log::recent::Recent::to_tell());
        let host = Host::new(server.url(), "http://plugin", None).with_recent(recent.clone());
        let logs = tracing_subscriber::registry().with(crate::log::recent::Keeping(recent));
        tracing::subscriber::with_default(logs, || {
            tracing::info!("a quiet word");
            tracing::warn!(api_key = "hunter2", "the feed is down");
        });

        host.register().await.unwrap_err();
        up.store(true, std::sync::atomic::Ordering::SeqCst);
        host.register().await.unwrap();
        host.register().await.unwrap();

        let asked = server.asked();
        let told: Vec<Vec<String>> = asked
            .iter()
            .map(|a| serde_json::from_slice::<Registration>(&a.body).unwrap())
            .map(|r| r.logged.into_iter().map(|l| l.record.message).collect())
            .collect();
        assert_eq!(told, [vec!["the feed is down"], vec!["the feed is down"], vec![]]);
        assert!(asked.iter().all(|a| !String::from_utf8_lossy(&a.body).contains("hunter2")));
    }

    /// Stopping, it says so with its key, so its next instance (which has
    /// none) registers at once; and it never registers again.
    #[tokio::test]
    async fn a_stopping_plugin_says_so_and_registers_no_more() {
        use crate::testing::{Answer, Upstream};
        let server = Upstream::start(|_| Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 }))).await;
        let host = Host::new(server.url(), "http://plugin", None);
        host.register().await.unwrap();

        host.stopped().await;
        let said: Vec<_> = server.asked().into_iter().filter(|a| a.is("POST", "/api/v1/plugins/stopped")).collect();
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].header("authorization"), Some("Bearer k"));

        assert!(host.register().await.is_err(), "stopped: it doesn't take its id back");
        let registrations = server.asked().iter().filter(|a| a.method == "POST" && a.path == "/api/v1/plugins").count();
        assert_eq!(registrations, 1);
    }

    /// A registration in flight when it stops (a restarted server asks every
    /// plugin at once) hands back the key it's then answered: kept, the
    /// server would count the stopped plugin live and refuse its next.
    #[tokio::test]
    async fn a_registration_answered_after_stopping_hands_its_key_back() {
        use crate::testing::{Answer, Upstream};
        let (arrived, release) = (Arc::new(tokio::sync::Notify::new()), Arc::new(tokio::sync::Notify::new()));
        let (arriving, gate) = (arrived.clone(), release.clone());
        let server = Upstream::serving(move |a| {
            let (arriving, gate) = (arriving.clone(), gate.clone());
            async move {
                if a.method == "POST" && a.path == "/api/v1/plugins" {
                    arriving.notify_one();
                    gate.notified().await;
                }
                Answer::json(serde_json::json!({ "key": "late", "settings_version": 0 }))
            }
        })
        .await;
        let host = Host::new(server.url(), "http://plugin", None);
        let registering = tokio::spawn({
            let host = host.clone();
            async move { host.register().await }
        });
        arrived.notified().await;
        host.stopped().await;
        release.notify_one();

        assert!(registering.await.unwrap().is_err(), "stopped: not registered");
        let handed_back: Vec<_> = server
            .asked()
            .into_iter()
            .filter(|a| a.is("POST", "/api/v1/plugins/stopped"))
            .filter_map(|a| a.header("authorization").map(str::to_owned))
            .collect();
        assert_eq!(handed_back, ["Bearer late"]);
    }

    #[test]
    fn a_failed_registration_retries_within_seconds_backing_off_to_the_heartbeat() {
        let beat = Duration::from_secs(REGISTER_EVERY_SECS);
        assert_eq!(next_registration(true, None), beat, "registered: the heartbeat");
        let mut wait = next_registration(false, None);
        assert_eq!(wait, Duration::from_secs(1), "a server restarting is back in seconds");
        let mut waits = vec![wait];
        for _ in 0..8 {
            wait = next_registration(false, Some(wait));
            waits.push(wait);
        }
        assert!(waits.windows(2).all(|w| w[1] >= w[0]), "{waits:?}");
        assert_eq!(*waits.last().unwrap(), beat, "never slower than the heartbeat");
        assert_eq!(next_registration(true, Some(wait)), beat);
    }

    #[tokio::test]
    async fn stopping_does_not_wait_forever_on_an_open_stream() {
        let never = || async {
            axum::body::Body::from_stream(futures::stream::pending::<Result<axum::body::Bytes, std::io::Error>>())
        };
        let app = Router::new().route("/forever", get(never));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/forever", listener.local_addr().unwrap());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve_until(
            listener,
            app,
            async move {
                let _ = stopped.await;
            },
            Duration::from_millis(200),
        ));
        let open = reqwest::get(url).await.unwrap();
        assert_eq!(open.status(), 200);
        let _ = stop.send(());
        crate::testing::comes("its end, not waiting on the stream", server).await.unwrap().unwrap();
    }

    /// Answers with the defaults.
    struct Quiet;

    #[async_trait::async_trait]
    impl Plugin for Quiet {
        fn manifest(&self) -> Manifest {
            Manifest { id: "quiet".into(), name: "Quiet".into(), version: "1".into(), ..Default::default() }
        }
    }

    #[tokio::test]
    async fn a_registered_plugin_answers_only_the_server() {
        // Another plugin on its network could send any user's headers: only
        // a call showing this plugin's key (which only the server and it
        // know) is the server's.
        let host = Host::new("http://127.0.0.1:9", "http://127.0.0.1:9", None);
        let base =
            crate::testing::serve(routes(Arc::new(Quiet), Some(host.clone()), Handling::new(EVENTS_AT_ONCE))).await;
        let http = reqwest::Client::new();
        let status = |path: &str, key: Option<&str>| {
            let url = format!("{base}{path}");
            let mut req = if path.starts_with("/v1/capabilities/") { http.post(url) } else { http.get(url) };
            if let Some(k) = key {
                req = req.header(KEY_HEADER, k);
            }
            async move { req.send().await.unwrap().status().as_u16() }
        };
        assert_eq!(status("/v1/capabilities/calendar", Some("anything")).await, 401, "not registered yet: nobody's");
        *host.inner.key.write().unwrap() = Some("the-key".into());
        assert_eq!(status("/v1/capabilities/calendar", None).await, 401);
        assert_eq!(status("/v1/capabilities/calendar", Some("a-guess")).await, 401);
        // Past the key: the calendar asks for its range.
        assert_eq!(status("/v1/capabilities/calendar", Some("the-key")).await, 422);
        // What the server reads before it has issued a key, and probes.
        assert_eq!(status("/v1/manifest", None).await, 200);
        assert_eq!(status("/healthz", None).await, 200);
    }

    /// Else it would stop as it starts, saying nothing.
    #[test]
    #[should_panic(expected = "Ctrl-C handler: Custom { kind: Other, error: \"no more handles\" }")]
    fn a_ctrl_c_that_cant_be_listened_for_is_said() {
        pressed(Err(std::io::Error::other("no more handles")));
    }
}
