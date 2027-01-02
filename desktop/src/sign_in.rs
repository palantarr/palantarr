//! Signing in to a server behind a login, for the copy of it kept here. The
//! server's own page signs in as in a browser; the embedded server that
//! follows it can't, so the app does by the device flow
//! ([`palantarr_device_login`]), as a client of its own at the provider:
//!
//! 1. the server is asked who the user is: an answer, and there's no login
//!    (or the one kept here still works);
//! 2. sent to sign in instead, the server's web app says where and as which
//!    client (`/app-login`, open, no secret in it), or nothing, and then
//!    only its own page can sign them in ([`Step::NotOffered`]);
//! 3. the provider gives a code and a page to enter it on: the app's page
//!    shows both, and reads how it goes ([`SignIn::view`]) until the user
//!    has approved it;
//! 4. the tokens are kept once the server has taken them.
//!
//! The tokens are sealed under the embedded server's key in the data folder
//! ([`FILE`]), refreshed as they're asked for, and never in the view, a log
//! or an error. A refresh the provider refuses drops them: the server then
//! wants a login again, which the sync's status says, and nothing else kept
//! here changes.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use palantarr_device_login::{self as device_login, DeviceCode, Login, Provider};
use palantarr_server::{
    certificates::Trust,
    follow::{self, SignedIn},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{device::write_whole, embedded};

/// Where the logins are kept, sealed, in the data folder.
pub const FILE: &str = "logins.sealed";
/// What they're sealed for: no plugin's setting opens as them.
const SEALED_FOR: &str = "palantarr-app:logins";

/// Logins by the server they're at.
type Logins = BTreeMap<String, Login>;

/// The user's logins at servers, and one being made.
pub struct SignIn {
    dir: Result<PathBuf, String>,
    kept: Mutex<Logins>,
    /// One refresh at a time: a refresh token is often good only once.
    refreshing: tokio::sync::Mutex<()>,
    flow: Mutex<Option<Flow>>,
}

/// Signing in to `server`: how it goes, and what waits for the approval.
struct Flow {
    server: String,
    step: Arc<Mutex<Step>>,
    waiting: Option<tokio::task::AbortHandle>,
}

impl Drop for Flow {
    fn drop(&mut self) {
        if let Some(waiting) = &self.waiting {
            waiting.abort();
        }
    }
}

/// What the page shows of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
enum Step {
    /// The server has no login.
    Open,
    /// The user is to open `page` and enter `code` (`link` has it filled in,
    /// where the provider can).
    Waiting {
        code: String,
        page: String,
        link: String,
    },
    SignedIn,
    /// The server has a login, on its own page alone: there's no signing in
    /// for a copy, and no use trying again.
    NotOffered,
    Failed {
        error: String,
    },
}

/// What a server's `/app-login` says.
#[derive(Deserialize)]
struct AppLogin {
    issuer: String,
    client_id: String,
    /// What to ask for beside the usual, where it says.
    #[serde(default)]
    scope: String,
}

impl SignIn {
    /// The logins kept in `dir`. Ones that can't be read are said, and are
    /// as none: the servers want a login again.
    pub fn open(dir: Result<PathBuf, String>) -> SignIn {
        let kept = dir.as_ref().map_err(Clone::clone).and_then(|dir| read(dir)).unwrap_or_else(|e| {
            tracing::error!(error = %e, "the logins at servers can't be read: signing in again is needed");
            Logins::new()
        });
        SignIn { dir, kept: Mutex::new(kept), refreshing: tokio::sync::Mutex::default(), flow: Mutex::default() }
    }

    /// Forgets every login but the one at `server`.
    pub fn keep_only(&self, server: Option<&str>) -> Result<(), String> {
        self.change(|logins| logins.retain(|at, _| Some(at.as_str()) == server))
    }

    /// The login at `server`, for the server following it: its certificates,
    /// and its provider's, taken as `trust` says.
    pub fn at(self: &Arc<Self>, server: &str, trust: &Trust) -> Arc<dyn SignedIn> {
        Arc::new(At { sign_in: self.clone(), server: server.to_owned(), trust: trust.clone() })
    }

    /// How signing in goes, for the page: its server and step, no token.
    pub fn view(&self) -> Value {
        let flow = locked(&self.flow);
        let Some(flow) = flow.as_ref() else { return Value::Null };
        let mut view = json!(*locked(&flow.step));
        view["server"] = json!(flow.server);
        view
    }

    /// Starts signing in to `server`, in place of any under way: done at
    /// once where it has no login, or takes the one kept here. `trust` is for
    /// it and its provider.
    pub async fn begin(self: &Arc<Self>, server: &str, trust: &Trust) -> Result<(), String> {
        *locked(&self.flow) = None;
        let http = client(trust)?;
        let kept = self.token(server, trust).await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "the login kept can't be refreshed: signing in anew");
            None
        });
        if takes(&http, server, kept.as_deref()).await? {
            let step = if kept.is_some() { Step::SignedIn } else { Step::Open };
            self.show(server, Arc::new(Mutex::new(step)), None);
            return Ok(());
        }
        let Some(at) = app_login(&http, server).await? else {
            tracing::info!(%server, "its login is on its own page alone: no copy of it can be kept");
            self.show(server, Arc::new(Mutex::new(Step::NotOffered)), None);
            return Ok(());
        };
        let provider = device_login::discover(&http, &at.issuer).await?;
        let code = device_login::start(&http, &provider, &at.client_id, &at.scope).await?;
        let step = Arc::new(Mutex::new(waiting(&code)?));
        let (sign_in, to, said) = (self.clone(), server.to_owned(), step.clone());
        let task = tokio::spawn(async move {
            let done = sign_in.finish(&http, &to, &at, (&provider, &code)).await;
            *locked(&said) = match done {
                Ok(()) => Step::SignedIn,
                Err(error) => {
                    tracing::warn!(server = %to, %error, "not signed in");
                    Step::Failed { error }
                }
            };
        });
        self.show(server, step, Some(task.abort_handle()));
        Ok(())
    }

    /// `step` is how signing in to `server` goes, from now.
    fn show(&self, server: &str, step: Arc<Mutex<Step>>, waiting: Option<tokio::task::AbortHandle>) {
        *locked(&self.flow) = Some(Flow { server: server.to_owned(), step, waiting });
    }

    /// Waits for the approval, then keeps the login `server` has taken.
    async fn finish(
        &self,
        http: &reqwest::Client,
        server: &str,
        at: &AppLogin,
        (provider, code): (&Provider, &DeviceCode),
    ) -> Result<(), String> {
        let login = device_login::finish(http, provider, &at.client_id, code, &at.issuer).await?;
        if !takes(http, server, Some(&login.id_token)).await? {
            return Err(format!(
                "you signed in, but {server} doesn't take it: {} isn't among its login's audiences",
                at.client_id
            ));
        }
        self.change(|logins| {
            logins.insert(server.to_owned(), login);
        })
    }

    /// The token to call `server` with, refreshed if it's about to lapse.
    async fn token(&self, server: &str, trust: &Trust) -> Result<Option<String>, String> {
        let _one = self.refreshing.lock().await;
        let Some(login) = locked(&self.kept).get(server).cloned() else { return Ok(None) };
        if !device_login::fresh(&login.id_token) {
            let next = device_login::current(&client(trust)?, &login)
                .await
                .map_err(|e| format!("the login at {server} can't be refreshed: {e}"))?;
            self.renewed(server, &login, next);
        }
        Ok(locked(&self.kept).get(server).map(|l| l.id_token.clone()))
    }

    /// `next` in place of `login` at `server`, or, refused, none; unless
    /// they signed in anew (or out) meanwhile.
    fn renewed(&self, server: &str, login: &Login, next: Option<Login>) {
        if next.is_none() {
            tracing::warn!(%server, "the provider refused to renew the login: signing in again is needed");
        }
        let kept = self.change(|logins| {
            if logins.get(server) == Some(login) {
                logins.remove(server);
                logins.extend(next.map(|next| (server.to_owned(), next)));
            }
        });
        if let Err(e) = kept {
            tracing::error!(%server, error = %e, "the login's refresh is kept for this run only");
        }
    }

    /// Changes the logins, and keeps them so.
    fn change(&self, change: impl FnOnce(&mut Logins)) -> Result<(), String> {
        let mut kept = locked(&self.kept);
        let before = kept.clone();
        change(&mut kept);
        if *kept == before {
            return Ok(());
        }
        write(self.dir.as_ref().map_err(Clone::clone)?, &kept)
    }
}

