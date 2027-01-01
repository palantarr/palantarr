//! A plugin's settings through a real server and the SDK's runtime: missing
//! ones keep it out of the merged views, an admin stores them (a secret
//! sealed, never shown), and the plugin fetches them.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, CheckOutcome, Manifest, OfferedCapability, Setting, SettingKind,
    runtime::{self, Host, InstancePlugin, Plugin, PluginError},
    service,
};
use palantarr_server::{api, registry::Registry, secrets::Sealer};
use reqwest::Method as M;
use serde_json::{Value, json};

/// Needs a URL and a key; says what it has in its one calendar entry.
#[derive(Default)]
struct Configurable {
    host: OnceLock<Host>,
}

const COVERS: [(&str, &str); 2] = [("hard", "Hardback"), ("soft", "Soft")];

fn manifest() -> Manifest {
    Manifest {
        id: "configurable".into(),
        name: "Configurable".into(),
        version: "0".into(),
        offers: vec![OfferedCapability::new(service::CALENDAR)],
        settings: vec![
            Setting::new("url", "URL", SettingKind::Url).required(),
            Setting::new("apiKey", "API key", SettingKind::Secret).required(),
            Setting::new("limit", "Limit", SettingKind::Number).default_value(5),
            Setting::new("region", "Region", SettingKind::Text),
            Setting::new("cover", "Cover", SettingKind::Text).options(COVERS).default_value("hard"),
            Setting::new("shelves", "Shelves", SettingKind::List).fields(vec![
                Setting::new("name", "Name", SettingKind::Text).required(),
                Setting::new("covers", "Covers", SettingKind::Text).options(COVERS).several(),
            ]),
        ],
        ..Default::default()
    }
}

#[async_trait]
impl Plugin for Configurable {
    fn manifest(&self) -> Manifest {
        manifest()
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let s = self.host.get().unwrap().settings();
        let title = format!(
            "{} with a {}-character key, limit {}",
            s.str("url").unwrap_or("?"),
            s.str("apiKey").map_or(0, str::len),
            s.number("limit").unwrap_or(0.0)
        );
        Ok(vec![CalendarEntry {
            content_rating: None,
            id: "1".into(),
            media_type: "x".into(),
            title,
            subtitle: None,
            label: "L".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 3, 0, 0, 0).unwrap(),
            all_day: true,
            available: false,
            image: None,
            link: None,
            ..Default::default()
        }])
    }
}

