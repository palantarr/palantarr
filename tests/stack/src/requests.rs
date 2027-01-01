//! A stack for the requests plugin's tests: requests built in, a shop
//! that takes requests, and three users.

use palantarr_sdk::testing::eventually;
use std::{collections::HashSet, sync::Mutex};

use async_trait::async_trait;
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    ImageSize, ItemRef, ItemStatus, Manifest, MediaType, OfferedCapability, RequestOutcome, RequestStatus,
    runtime::{ImageResponse, Plugin, PluginError},
    service,
};
use reqwest::Method;
use serde_json::{Value, json};

/// Takes requests for things: what it's asked for has arrived by the time
/// anyone looks.
#[derive(Default)]
pub struct Shop {
    asked: Mutex<HashSet<String>>,
}

#[async_trait]
impl Plugin for Shop {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shop".into(),
            name: "Shop".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::REQUEST)],
            ..Default::default()
        }
    }
    async fn request(&self, i: ItemRef) -> Result<RequestOutcome, PluginError> {
        if i.item_id == "bad" {
            return Err(PluginError::BadRequest("no such thing".into()));
        }
        self.asked.lock().unwrap().insert(i.item_id);
        Ok(RequestOutcome { status: RequestStatus::Approved, message: None })
    }
    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let asked = self.asked.lock().unwrap();
        Ok(items
            .into_iter()
            .filter(|i| asked.contains(&i.item_id))
            .map(|item| ItemStatus { item, status: RequestStatus::Available, ..Default::default() })
            .collect())
    }
    /// Its things' covers: it offers no `artwork`.
    async fn image(&self, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(reference.starts_with("cover/").then(|| ImageResponse::new("image/jpeg", reference.as_bytes().to_vec())))
    }
}

pub struct Ui(pub String);

impl Ui {
    pub fn call(&self, method: Method, path: &str, user: &str) -> reqwest::RequestBuilder {
        let http = palantarr_sdk::testing::client();
        http.request(method, format!("{}/api/v1/{path}", self.0)).header("X-Auth-Request-Email", user)
    }
    pub async fn get(&self, path: &str, user: &str) -> (u16, Value) {
        let r = self.call(Method::GET, path, user).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    /// The Doctor's checks, as `user` is shown them.
    pub async fn doctor_checks(&self, user: &str) -> Vec<Value> {
        let text = self.call(Method::GET, "doctor", user).send().await.unwrap().text().await.unwrap();
        palantarr_sdk::testing::doctor_checks(&text)
    }
    pub async fn post(&self, path: &str, user: &str, body: Value) -> (u16, Value) {
        let r = self.call(Method::POST, path, user).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    pub async fn ask(&self, user: &str, item: &str) -> (u16, Value) {
        let body = json!({"plugin": "shop", "media_type": "thing", "item_id": item, "title": format!("Thing {item}")});
        self.post("plugins/palantarr-requests/app/requests", user, body).await
    }
}

/// A server with requests built in.
pub async fn server() -> super::Server {
    let s = super::Server::start(None, true).await;
    s.run(Requests).await;
    s
}

/// A server with requests built in and the shop registered; ada (the first
/// to sign in) is admin, bo a user, cy a guest.
pub async fn stack() -> Ui {
    let s = server().await;
    assert!(s.register(Shop::default(), None).await.status().is_success());
    let ui = Ui(s.ui.clone());
    for who in ["ada@example.com", "bo@example.com", "cy@example.com"] {
        assert_eq!(ui.get("me", who).await.0, 200);
    }
    let to_guest = ui.call(Method::PUT, "users/cy@example.com", "ada@example.com").json(&json!({"group": "guest"}));
    assert!(to_guest.send().await.unwrap().status().is_success());
    let plugins = eventually(
        || async { ui.get("plugins", "ada@example.com").await.1 },
        |p| crate::lists(p, &["palantarr-requests"]),
    )
    .await;
    assert!(crate::lists(&plugins, &["palantarr-requests"]), "the requests plugin didn't register");
    ui
}