/// The login at one server, as [`follow`] asks for it.
struct At {
    sign_in: Arc<SignIn>,
    server: String,
    trust: Trust,
}

#[async_trait::async_trait]
impl SignedIn for At {
    async fn token(&self) -> Result<Option<String>, String> {
        self.sign_in.token(&self.server, &self.trust).await
    }
}

/// What `m` holds: each change to it is one step, so it's whole even after
/// a panic elsewhere.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn client(trust: &Trust) -> Result<reqwest::Client, String> {
    trust
        .on(follow::client().timeout(Duration::from_secs(30)), None)?
        .build()
        .map_err(|e| format!("no HTTP client: {e}"))
}

/// The code as the page shows it; only a web page is ever opened for it.
fn waiting(code: &DeviceCode) -> Result<Step, String> {
    let web = |page: &str| {
        reqwest::Url::parse(page).ok().filter(|u| matches!(u.scheme(), "http" | "https")).map(|_| page.to_owned())
    };
    let page = web(&code.verification_uri).ok_or("the provider's sign-in page isn't a web address")?;
    let link = code.verification_uri_complete.as_deref().and_then(web).unwrap_or_else(|| page.clone());
    Ok(Step::Waiting { code: code.user_code.clone(), page, link })
}

/// Whether `server` answers who the user is, called with `token`; false
/// where it wants a login first.
async fn takes(http: &reqwest::Client, server: &str, token: Option<&str>) -> Result<bool, String> {
    let req = http.get(format!("{server}/api/v1/me"));
    let req = match token {
        Some(token) => req.bearer_auth(token),
        None => req,
    };
    let r = req.send().await.map_err(|e| format!("can't reach {server}: {e}"))?;
    if follow::wants_login(&r) {
        return Ok(false);
    }
    if !r.status().is_success() {
        return Err(format!("{server} didn't say who you are: HTTP {}", r.status().as_u16()));
    }
    r.json::<Value>().await.map(|_| true).map_err(|_| format!("{server} doesn't answer as a server of this app's does"))
}