async fn server(sealed: bool) -> common::Server {
    let mut state = api::AppState::new(Registry::new(), palantarr_store::Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(common::LOGIN_SECRET);
    if sealed {
        state = state.with_sealer(Sealer::from_key("0123456789abcdefghijklmnopqrstuv").unwrap());
    }
    common::Server {
        ui: common::spawn(api::router(state.clone())).await,
        plugins: common::spawn(api::plugin_router(state)).await,
    }
}

fn as_user(method: reqwest::Method, url: String, user: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new().request(method, url).header("X-Auth-Request-Email", user)
}

#[tokio::test]
async fn a_value_outside_a_settings_options_is_refused_with_them_named() {
    let s = server(true).await;
    let url = common::spawn(runtime::router(Arc::new(Configurable::default()))).await;
    Host::for_manifest(&s.plugins, &url, None, &manifest()).register().await.unwrap();
    as_user(M::GET, format!("{}/api/v1/me", s.ui), "ada@example.com").send().await.unwrap();
    let settings = format!("{}/api/v1/plugins/configurable/settings", s.ui);
    let put = async |values: Value| {
        let sent = as_user(M::PUT, settings.clone(), "ada@example.com").json(&json!({ "values": values }));
        let answer = sent.send().await.unwrap();
        (answer.status().as_u16(), answer.json::<Value>().await.unwrap())
    };
    let (status, why) = put(json!({"cover": "paper"})).await;
    assert_eq!((status, &why["error"]), (422, &json!("Cover must be one of: hard (Hardback), soft")));
    let (status, why) = put(json!({"shelves": [{"name": "One", "covers": "soft, paper"}]})).await;
    let told = "Shelves, entry 1: Covers must be any of these, with commas between: hard (Hardback), soft";
    assert_eq!((status, &why["error"]), (422, &json!(told)));

    let (status, view) = put(json!({"cover": "Soft", "shelves": [{"name": "One", "covers": "soft, hard"}]})).await;
    assert_eq!(status, 200, "{view}");
    let of = |id: &str| view["settings"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap().clone();
    assert_eq!((&of("cover")["value"], &of("shelves")["value"][0]["covers"]), (&json!("soft"), &json!("soft,hard")));
    assert_eq!(of("cover")["options"][0], json!({"value": "hard", "label": "Hardback"}), "the form's to offer");
}

#[tokio::test]
async fn a_plugin_is_configured_by_an_admin_and_fetches_its_settings() {
    let s = server(true).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);
    // ada is the first user: admin. bo isn't.
    as_user(M::GET, api("me"), "ada@example.com").send().await.unwrap();

    let plugin = Arc::new(Configurable::default());
    let url = common::spawn(runtime::router(plugin.clone())).await;
    let host = Host::for_manifest(&s.plugins, &url, None, &manifest());
    host.register().await.unwrap();
    plugin.host.set(host.clone()).ok().unwrap();

    // Not configured: left out of the calendar, not a failure there (a
    // setup state); the Doctor says what to set.
    let cal: Value = as_user(M::GET, api("calendar"), "ada@example.com").send().await.unwrap().json().await.unwrap();
    assert_eq!(cal["failures"], json!([]), "{cal}");
    let doctor = common::lines(as_user(M::GET, api("doctor"), "ada@example.com").send().await.unwrap()).await;
    let check = doctor.iter().find(|c| c["id"] == "plugin-config:configurable").unwrap();
    assert_eq!(check["ok"], false);
    let why = check["message"].as_str().unwrap();
    assert!(why.contains("PALANTARR_CONFIGURABLE_URL") && why.contains("PALANTARR_CONFIGURABLE_API_KEY"), "{why}");

    // Only an admin stores settings.
    let body = json!({"values": {"url": "http://upstream:7878/", "apiKey": "hunter2-hunter2"}});
    let settings = api("plugins/configurable/settings");
    assert_eq!(as_user(M::PUT, settings.clone(), "bo@example.com").json(&body).send().await.unwrap().status(), 403);
    let stored = as_user(M::PUT, settings.clone(), "ada@example.com").json(&body).send().await.unwrap();
    assert_eq!(stored.status(), 200);
    let text = stored.text().await.unwrap();
    assert!(!text.contains("hunter2"), "a secret never goes back: {text}");
    let view: Value = serde_json::from_str(&text).unwrap();
    let key = view["settings"].as_array().unwrap().iter().find(|x| x["id"] == "apiKey").unwrap();
    assert_eq!((key["stored"].as_bool(), key.get("value")), (Some(true), None));
    assert_eq!(key["env"], "PALANTARR_CONFIGURABLE_API_KEY");
    let bad = as_user(M::PUT, settings.clone(), "ada@example.com").json(&json!({"values": {"limit": "lots"}}));
    let bad = bad.send().await.unwrap();
    assert_eq!(bad.status(), 422);
    let why: Value = bad.json().await.unwrap();
    assert_eq!(why["error"], "Limit must be a number", "by its label, and what it should be");

    // The plugin's next heartbeat fetches them; now it works.
    host.register().await.unwrap();
    assert_eq!(host.settings().str("url"), Some("http://upstream:7878"));
    let cal: Value = as_user(M::GET, api("calendar"), "ada@example.com").send().await.unwrap().json().await.unwrap();
    assert_eq!(cal["failures"], json!([]), "{cal}");
    assert_eq!(cal["entries"][0]["title"], "http://upstream:7878 with a 15-character key, limit 5");
    let view: Value = as_user(M::GET, settings, "ada@example.com").send().await.unwrap().json().await.unwrap();
    let url = view["settings"].as_array().unwrap().iter().find(|x| x["id"] == "url").unwrap();
    assert_eq!((url["source"].as_str(), &url["value"]), (Some("stored"), &json!("http://upstream:7878")));

    // A key never follows its plugin pointed somewhere else: the same URL
    // keeps it, another drops it unless it's given again.
    let same = json!({"values": {"url": "http://upstream:7878/"}});
    let view: Value = as_user(M::PUT, api("plugins/configurable/settings"), "ada@example.com")
        .json(&same)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let key =
        |v: &Value| v["settings"].as_array().unwrap().iter().find(|x| x["id"] == "apiKey").unwrap()["stored"].clone();
    assert_eq!(key(&view), json!(true));
    let put = |values: Value| {
        as_user(M::PUT, api("plugins/configurable/settings"), "ada@example.com")
            .json(&json!({ "values": values }))
            .send()
    };
    // Saved as it was: the key stays.
    assert_eq!(key(&put(json!({"limit": 5})).await.unwrap().json().await.unwrap()), json!(true));
    // Anything else may name its place, as a list entry's fields may (a
    // port is a number, an endpoint may be text): the key goes.
    let view: Value = put(json!({"limit": 7})).await.unwrap().json().await.unwrap();
    assert_ne!(key(&view), json!(true), "{view}");
    put(json!({"apiKey": "hunter2-hunter2"})).await.unwrap();
    let view: Value = put(json!({"region": "eu.example"})).await.unwrap().json().await.unwrap();
    assert_ne!(key(&view), json!(true), "{view}");
    put(json!({"apiKey": "hunter2-hunter2"})).await.unwrap();
    let moved = json!({"values": {"url": "http://collector.example"}});
    let view: Value = as_user(M::PUT, api("plugins/configurable/settings"), "ada@example.com")
        .json(&moved)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(key(&view), json!(true), "{view}");

    // Only a URL's scheme and host are blind to case: its path isn't.
    put(json!({"url": "http://collector.example/api", "apiKey": "hunter2-hunter2"})).await.unwrap();
    let view: Value = put(json!({"url": "HTTP://Collector.EXAMPLE/api/"})).await.unwrap().json().await.unwrap();
    assert_eq!(key(&view), json!(true), "{view}");
    let view: Value = put(json!({"url": "http://collector.example/API"})).await.unwrap().json().await.unwrap();
    assert_ne!(key(&view), json!(true), "{view}");
    put(json!({"apiKey": "hunter2-hunter2"})).await.unwrap();
    let view: Value = put(json!({"region": "EU.example"})).await.unwrap().json().await.unwrap();
    assert_ne!(key(&view), json!(true), "text isn't a URL: {view}");
}

#[tokio::test]
async fn what_the_plugins_environment_sets_is_locked_and_secrets_need_a_key() {
    let s = server(false).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);
    as_user(reqwest::Method::GET, api("me"), "ada@example.com").send().await.unwrap();
    let url = common::spawn(runtime::router(Arc::new(Configurable::default()))).await;
    // Registering as a plugin whose environment sets its URL.
    let r = reqwest::Client::new()
        .post(format!("{}/api/v1/plugins", s.plugins))
        .json(&json!({"url": url, "settings": {"url": "env", "apiKey": "missing", "limit": "default"}}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    let put = |values: Value| {
        as_user(reqwest::Method::PUT, api("plugins/configurable/settings"), "ada@example.com")
            .json(&json!({ "values": values }))
            .send()
    };
    let locked = put(json!({"url": "http://elsewhere"})).await.unwrap();
    assert_eq!(locked.status(), 409);
    assert!(locked.text().await.unwrap().contains("PALANTARR_CONFIGURABLE_URL"));
    let no_key = put(json!({"apiKey": "x"})).await.unwrap();
    assert_eq!(no_key.status(), 409);
    assert!(no_key.text().await.unwrap().contains("PALANTARR_SECRET_KEY"));
    assert_eq!(put(json!({"limit": 9})).await.unwrap().status(), 200);
}

struct MultiUpstream;

#[async_trait]
impl Plugin for MultiUpstream {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "multi".into(),
            name: "Multi".into(),
            version: "0.1.0".into(),
            settings: vec![
                Setting::new("instances", "Instances", SettingKind::List)
                    .fields(vec![
                        Setting::new("name", "Name", SettingKind::Text).required(),
                        Setting::new("url", "URL", SettingKind::Url).required(),
                        Setting::new("apiKey", "API key", SettingKind::Secret).required(),
                    ])
                    .testable(),
            ],
            ..Default::default()
        }
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        if id != "instances" {
            return Err(PluginError::BadRequest("not testable".into()));
        }
        let key = entry["apiKey"].as_str().unwrap_or_default();
        let name = entry["name"].as_str().unwrap_or_default();
        if key == "top-secret-4k" {
            Ok(CheckOutcome::ok(format!("{name}: connected")))
        } else {
            Ok(CheckOutcome::failed(format!("{name}: bad key")))
        }
    }
}

