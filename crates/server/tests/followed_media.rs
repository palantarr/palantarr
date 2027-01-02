//! A device and its server's media address: a film played, saved and kept
//! comes by it, held to the certificate the server told of; and what's
//! done when it can't be reached. A certificate nobody signed but itself.

#![allow(clippy::unwrap_used)]

mod common;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use axum::http::HeaderMap;
use common::{
    Server,
    followed::{FILM, Vault, file, keep, kept},
    spawn, spawn_on,
};
use palantarr_api::MediaAddressUpdate;
use palantarr_sdk::testing::{TempDir, client};
use palantarr_server::{
    api::{self, AppState},
    certificates::Trust,
    follow::{self, Follow},
    media_address::Deployed,
    offline,
    registry::Registry,
};
use palantarr_store::Store;
use reqwest::{StatusCode, header};
use rustls::ServerConfig;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::net::{TcpListener, TcpStream};

const ITEM: &str = "downloads/vault/film/1";

/// A certificate of its own signing: to serve with, and its SHA-256.
fn certificate() -> (Arc<ServerConfig>, String) {
    let made = rcgen::generate_simple_self_signed(["media.example.com".to_owned()]).unwrap();
    let print = hex::encode(Sha256::digest(made.cert.der()));
    let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
    let tls = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    (Arc::new(tls), print)
}

/// A server behind a proxy, and its media address: a port ending TLS, or
/// shut (`None`).
struct Setup {
    server: Server,
    shows: Arc<Mutex<Option<Arc<ServerConfig>>>>,
    /// The connections it has open, by the certificate they began with.
    open: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    address: String,
    /// The headers of what came by the media address.
    came: Arc<Mutex<Vec<HeaderMap>>>,
}

impl Setup {
    async fn new() -> Setup {
        let (port, plain) = (bound().await, bound().await);
        let address = format!("https://{}", port.local_addr().unwrap());
        let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false)
            .with_media_address(Deployed { address: Some(address.clone()), set: MediaAddressUpdate::default() });
        let came = Arc::<Mutex<Vec<HeaderMap>>>::default();
        let (noted, host) = (came.clone(), port.local_addr().unwrap().to_string());
        let app = api::router(state.clone()).layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                if req.headers().get(header::HOST).is_some_and(|h| h == host.as_str()) {
                    noted.lock().unwrap().push(req.headers().clone());
                }
                next.run(req)
            },
        ));
        let behind = plain.local_addr().unwrap();
        let server = Server { ui: spawn_on(plain, app).await, plugins: spawn(api::plugin_router(state)).await };
        assert!(server.register(Vault::default(), None).await.status().is_success());
        let shows = Arc::<Mutex<Option<Arc<ServerConfig>>>>::default();
        let open = Arc::<Mutex<Vec<tokio::task::JoinHandle<()>>>>::default();
        let (showing, opened) = (shows.clone(), open.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = port.accept().await {
                let Some(tls) = showing.lock().unwrap().clone() else { continue };
                let one = tokio::spawn(async move {
                    let Ok(mut theirs) = tokio_rustls::TlsAcceptor::from(tls).accept(socket).await else { return };
                    let mut ours = TcpStream::connect(behind).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut theirs, &mut ours).await;
                });
                opened.lock().unwrap().push(one);
            }
        });
        Setup { server, shows, open, address, came }
    }

    /// Shows `tls` from now: started again, whatever was open is cut.
    fn show(&self, tls: Option<&Arc<ServerConfig>>) {
        *self.shows.lock().unwrap() = tls.cloned();
        self.open.lock().unwrap().drain(..).for_each(|one| one.abort());
    }

    /// An admin keeps `rule` there.
    async fn rule(&self, rule: Value) {
        let r = client().put(format!("{}/api/v1/media-address", self.server.ui)).json(&rule).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }

    /// A device of a user's following it, signed in by a token.
    async fn device(&self, dir: &Path) -> String {
        self.device_trusting(dir, &Trust::default()).await
    }

    async fn device_trusting(&self, dir: &Path, trust: &Trust) -> String {
        let follow = Follow::new(&self.server.ui, "default")
            .trusting(trust)
            .unwrap()
            .passing_on("authorization", "Bearer theirs")
            .unwrap()
            .keeping_in(dir, offline::ART_CACHE_DEFAULT)
            .unwrap();
        let state = AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, false).following(follow);
        assert_eq!(follow::pass(&state).await.error, None);
        Server::serve(state).await.ui
    }
}

async fn bound() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

/// The film's grant on `device`: what it answers.
async fn grant(device: &str) -> reqwest::Response {
    client().post(format!("{device}/api/v1/{ITEM}/grant/file%3A1")).send().await.unwrap()
}