/// Where the app signs in to `server`, as its web app says; none where it
/// doesn't say: nothing there, or its login in front of that too. A server
/// that's failing is an error, as it may say once it's back.
async fn app_login(http: &reqwest::Client, server: &str) -> Result<Option<AppLogin>, String> {
    let r = http.get(format!("{server}/app-login")).send().await.map_err(|e| format!("can't reach {server}: {e}"))?;
    let answered = r.url().scheme().to_owned();
    let status = r.status();
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(format!("{server} didn't say where to sign in: HTTP {}", status.as_u16()));
    }
    if !status.is_success() {
        return Ok(None);
    }
    // A page in its place is a login's, or a server's without one to tell.
    let Ok(at) = r.json::<AppLogin>().await else { return Ok(None) };
    secure(server, &answered, &at.issuer)?;
    Ok(Some(at))
}

/// Refuses to send tokens in the clear where it isn't asked to: to a
/// `server` that `answered` on https, its address given as http (a token
/// would go there first), or, from one on https, to an `issuer` that isn't.
fn secure(server: &str, answered: &str, issuer: &str) -> Result<(), String> {
    if answered == "https" && !server.starts_with("https://") {
        return Err(format!("{server} is on https: connect to its https:// address"));
    }
    if server.starts_with("https://") && !issuer.starts_with("https://") {
        return Err(format!("{server}'s login is at {issuer}, not on https: not signing in there"));
    }
    Ok(())
}

