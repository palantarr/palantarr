//! Large media by an address of its own: which files go there, by what
//! grant, who may, and what else is refused there. One server, by two names.

#![allow(clippy::unwrap_used)]

mod common;

use common::{
    Server,
    followed::{FILM, Film, Vault},
};
use palantarr_api::{FilesGo, MediaAddressUpdate, OutOfReach};
use palantarr_server::{
    api::{self, AppState},
    auth,
    media_address::Deployed,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::{Client, Method, Response, StatusCode, header};
use serde_json::{Value, json};

const MB: u64 = 1024 * 1024;

/// A server and its media address.
struct Setup {
    server: Server,
    media: String,
    /// Follows nowhere: where it's sent is what's asked.
    http: Client,
}

/// Serves `state` by two addresses, as one with a media address is: its own,
/// and that one (this machine's other name), which `set` goes with. The
/// server, and the media address.
async fn serve_with_media(state: AppState, set: MediaAddressUpdate) -> (Server, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    let state = state.with_media_address(Deployed { address: Some(address.clone()), set, ..Deployed::default() });
    let ui = common::spawn_on(listener, api::router(state.clone())).await;
    (Server { ui, plugins: common::spawn(api::plugin_router(state)).await }, address)
}

/// A server behind a login or not, `set` so, with a small film (`1`) and
/// one said to be of 50 MB (`2`).
async fn setup(login: bool, set: MediaAddressUpdate) -> Setup {
    let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, login)
        .with_login_secret(common::LOGIN_SECRET)
        .with_admins(["ada@example.com".into()]);
    let (server, media) = serve_with_media(state, set).await;
    let vault = Vault::of(vec![Film::new("1", "Small"), Film::new("2", "Big")]);
    vault.change("2", |f| f.files[0].0.size_bytes = Some(50 * MB));
    server.register(vault, None).await;
    let http = Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    Setup { server, media, http }
}

impl Setup {
    async fn ask(&self, method: Method, path: &str) -> Response {
        let url = format!("{}/api/v1/{path}", self.server.ui);
        self.http.request(method, url).header(auth::EMAIL_HEADER, "ada@example.com").send().await.unwrap()
    }

    /// Where `path` is sent on to: on the media address, by a grant.
    async fn sent(&self, path: &str) -> String {
        let r = self.ask(Method::GET, path).await;
        assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT, "{path}");
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        self.by_grant(r.headers()[header::LOCATION].to_str().unwrap())
    }

    fn by_grant(&self, url: &str) -> String {
        assert!(url.starts_with(&format!("{}/api/v1/asset-grants/", self.media)), "{url}");
        url.to_owned()
    }

    async fn minted(&self, path: &str) -> String {
        let r: Value = self.ask(Method::POST, path).await.json().await.unwrap();
        r["url"].as_str().unwrap().to_owned()
    }
}

/// What `url` answers whoever has it alone: no login.
async fn bare(url: &str) -> Response {
    Client::new().get(url).send().await.unwrap()
}

#[tokio::test]
async fn what_goes_by_the_media_address_is_a_grant_there_for_that_alone() {
    let s = setup(true, MediaAddressUpdate::default()).await;
    let played = s.by_grant(&s.minted("downloads/vault/film/1/grant/file%3A1").await);
    let r = bare(&played).await;
    assert!(!r.headers().contains_key(header::CONTENT_DISPOSITION), "a viewer reads it");
    assert_eq!(r.bytes().await.unwrap(), FILM);

    for way in ["file", "keep"] {
        let r = bare(&s.sent(&format!("downloads/vault/film/1/{way}/file%3A1")).await).await;
        assert_eq!(
            (r.status(), &r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN]),
            (StatusCode::OK, &"*".parse().unwrap())
        );
        let named = r.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().to_owned();
        assert!(named.starts_with("attachment") && named.contains("A Film.mkv"), "{named}");
        let shown = r.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS].to_str().unwrap();
        assert!(shown.contains("Content-Disposition"), "a page reads its name: {shown}");
        assert_eq!(r.bytes().await.unwrap(), FILM, "{way}");
    }
    let file = s.sent("downloads/vault/film/1/file/file%3A1").await;
    assert_eq!(bare(&format!("{file}/s1/0.ts")).await.status(), StatusCode::NOT_FOUND);

    let zip = bare(&s.sent("downloads/vault/film/1/bundle?roles=primary").await).await;
    assert!(zip.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().contains("film-1.zip"));
    let zip = zip.bytes().await.unwrap();
    assert!(zip.windows(FILM.len()).any(|w| w == FILM));
    // What's wrong is said before it's sent on.
    for (path, status) in [("film/1/bundle?roles=artwork", 404), ("film/1/file/none", 404)] {
        assert_eq!(s.ask(Method::GET, &format!("downloads/vault/{path}")).await.status(), status, "{path}");
    }
    // The public media API answers the same way.
    let public = format!("{}/api/media/v1/downloads/vault/film/1/file/file%3A1", s.server.ui);
    let r = s.http.get(public).header(auth::EMAIL_HEADER, "ada@example.com").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
}

#[tokio::test]
async fn a_small_file_stays_on_the_apps_address() {
    let types = [("zine".to_owned(), FilesGo::App)].into();
    let s = setup(true, MediaAddressUpdate { from_mb: Some(50), types: Some(types), ..Default::default() }).await;
    let item = "downloads/vault/film";
    assert!(s.minted(&format!("{item}/1/grant/file%3A1")).await.starts_with("/api/v1/asset-grants/"));
    assert_eq!(s.ask(Method::GET, &format!("{item}/1/file/file%3A1")).await.status(), StatusCode::OK);
    assert_eq!(s.ask(Method::GET, &format!("{item}/1/bundle")).await.status(), StatusCode::OK);
    s.by_grant(&s.minted(&format!("{item}/2/grant/file%3A2")).await);
    s.sent(&format!("{item}/2/file/file%3A2")).await;
    s.sent(&format!("{item}/2/bundle")).await;
}

