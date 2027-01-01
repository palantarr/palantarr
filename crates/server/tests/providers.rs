//! An admin orders each service's providers, best first, and switches
//! them on or off; an offer's priority is only the default order.

mod common;

use async_trait::async_trait;
use palantarr_sdk::{
    BrokerRequest, DispatchMode, Item, LibraryQuery, Manifest, MediaType, NeededCapability, OfferedCapability,
    runtime::{self, Plugin, PluginError},
    service,
};
use serde_json::{Value, json};

/// Fetches things, and keeps a library of one book named after itself.
struct Fetcher {
    id: &'static str,
    priority: i32,
}

#[async_trait]
impl Plugin for Fetcher {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.id.into(),
            name: self.id.into(),
            version: "0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![
                OfferedCapability::new("thing.fetch").priority(self.priority),
                OfferedCapability::new(service::LIBRARY),
            ],
            ..Default::default()
        }
    }
    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        Ok(json!(self.id))
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![Item { id: "1".into(), media_type: "book".into(), title: self.id.into(), ..Default::default() }])
    }
}

/// Wants one thing fetched.
struct Asker;

#[async_trait]
impl Plugin for Asker {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "asker".into(),
            name: "Asker".into(),
            version: "0".into(),
            needs: vec![NeededCapability::new("thing.fetch").mode(DispatchMode::One)],
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn an_admins_order_and_switches_decide_who_answers() {
    let s = common::Server::start(None, false).await;
    let asker = runtime::bind().await.unwrap().serve(Asker, &s.plugins, None);
    asker.host.register().await.unwrap();
    s.approve("asker", "thing.fetch").await;
    for (id, priority) in [("slow", 5), ("quick", 1)] {
        assert!(s.register(Fetcher { id, priority }, None).await.status().is_success());
    }
    let http = reqwest::Client::new();
    let who = || async {
        let got = asker.host.call_capability(&BrokerRequest::new("thing.fetch")).await.unwrap();
        got.answers.first().map(|a| a.plugin.clone())
    };
    let order = || async {
        let v: Value =
            http.get(format!("{}/api/v1/providers/thing.fetch", s.ui)).send().await.unwrap().json().await.unwrap();
        v.as_array()
            .unwrap()
            .iter()
            .map(|p| (p["plugin"].as_str().unwrap().to_owned(), p["enabled"] == true))
            .collect::<Vec<_>>()
    };
    let set = |prefs: Value| {
        let http = http.clone();
        let url = format!("{}/api/v1/providers/thing.fetch", s.ui);
        async move { assert!(http.put(url).json(&prefs).send().await.unwrap().status().is_success()) }
    };
    let library = || async {
        let v: Value = http.get(format!("{}/api/v1/library/page", s.ui)).send().await.unwrap().json().await.unwrap();
        v["rows"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };

    // By default, the offers' own priority.
    assert_eq!(who().await.as_deref(), Some("quick"));
    assert_eq!(order().await, [("quick".into(), true), ("slow".into(), true)]);

    // An admin puts slow first.
    set(json!([{ "plugin": "slow", "enabled": true }])).await;
    assert_eq!(who().await.as_deref(), Some("slow"));
    assert_eq!(order().await, [("slow".into(), true), ("quick".into(), true)]);

    // Switched off, it's never asked.
    set(json!([{ "plugin": "slow", "enabled": false }])).await;
    assert_eq!(who().await.as_deref(), Some("quick"));
    assert_eq!(order().await, [("slow".into(), false), ("quick".into(), true)]);

    // The core's own pages too.
    assert_eq!(library().await, ["quick", "slow"]);
    http.put(format!("{}/api/v1/providers/library", s.ui))
        .json(&json!([{ "plugin": "quick", "enabled": false }]))
        .send()
        .await
        .unwrap();
    assert_eq!(library().await, ["slow"]);
    asker.stop();
}

#[tokio::test]
async fn an_order_names_a_service_and_plugins_by_their_ids_or_is_refused() {
    let s = common::Server::start(None, false).await;
    let http = reqwest::Client::new();
    let put = |service: &str, prefs: Value| {
        let req = http.put(format!("{}/api/v1/providers/{service}", s.ui)).json(&prefs);
        async move { req.send().await.unwrap().status().as_u16() }
    };
    let one = |plugin: &str| json!([{ "plugin": plugin, "enabled": true }]);
    assert_eq!(put("thing.fetch", one("quick")).await, 200);
    assert_eq!(put("Thing%20Fetch", one("quick")).await, 400, "not a capability's name");
    assert_eq!(put("thing.fetch", one("Quick One")).await, 400, "not a plugin's id");
    assert_eq!(put("thing.fetch", one("../quick")).await, 400);
    assert_eq!(put("thing.fetch", one(" ")).await, 400);
}