/// The logins kept in `dir`: none when there's no file.
fn read(dir: &Path) -> Result<Logins, String> {
    let path = dir.join(FILE);
    let sealed = match std::fs::read_to_string(&path) {
        Ok(sealed) => sealed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Logins::new()),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    let text = embedded::sealer(dir)?.open(SEALED_FOR, sealed.trim());
    let text = text.ok_or_else(|| format!("{} isn't sealed with this app's key", path.display()))?;
    // Its error would quote what it read.
    serde_json::from_str(&text).map_err(|_| format!("{} doesn't hold logins", path.display()))
}

/// Keeps `logins` in `dir`, sealed; none, no file.
fn write(dir: &Path, logins: &Logins) -> Result<(), String> {
    if logins.is_empty() {
        let path = dir.join(FILE);
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("couldn't remove {}: {e}", path.display()))
            }
            _ => Ok(()),
        };
    }
    let text = serde_json::to_string(logins).map_err(|e| e.to_string())?;
    write_whole(dir, FILE, &embedded::sealer(dir)?.seal(SEALED_FOR, &text))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use palantarr_device_login::{expires, testing::Provider as Idp};
    use palantarr_sdk::testing::TempDir;
    use palantarr_server::{api, registry::Registry, testing::login_proxy};
    use palantarr_store::Store;

    use super::*;
    use crate::device::{
        Device,
        tests::{endpoint, recording, unwatched},
    };

    /// A real server behind a login, its provider beside it.
    struct Site {
        url: String,
        idp: Idp,
        store: Store,
        /// Whether its login proxy takes the app's tokens.
        takes: Arc<AtomicBool>,
    }

    impl Site {
        async fn start() -> Site {
            let idp = Idp::start("palantarr-app").await;
            let store = Store::in_memory().await.unwrap();
            let takes = Arc::new(AtomicBool::new(true));
            let on = takes.clone();
            let url = palantarr_sdk::testing::serve(login_proxy(
                api::router(api::AppState::new(Registry::new(), store.clone(), None, false)),
                Some(json!({ "issuer": idp.issuer, "client_id": "palantarr-app", "scope": "for:palantarr-app" })),
                move |token| on.load(Ordering::SeqCst) && expires(token).is_some_and(|exp| exp > now()),
            ))
            .await;
            Site { url, idp, store, takes }
        }

        /// The user's settings there.
        async fn settings(&self) -> Value {
            Value::Object(self.store.stamped_settings("default").await.unwrap().0)
        }
    }

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    }

    /// The app, as its page talks to it, noting everything it's answered.
    struct App {
        url: String,
        http: reqwest::Client,
        device: Arc<Mutex<Device>>,
        answers: Mutex<String>,
    }

    impl App {
        async fn open(dir: &Path) -> App {
            let (start, _) = recording();
            let (url, device, http) = endpoint(Device::open(Ok(dir.to_owned()), start, unwatched())).await;
            App { url, http, device, answers: Mutex::default() }
        }

        async fn said(&self, req: reqwest::RequestBuilder) -> (u16, Value) {
            let r = req.send().await.unwrap();
            let status = r.status().as_u16();
            let text = r.text().await.unwrap();
            self.answers.lock().unwrap().push_str(&text);
            (status, serde_json::from_str(&text).unwrap())
        }

        async fn begin(&self, server: &str) -> (u16, Value) {
            self.said(self.http.post(format!("{}/login", self.url)).json(&json!({ "server": server }))).await
        }

        /// How signing in went, once it's no longer waiting.
        async fn settled(&self) -> Value {
            for _ in 0..600 {
                let (_, view) = self.said(self.http.get(&self.url)).await;
                if view["login"]["step"] != "waiting" {
                    return view["login"].clone();
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!("still waiting for the approval");
        }

        /// Signs in to `site` and keeps a copy of it: the copy's address.
        async fn copy(&self, site: &Site) -> String {
            self.begin(&site.url).await;
            assert_eq!(self.settled().await["step"], "signed_in");
            let copy = json!({ "mode": "client", "server": site.url, "keep_copy": true });
            let (_, view) = self.said(self.http.put(&self.url).json(&copy)).await;
            self.local(&view)
        }

        fn local(&self, view: &Value) -> String {
            view["local"].as_str().unwrap_or_else(|| panic!("no copy running: {view}")).to_owned()
        }

        /// The user's settings written here.
        async fn write(&self, local: &str, settings: Value) {
            self.said(self.http.put(format!("{local}/api/v1/settings")).json(&settings)).await;
        }

        /// A pass now: the status.
        async fn sync(&self, local: &str) -> Value {
            self.said(self.http.post(format!("{local}/api/v1/sync/now"))).await.1
        }

        fn stop(self) -> String {
            self.device.lock().unwrap().stop();
            self.answers.into_inner().unwrap()
        }
    }

    #[tokio::test]
    async fn a_copy_follows_a_server_behind_a_login() {
        let tmp = TempDir::new("sign-in-copy");
        let site = Site::start().await;
        let app = App::open(tmp.path()).await;

        // Each step said: the page and the code, then signed in.
        let (status, view) = app.begin(&format!("{}/", site.url)).await;
        assert_eq!(status, 200, "{view}");
        let page = format!("{}/device", site.idp.issuer);
        assert_eq!(
            view["login"],
            json!({ "server": site.url, "step": "waiting", "code": "WDJB-MJHT", "page": page, "link": page })
        );
        assert!(site.idp.scope().ends_with(" for:palantarr-app"), "{}: what the server said to ask", site.idp.scope());
        let local = app.copy(&site).await;
        app.write(&local, json!({ "start_page": "calendar" })).await;
        let synced = app.sync(&local).await;
        assert_eq!((&synced["error"], &synced["sign_in"]), (&Value::Null, &json!(false)), "{synced}");
        assert_eq!(site.settings().await["start_page"], "calendar");
        app.stop();

        // The next start: signed in still, its login opened again.
        let app = App::open(tmp.path()).await;
        let local = app.local(&app.said(app.http.get(&app.url)).await.1);
        assert_eq!(app.sync(&local).await["error"], Value::Null);
        // Asked to sign in there again: nothing to do.
        assert_eq!(app.begin(&site.url).await.1["login"]["step"], "signed_in");
        // A copy no longer kept: its login goes with it.
        assert!(tmp.path().join(FILE).is_file());
        app.said(app.http.put(&app.url).json(&json!({ "mode": "client", "server": site.url }))).await;
        assert!(!tmp.path().join(FILE).exists());
        app.stop();
    }

    #[tokio::test]
    async fn a_token_is_refreshed_before_it_expires() {
        let tmp = TempDir::new("sign-in-refresh");
        let site = Site::start().await;
        let app = App::open(tmp.path()).await;
        let local = app.copy(&site).await;
        app.sync(&local).await;
        assert_eq!(site.idp.given(), 1, "good for an hour: used as it is");

        // About to lapse: a new one before the call, the refresh token given
        // with each used for the next.
        site.idp.tokens_last(30);
        let sign_in = app.device.lock().unwrap().sign_in();
        sign_in.change(|logins| logins.get_mut(&site.url).unwrap().id_token = soon()).unwrap();
        let given = site.idp.given();
        for _ in 0..2 {
            let synced = app.sync(&local).await;
            assert_eq!(synced["error"], Value::Null, "{synced}");
        }
        assert!(site.idp.given() > given + 1, "{} given", site.idp.given());
        app.stop();
        assert_eq!(read(tmp.path()).unwrap()[&site.url].refresh_token, Some(format!("r{}", site.idp.given())));
    }

    /// An ID token about to lapse.
    fn soon() -> String {
        palantarr_device_login::testing::jwt("ada@example.com", now() + 20)
    }

    /// The app's access revoked at the provider: said, what's written here
    /// waits, and goes once they've signed in again, with no restart. A
    /// provider that's only down asks for nothing.
    #[tokio::test]
    async fn a_refused_refresh_asks_to_sign_in_again() {
        let tmp = TempDir::new("sign-in-refused");
        let site = Site::start().await;
        let app = App::open(tmp.path()).await;
        let local = app.copy(&site).await;
        let sign_in = app.device.lock().unwrap().sign_in();
        sign_in.change(|logins| logins.get_mut(&site.url).unwrap().id_token = soon()).unwrap();

        site.idp.breaks(true);
        let down = app.sync(&local).await;
        assert!(down["error"].as_str().is_some_and(|e| e.contains("503")), "{down}");
        assert_eq!(down["sign_in"], false, "{down}");
        site.idp.breaks(false);

        site.idp.refuses(true);
        app.write(&local, json!({ "start_page": "library" })).await;
        let refused = app.sync(&local).await;
        assert_eq!(refused["sign_in"], true, "{refused}");
        assert!(refused["error"].as_str().is_some_and(|e| e.contains("sign in again")), "{refused}");
        assert_eq!(site.settings().await, json!({}));
        let (_, here) = app.said(app.http.get(format!("{local}/api/v1/settings"))).await;
        assert_eq!(here["start_page"], "library", "{here}");

        site.idp.refuses(false);
        assert_eq!(app.begin(&site.url).await.1["login"]["step"], "waiting");
        assert_eq!(app.settled().await["step"], "signed_in");
        let back = app.sync(&local).await;
        app.stop();
        assert_eq!((&back["sign_in"], &back["error"]), (&json!(false), &Value::Null), "{back}");
        assert_eq!(site.settings().await["start_page"], "library");
    }

    #[tokio::test]
    async fn the_tokens_never_reach_the_page() {
        let tmp = TempDir::new("sign-in-tokens");
        let site = Site::start().await;
        let app = App::open(tmp.path()).await;
        let local = app.copy(&site).await;
        app.sync(&local).await;
        for path in ["me", "settings", "sync/status", "plugins", "health", "doctor"] {
            let r = app.http.get(format!("{local}/api/v1/{path}")).send().await.unwrap();
            let text = r.text().await.unwrap();
            app.answers.lock().unwrap().push_str(&text);
        }
        let login = read(tmp.path()).unwrap().remove(&site.url).expect("kept");
        app.begin(&site.url).await;
        let answers = app.stop();
        let refresh = format!("{:?}", login.refresh_token.unwrap());
        assert!(!answers.contains(&login.id_token) && !answers.contains(&refresh), "{answers}");
        // Nor any file as it is.
        for file in std::fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()) {
            let bytes = std::fs::read(&file).unwrap();
            let found = String::from_utf8_lossy(&bytes).contains(&login.id_token);
            assert!(!found, "{} holds the token", file.display());
        }
    }

    /// A login on the server's own page alone is no failure: said as that,
    /// whether nothing is at `/app-login` or the login is in front of it too.
    /// One that's only failing may say yet.
    #[tokio::test]
    async fn a_login_on_the_servers_own_page_alone_is_said_as_that() {
        use axum::{Router, http::StatusCode, response::Html, routing::get};
        let tmp = TempDir::new("sign-in-not-offered");
        let app = App::open(tmp.path()).await;
        let wants = || Router::new().route("/api/v1/me", get(|| async { StatusCode::UNAUTHORIZED }));
        let redirects = || async { (StatusCode::FOUND, [("location", "https://login.example/start")]) };
        for theirs in [
            wants(),
            wants().route("/app-login", get(redirects)),
            wants().route("/app-login", get(|| async { StatusCode::UNAUTHORIZED })),
            wants().route("/app-login", get(|| async { Html("<h1>Sign in</h1>") })),
        ] {
            let url = palantarr_sdk::testing::serve(theirs).await;
            let (status, view) = app.begin(&url).await;
            assert_eq!(status, 200, "{view}");
            assert_eq!(view["login"], json!({ "server": url, "step": "not_offered" }));
        }
        for failing in [StatusCode::BAD_GATEWAY, StatusCode::TOO_MANY_REQUESTS] {
            let down = wants().route("/app-login", get(move || async move { failing }));
            let (status, said) = app.begin(&palantarr_sdk::testing::serve(down).await).await;
            assert_eq!(status, 502, "{said}");
            assert!(said["error"].as_str().unwrap().contains(failing.as_str()), "{said}");
        }
        app.stop();
    }

    /// Where it can't sign in, why; and where there's no login, nothing to do.
    #[tokio::test]
    async fn a_server_the_app_cant_sign_in_to_says_why() {
        let tmp = TempDir::new("sign-in-why");
        let app = App::open(tmp.path()).await;
        let store = Store::in_memory().await.unwrap();
        let router = || api::router(api::AppState::new(Registry::new(), store.clone(), None, false));

        let (status, stranger) = {
            let r = reqwest::Client::new().post(format!("{}/login", app.url)).json(&json!({ "server": "http://a" }));
            app.said(r).await
        };
        assert_eq!(status, 401, "{stranger}");
        assert_eq!(app.begin("ftp://palantarr.example").await.0, 400);

        let open = palantarr_sdk::testing::serve(router()).await;
        assert_eq!(app.begin(&open).await.1["login"], json!({ "server": open, "step": "open" }));

        let theirs = palantarr_sdk::testing::serve(login_proxy(router(), None, |_| true)).await;
        assert_eq!(app.begin(&theirs).await.1["login"]["step"], "not_offered");

        // Approved, but the proxy doesn't take the app's client.
        let site = Site::start().await;
        site.takes.store(false, Ordering::SeqCst);
        app.begin(&site.url).await;
        let failed = app.settled().await;
        assert_eq!(failed["step"], "failed", "{failed}");
        assert!(failed["error"].as_str().unwrap().contains("palantarr-app isn't among"), "{failed}");
        assert!(!tmp.path().join(FILE).exists(), "not kept");
        app.stop();
    }

    #[test]
    fn tokens_go_in_the_clear_only_where_the_user_said_so() {
        assert!(secure("http://10.0.0.2:8080", "http", "http://10.0.0.2:8080/dex").is_ok());
        assert!(secure("https://palantarr.example", "https", "https://login.example").is_ok());
        let moved = secure("http://palantarr.example", "https", "https://login.example").unwrap_err();
        assert!(moved.contains("https:// address"), "{moved}");
        assert!(secure("https://palantarr.example", "https", "http://login.example").is_err());
    }

    /// Logins sealed with another key, or not logins: none, and said.
    #[test]
    fn logins_that_cant_be_opened_are_as_none() {
        let tmp = TempDir::new("sign-in-unread");
        std::fs::write(tmp.path().join(FILE), "not sealed").unwrap();
        assert!(read(tmp.path()).unwrap_err().contains("key"));
        assert!(locked(&SignIn::open(Ok(tmp.path().to_owned())).kept).is_empty());
        assert!(locked(&SignIn::open(Err("no data folder".into())).kept).is_empty());
    }
}