/// A page can't follow a redirect and say what became of it: it's told the
/// address instead. And it comes by the app's only if the rule lets it.
#[tokio::test]
async fn one_who_cant_reach_it_gets_the_apps_address_when_the_rule_says_so() {
    for (out_of_reach, falls_back) in [(OutOfReach::Say, false), (OutOfReach::App, true)] {
        let s = setup(true, MediaAddressUpdate { out_of_reach: Some(out_of_reach), ..Default::default() }).await;
        let item = "downloads/vault/film/1";
        for path in ["file/file%3A1", "bundle", "keep/file%3A1"] {
            let told: Value = s.ask(Method::GET, &format!("{item}/{path}?by=grant")).await.json().await.unwrap();
            s.by_grant(told["url"].as_str().unwrap());
            let r = s.ask(Method::GET, &format!("{item}/{path}?by=app")).await;
            assert_eq!(r.status().is_success(), falls_back, "{path} {out_of_reach:?}: {}", r.status());
        }
        let again = s.minted(&format!("{item}/grant/file%3A1?by=app")).await;
        assert_eq!(again.starts_with('/'), falls_back, "{again}");
    }
}

#[tokio::test]
async fn the_media_address_serves_grants_alone() {
    for login in [true, false] {
        let s = setup(login, MediaAddressUpdate::default()).await;
        for path in [
            "/api/v1/me",
            "/api/v1/library/page",
            "/api/v1/health",
            "/healthz",
            "/api/v1/plugins",
            "/api/v1/media-address",
        ] {
            let asked = s.http.get(format!("{}{path}", s.media)).header(auth::EMAIL_HEADER, "ada@example.com");
            assert_eq!(asked.send().await.unwrap().status(), StatusCode::NOT_FOUND, "{path}, login: {login}");
        }
        let tried = bare(&format!("{}/api/v1/asset-grants/-", s.media)).await;
        assert_eq!(tried.status(), StatusCode::NO_CONTENT);
        assert_eq!(tried.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        let played = s.minted("downloads/vault/film/1/grant/file%3A1").await;
        assert_eq!(bare(&played).await.status(), StatusCode::OK, "login: {login}");
    }
}

/// Whoever may no longer take files away can't with a grant from before.
#[tokio::test]
async fn a_grant_to_take_a_file_away_asks_its_users_permission_as_its_spent() {
    let s = setup(true, MediaAddressUpdate::default()).await;
    let bo = |method, path: &str| {
        s.http.request(method, format!("{}/api/v1/{path}", s.server.ui)).header(auth::EMAIL_HEADER, "bo@example.com")
    };
    assert!(bo(Method::GET, "me").send().await.unwrap().status().is_success());
    let mut urls = vec![];
    for path in ["file/file%3A1", "keep/file%3A1", "bundle"] {
        let r = bo(Method::GET, &format!("downloads/vault/film/1/{path}")).send().await.unwrap();
        urls.push(r.headers()[header::LOCATION].to_str().unwrap().to_owned());
    }
    for url in &urls {
        assert_eq!(bare(url).await.status(), StatusCode::OK);
    }
    let guest = s.http.put(format!("{}/api/v1/users/bo@example.com", s.server.ui)).json(&json!({ "group": "guest" }));
    assert!(guest.header(auth::EMAIL_HEADER, "ada@example.com").send().await.unwrap().status().is_success());
    for url in &urls {
        assert_eq!(bare(url).await.status(), StatusCode::FORBIDDEN, "{url}");
    }
}

#[tokio::test]
async fn an_admin_keeps_the_rule_and_the_deployments_part_wins() {
    let s = setup(true, MediaAddressUpdate { from_mb: Some(7), ..Default::default() }).await;
    let url = format!("{}/api/v1/media-address", s.server.ui);
    let put = |who: &str, body: Value| s.http.put(&url).header(auth::EMAIL_HEADER, who).json(&body).send();
    let print = "AB:".repeat(31) + "AB";
    let kept = json!({ "certificates": [print], "from_mb": 9, "types": { "film": "app" }, "out_of_reach": "app" });
    assert_eq!(put("bo@example.com", kept.clone()).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert!(put("ada@example.com", kept).await.unwrap().status().is_success());
    let rule: Value = s.ask(Method::GET, "media-address").await.json().await.unwrap();
    let expected = json!({
        "address": s.media, "certificates": ["ab".repeat(32)], "from_mb": 7, "types": { "film": "app" },
        "out_of_reach": "app", "set_by_deployment": ["address", "from_mb"],
    });
    assert_eq!(rule, expected);
    assert!(s.minted("downloads/vault/film/2/grant/file%3A2").await.starts_with('/'), "and it's gone by");
    let refused = put("ada@example.com", json!({ "certificates": ["abc"] })).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn with_no_media_address_nothing_is_sent_anywhere() {
    let server = Server::start(None, false).await;
    server.register(Vault::default(), None).await;
    let http = Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let item = format!("{}/api/v1/downloads/vault/film/1", server.ui);
    for path in ["file/file%3A1", "keep/file%3A1", "bundle"] {
        assert_eq!(http.get(format!("{item}/{path}")).send().await.unwrap().status(), StatusCode::OK, "{path}");
    }
    let rule: Value =
        http.get(format!("{}/api/v1/media-address", server.ui)).send().await.unwrap().json().await.unwrap();
    assert_eq!(rule["address"], Value::Null);
}
