//! A plugin and a server of different ages: one that can't do without what
//! the server lacks is refused, saying so, never half taken.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use common::Server;
use palantarr_sdk::{Field, FieldKind, Manifest, MediaType, features, runtime};
use reqwest::StatusCode;
use serde_json::{Value, json};

const NEWER: &str = "something-newer";

/// Registers what's served at `url`: the status and the answer.
async fn registered(server: &Server, url: &str) -> (StatusCode, Value) {
    let r = server.register_url(url, None).await;
    (r.status(), r.json().await.unwrap())
}

async fn live(server: &Server) -> Vec<Value> {
    reqwest::get(format!("{}/api/v1/plugins", server.ui)).await.unwrap().json().await.unwrap()
}

async fn doctor_says(server: &Server) -> Option<String> {
    let lines = common::lines(reqwest::get(format!("{}/api/v1/doctor", server.ui)).await.unwrap()).await;
    let line = lines.iter().find(|c| c["id"] == "plugin-refused:songs")?;
    assert_eq!(line["ok"], false);
    Some(line["message"].as_str().unwrap().to_owned())
}

/// A plugin of a newer contract, as this server reads it: what it doesn't
/// know (`shown_to`) is dropped, but for the name it's required by.
fn newer(requires: &[&str]) -> axum::Router {
    let manifest = json!({
        "id": "songs", "name": "Songs", "version": "2.0", "api_version": "v1", "requires": requires,
        "media_types": [{ "id": "song", "name": "Songs", "fields": [
            { "id": "plays", "label": "Plays", "kind": "number", "shown_to": "one-user" }
        ] }],
        "offers": [{ "capability": "library" }],
    });
    axum::Router::new().route("/v1/manifest", axum::routing::get(async move || axum::Json(manifest)))
}

#[tokio::test]
async fn a_plugin_needing_what_the_server_lacks_is_refused_naming_it() {
    let server = Server::start(None, false).await;
    let url = common::spawn(newer(&[features::PERSONAL, NEWER])).await;
    let (status, said) = registered(&server, &url).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!((&said["lacks"], &said["features"]), (&json!([NEWER]), &json!(features::names())));
    let why = said["error"].as_str().unwrap();
    assert!(why.contains("Songs 2.0 can't do without something-newer"), "{why}");
    assert!(live(&server).await.is_empty(), "nothing of it is shown to anyone");
    assert_eq!(doctor_says(&server).await.as_deref(), Some(why));

    // An older version of it, that needs no more than there is, is taken.
    let url = common::spawn(newer(&[features::PERSONAL])).await;
    let (status, said) = registered(&server, &url).await;
    assert_eq!((status, &said["features"]), (StatusCode::OK, &json!(features::names())));
    assert_eq!(doctor_says(&server).await, None, "and the Doctor no longer says it can't run");
}

/// Can do without what's newer: leaves it out where the server has none.
struct Adapts;

#[async_trait::async_trait]
impl runtime::Plugin for Adapts {
    fn manifest(&self) -> Manifest {
        let requires = [NEWER].into_iter().filter(|f| runtime::server_has(f)).map(str::to_owned).collect();
        Manifest { requires, ..Manifest::new("songs", "Songs", "2.0") }
    }
}

#[tokio::test]
async fn a_plugin_that_can_do_without_registers_again_without_it() {
    let server = Server::start(None, false).await;
    let served = runtime::bind().await.unwrap().serve(Adapts, &server.plugins, None);
    assert!(served.host.has(NEWER), "so, until the server says what it has");
    let taken = palantarr_sdk::testing::eventually(async || served.host.register().await.is_ok(), |ok| *ok).await;
    assert!(taken);
    assert!(!served.host.has(NEWER) && served.host.has(features::PERSONAL));
    assert_eq!(live(&server).await.len(), 1);
    served.stop();
}

/// Its author names nothing.
struct Plays;

#[async_trait::async_trait]
impl runtime::Plugin for Plays {
    fn manifest(&self) -> Manifest {
        let plays = Field { personal: true, ..Field::new("plays", "Plays", FieldKind::Number) };
        let songs = MediaType { fields: vec![plays], ..MediaType::new("song", "Songs") };
        Manifest { media_types: vec![songs], ..Manifest::new("songs", "Songs", "2.0") }
    }
}

#[tokio::test]
async fn the_sdk_names_a_personal_field_its_author_didnt() {
    let server = Server::start(None, false).await;
    assert!(server.register(Plays, None).await.status().is_success());
    assert_eq!(live(&server).await[0]["requires"], json!([features::PERSONAL]));
}