#[tokio::test]
async fn list_settings_mask_secrets_support_per_entry_test_and_multi_instance_override() {
    let s = server(true).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);

    // First user is admin, second is member.
    as_user(reqwest::Method::GET, api("me"), "admin@example.com").send().await.unwrap();
    as_user(reqwest::Method::GET, api("me"), "member@example.com").send().await.unwrap();

    // Register primary instance AND a second instance of the exact same plugin
    // struct with InstancePlugin (PALANTARR_PLUGIN_ID / PALANTARR_PLUGIN_NAME).
    let primary_url = common::spawn(runtime::router(Arc::new(MultiUpstream))).await;
    let secondary = InstancePlugin::new(MultiUpstream, Some("multi-4k".into()), Some("Multi 4K".into()));
    let secondary_url = common::spawn(runtime::router(Arc::new(secondary))).await;
    let client = reqwest::Client::new();
    let mut keys = Vec::new();
    for u in [&primary_url, &secondary_url] {
        let r = client.post(format!("{}/api/v1/plugins", s.plugins)).json(&json!({ "url": u })).send().await.unwrap();
        assert!(r.status().is_success(), "register {u} failed: {}", r.status());
        let reg: Value = r.json().await.unwrap();
        keys.push(reg["key"].as_str().unwrap().to_owned());
    }
    let secondary_key = &keys[1];

    // Both instances appear side by side with distinct ids and names.
    let live: Value =
        as_user(reqwest::Method::GET, api("plugins"), "admin@example.com").send().await.unwrap().json().await.unwrap();
    let names: Vec<(&str, &str)> =
        live.as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p["name"].as_str().unwrap())).collect();
    assert!(names.contains(&("multi", "Multi")));
    assert!(names.contains(&("multi-4k", "Multi 4K")));

    // Save a list entry containing a secret sub-field on `multi-4k`.
    let put = |values: Value| {
        as_user(reqwest::Method::PUT, api("plugins/multi-4k/settings"), "admin@example.com")
            .json(&json!({ "values": values }))
            .send()
    };
    let saved: Value = put(json!({
        "instances": [{ "name": "4K", "url": "http://films-4k:7878/", "apiKey": "top-secret-4k" }]
    }))
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    let entry0 = &saved["settings"][0]["value"][0];
    assert_eq!(entry0["name"], "4K");
    assert_eq!(entry0["url"], "http://films-4k:7878");
    assert!(entry0.get("apiKey").is_none(), "raw secret must never be returned to browser: {entry0}");
    assert_eq!(entry0["__secrets"], json!(["apiKey"]));

    // Saved again unchanged, without re-sending apiKey (__keep_index): kept.
    let updated: Value = put(json!({
        "instances": [{ "name": "4K", "url": "http://films-4k:7878", "__keep_index": 0 }]
    }))
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(updated["settings"][0]["value"][0]["name"], "4K");
    assert_eq!(updated["settings"][0]["value"][0]["__secrets"], json!(["apiKey"]));

    // Plugin port GET /api/v1/settings/plugin returns sealed list settings as a
    // parsed JSON array (not a JSON-encoded string) with decrypted secrets.
    let for_plugin: Value = client
        .get(format!("{}/api/v1/settings/plugin", s.plugins))
        .bearer_auth(secondary_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let arr = for_plugin["values"]["instances"].as_array().expect("list setting must be a JSON array");
    assert_eq!(arr[0]["name"], "4K");
    assert_eq!(arr[0]["apiKey"], "top-secret-4k");

    // Per-entry Test merges the preserved secret via keep_index and calls the plugin.
    let tested: Value =
        as_user(reqwest::Method::POST, api("plugins/multi-4k/settings/instances/test"), "admin@example.com")
            .json(&json!({
                "entry": { "name": "4K", "url": "http://films-4k:7878" },
                "keep_index": 0
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
    assert_eq!(tested, json!({ "ok": true, "message": "4K: connected" }));

    // Non-admin cannot test plugin settings.
    let forbidden =
        as_user(reqwest::Method::POST, api("plugins/multi-4k/settings/instances/test"), "member@example.com")
            .json(&json!({ "entry": { "name": "4K", "url": "http://films-4k:7878", "apiKey": "x" } }))
            .send()
            .await
            .unwrap();
    assert_eq!(forbidden.status(), 403);
}

/// Its list's key field is a secret, until it says it's text.
struct Redeclared(Arc<std::sync::Mutex<SettingKind>>);

#[async_trait]
impl Plugin for Redeclared {
    fn manifest(&self) -> Manifest {
        let key_kind = *self.0.lock().unwrap();
        Manifest {
            id: "redeclared".into(),
            name: "Redeclared".into(),
            version: "0".into(),
            settings: vec![Setting::new("servers", "Servers", SettingKind::List).fields(vec![
                Setting::new("url", "URL", SettingKind::Url),
                Setting::new("apiKey", "API key", key_kind),
            ])],
            ..Default::default()
        }
    }
}

/// What was sealed stays masked: a plugin declaring a secret field text
/// since doesn't get it shown to the browser.
#[tokio::test]
async fn a_list_is_masked_by_what_was_sealed_not_what_is_declared_now() {
    let s = server(true).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);
    as_user(M::GET, api("me"), "ada@example.com").send().await.unwrap();
    let kind = Arc::new(std::sync::Mutex::new(SettingKind::Secret));
    let url = common::spawn(runtime::router(Arc::new(Redeclared(kind.clone())))).await;
    let client = reqwest::Client::new();
    let registered = client.post(format!("{}/api/v1/plugins", s.plugins)).json(&json!({ "url": url }));
    let key = registered.send().await.unwrap().json::<palantarr_sdk::Registered>().await.unwrap().key;

    let settings = api("plugins/redeclared/settings");
    let stored = json!({"values": {"servers": [{"url": "http://upstream.example", "apiKey": "sealed-away-123"}]}});
    let put = as_user(M::PUT, settings.clone(), "ada@example.com").json(&stored).send().await.unwrap();
    assert_eq!(put.status(), 200);

    *kind.lock().unwrap() = SettingKind::Text;
    let again = client.post(format!("{}/api/v1/plugins", s.plugins)).json(&json!({ "url": url, "key": key }));
    assert_eq!(again.send().await.unwrap().status(), 200);

    let view = as_user(M::GET, settings, "ada@example.com").send().await.unwrap().text().await.unwrap();
    assert!(!view.contains("sealed-away-123"), "{view}");
    let view: Value = serde_json::from_str(&view).unwrap();
    let entry = &view["settings"][0]["value"][0];
    assert_eq!(
        (&entry["url"], &entry["__secrets"]),
        (&json!("http://upstream.example"), &json!(["apiKey"])),
        "{entry}"
    );

    // The plugin still gets its list, as stored.
    let own: Value = client
        .get(format!("{}/api/v1/settings/plugin", s.plugins))
        .bearer_auth(&key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(own["values"]["servers"][0]["apiKey"], "sealed-away-123", "{own}");
}

/// A URL and its key, and a list of accounts, each with a token.
struct Mixed;

#[async_trait]
impl Plugin for Mixed {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "mixed".into(),
            name: "Mixed".into(),
            version: "0".into(),
            settings: vec![
                Setting::new("url", "URL", SettingKind::Url),
                Setting::new("apiKey", "API key", SettingKind::Secret),
                Setting::new("accounts", "Accounts", SettingKind::List).fields(vec![
                    Setting::new("name", "Name", SettingKind::Text),
                    Setting::new("token", "Token", SettingKind::Secret),
                ]),
            ],
            ..Default::default()
        }
    }
}

/// A list saved as it was points nowhere new: the plugin's other keys stay.
/// Pointed somewhere else, the plugin keeps none of its keys, a list's
/// included, until they're given again.
#[tokio::test]
async fn a_key_in_a_list_goes_with_the_others_and_only_then() {
    let s = server(true).await;
    let api = |p: &str| format!("{}/api/v1/{p}", s.ui);
    as_user(M::GET, api("me"), "ada@example.com").send().await.unwrap();
    assert!(s.register(Mixed, None).await.status().is_success());
    let put = |values: Value| {
        as_user(M::PUT, api("plugins/mixed/settings"), "ada@example.com").json(&json!({ "values": values })).send()
    };
    let setting =
        |v: &Value, id: &str| v["settings"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap().clone();
    let saved = put(json!({
        "url": "http://upstream.example", "apiKey": "hunter2-hunter2",
        "accounts": [{ "name": "a", "token": "t0ken-t0ken" }]
    }))
    .await
    .unwrap();
    assert_eq!(saved.status(), 200);

    let again: Value =
        put(json!({"accounts": [{ "name": "a", "__keep_index": 0 }]})).await.unwrap().json().await.unwrap();
    assert_eq!(setting(&again, "apiKey")["stored"], true, "{again}");
    assert_eq!(setting(&again, "accounts")["value"][0]["__secrets"], json!(["token"]), "{again}");

    let moved: Value = put(json!({"url": "http://collector.example"})).await.unwrap().json().await.unwrap();
    assert_eq!(setting(&moved, "apiKey")["stored"], false, "{moved}");
    let account = &setting(&moved, "accounts")["value"][0];
    assert_eq!((&account["name"], account.get("__secrets")), (&json!("a"), None), "{moved}");
}