/// What `device` says went wrong, of an answer that needs its server.
async fn said(r: reqwest::Response) -> String {
    assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
    r.json::<Value>().await.unwrap()["error"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn what_a_device_plays_saves_and_keeps_comes_by_the_media_address_with_its_own_certificate() {
    let (s, tmp) = (Setup::new().await, TempDir::new("media-address"));
    let (tls, print) = certificate();
    s.show(Some(&tls));
    s.rule(json!({ "certificates": [print] })).await;
    let dev = s.device(tmp.path()).await;

    let minted: Value = grant(&dev).await.json().await.unwrap();
    let url = minted["url"].as_str().unwrap();
    assert!(url.starts_with("/api/v1/asset-grants/"), "the webview asks the device alone: {url}");
    let before = s.came.lock().unwrap().len();
    let played = client().get(format!("{dev}{url}")).header("range", "bytes=2-5").send().await.unwrap();
    assert!(played.status().is_success(), "{}", played.status());
    assert_eq!(s.came.lock().unwrap().last().unwrap()["range"], "bytes=2-5", "the part asked for is");
    let whole = client().get(format!("{dev}{url}")).send().await.unwrap();
    assert_eq!(whole.bytes().await.unwrap(), FILM);
    let part = client().get(format!("{dev}{url}/s1/0.ts")).send().await.unwrap();
    assert!(part.text().await.unwrap().contains("has no part s1/0.ts"), "a part is asked for there too");

    let saved = client().get(format!("{dev}/api/v1/{ITEM}/file/file%3A1")).send().await.unwrap();
    let named = saved.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().to_owned();
    assert!(named.starts_with("attachment") && named.contains("A Film.mkv"), "{named}");
    assert_eq!(saved.bytes().await.unwrap(), FILM);
    let zip = client().get(format!("{dev}/api/v1/{ITEM}/bundle")).send().await.unwrap();
    assert!(zip.bytes().await.unwrap().windows(FILM.len()).any(|w| w == FILM));
    assert_eq!(s.came.lock().unwrap().len(), before + 5);

    keep(&dev, "1").await;
    assert_eq!(file(&dev, "1").await, FILM);
    let came = s.came.lock().unwrap();
    assert!(came.len() > before + 5, "the copy kept came by it too");
    assert!(came.iter().all(|h| !h.contains_key(header::AUTHORIZATION)), "nothing of the user's login goes there");
}

/// A new one is told of before the old one goes; one that wasn't is
/// refused, saying so, until the server tells of it.
#[tokio::test]
async fn a_change_of_certificate_is_announced_or_refused_in_words() {
    let (s, tmp) = (Setup::new().await, TempDir::new("media-address-change"));
    let ((old, old_print), (new, new_print), (other, other_print)) = (certificate(), certificate(), certificate());
    s.show(Some(&old));
    s.rule(json!({ "certificates": [old_print, new_print] })).await;
    let dev = s.device(tmp.path()).await;
    for tls in [&old, &new] {
        s.show(Some(tls));
        assert!(grant(&dev).await.status().is_success());
    }
    s.show(Some(&other));
    let why = said(grant(&dev).await).await;
    for part in [s.address.as_str(), "certificate", &other_print] {
        assert!(why.contains(part), "{why}");
    }
    let why = said(client().get(format!("{dev}/api/v1/{ITEM}/file/file%3A1")).send().await.unwrap()).await;
    assert!(why.contains(&other_print), "saved, the same: {why}");
    s.rule(json!({ "certificates": [other_print] })).await;
    assert!(grant(&dev).await.status().is_success(), "told of, it's taken at once");
    // Told of none, it has to be one the device trusts.
    s.rule(json!({})).await;
    let fresh = TempDir::new("media-address-untold");
    let why = said(grant(&s.device(fresh.path()).await).await).await;
    assert!(why.contains(&s.address), "{why}");
}

/// Told of none, the address goes by what the user said of the server too.
#[tokio::test]
async fn what_the_user_trusts_of_a_server_counts_for_its_media_address() {
    let (s, tmp) = (Setup::new().await, TempDir::new("media-address-trust"));
    let (tls, print) = certificate();
    s.show(Some(&tls));
    s.rule(json!({})).await;
    let trust = Trust { certificates: [("media".to_owned(), print)].into(), ..Trust::default() };
    let dev = s.device_trusting(tmp.path(), &trust).await;
    let minted: Value = grant(&dev).await.json().await.unwrap();
    let played = client().get(format!("{dev}{}", minted["url"].as_str().unwrap())).send().await.unwrap();
    assert_eq!(played.bytes().await.unwrap(), FILM);
    assert!(!s.came.lock().unwrap().is_empty(), "by that address");
}

#[tokio::test]
async fn one_out_of_reach_is_said_or_the_apps_address_used_as_the_rule_has_it() {
    let (s, tmp) = (Setup::new().await, TempDir::new("media-address-shut"));
    let dev = s.device(tmp.path()).await;
    let saved = async || client().get(format!("{dev}/api/v1/{ITEM}/file/file%3A1")).send().await.unwrap();
    for r in [grant(&dev).await, saved().await] {
        let why = said(r).await;
        assert!(why.contains(&s.address) && why.contains("can't be reached"), "{why}");
    }

    s.rule(json!({ "out_of_reach": "app" })).await;
    let minted: Value = grant(&dev).await.json().await.unwrap();
    let played = client().get(format!("{dev}{}", minted["url"].as_str().unwrap())).send().await.unwrap();
    assert_eq!(played.bytes().await.unwrap(), FILM);
    assert_eq!(saved().await.bytes().await.unwrap(), FILM);
    keep(&dev, "1").await;
    assert_eq!(file(&dev, "1").await, FILM);
    assert!(kept(&dev, "1").await.unwrap()["kept_at"].is_string());
    assert!(s.came.lock().unwrap().is_empty());
}
