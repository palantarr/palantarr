//! palantarr-plugin-metube-integration: connects palantarr to MeTube (yt-dlp
//! WebUI) for a MeTube download screen (paste a URL, pick quality/format, view
//! active queue and completed files), a Home queue counter, and health check;
//! and brokered `download.submit` (tagged `media-page`): MeTube's own add.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::integration::{Brokered, Configured, Datasets, Integration, Views};
use palantarr_sdk::{
    AppRequest, CheckOutcome, Dataset, DatasetRows, Doc, DownloadSubmitRequest, Field, FieldKind, Fill, FillContext,
    FillData, Manifest, OfferedCapability, PluginCheck, PluginReport, Section, Setting, SettingKind, Tone, Ui, View,
    http,
    plugin::text,
    runtime::{self, PluginError, UiFile},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolygon points='5 3 19 12 5 21 5 3'/%3E%3C/svg%3E";

#[derive(Default)]
pub struct MeTube {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "MeTube URL", SettingKind::Url)
            .example("http://metube:8081")
            .required()
            .describe("MeTube as the plugin reaches it, e.g. http://metube:8081"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://metube.example")
            .describe("MeTube as your browser reaches it"),
    ]
}

/// Resolved settings.
pub struct Config {
    url: String,
    public_url: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let url = s.need_url("url")?.to_owned();
        Ok(Config { url, public_url: s.url("publicUrl").map(str::to_owned) })
    }
}

/// Accepts MeTube's `/history` sections as either a JSON array (current MeTube)
/// or an id-keyed JSON object map (older MeTube), normalizing to a map keyed by id/url.
fn deserialize_items<'de, D>(deserializer: D) -> Result<BTreeMap<String, Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    let mut map = BTreeMap::new();
    match val {
        Value::Object(obj) => {
            for (k, v) in obj {
                map.insert(k, v);
            }
        }
        Value::Array(arr) => {
            for (idx, item) in arr.into_iter().enumerate() {
                let key = item
                    .get("id")
                    .or_else(|| item.get("url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| idx.to_string());
                map.insert(key, item);
            }
        }
        _ => {}
    }
    Ok(map)
}

#[derive(Default, Deserialize, Serialize)]
struct History {
    #[serde(default, deserialize_with = "deserialize_items")]
    queue: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "deserialize_items")]
    done: BTreeMap<String, Value>,
}

impl MeTube {
    async fn history(&self, c: &Config) -> Result<History, PluginError> {
        self.http
            .get(format!("{}/history", c.url))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected history response: {e}")))
    }

    /// Adds `url`, a page's http(s) URL, to MeTube's queue (its
    /// `POST /add`), at `quality` in `format`, started unless `paused`;
    /// the URL it took, or why not if MeTube refused it.
    async fn add(
        &self,
        c: &Config,
        url: &str,
        quality: &str,
        format: &str,
        paused: bool,
    ) -> Result<String, PluginError> {
        let url = url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(PluginError::BadRequest(format!("not a page's http(s) URL: {url:?}")));
        }
        let mut asked = json!({ "url": url, "quality": quality, "format": format });
        if paused {
            asked["auto_start"] = json!(false);
        }
        let answer: Value = self
            .http
            .post(format!("{}/add", c.url))
            .json(&asked)
            .map_err(PluginError::upstream)?
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(PluginError::upstream)?
            .json()
            .unwrap_or_default();
        if answer["status"] == "error" {
            let why = answer["msg"].as_str().unwrap_or("no reason given");
            return Err(PluginError::Upstream(format!("MeTube refused {url}: {why}")));
        }
        Ok(url.to_owned())
    }

    /// Brokered `download.submit`: a media site's page added to MeTube's
    /// queue, at its best quality.
    async fn submit(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: DownloadSubmitRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("invalid download.submit body: {e}")))?;
        let url = self.add(c, &req.url, "best", "any", req.paused).await?;
        Ok(json!({ "ok": true, "protocol": palantarr_sdk::protocol::MEDIA_PAGE, "source": url, "paused": req.paused }))
    }
}

impl Configured for MeTube {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for MeTube {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Tools, palantarr_sdk::uses::Use::Downloader],
            id: "metube-integration".into(),
            name: "MeTube".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: "metube".into(),
                label: "MeTube".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: 36,
                ui: Ui { module: "metube.js".into(), element: "palantarr-metube".into() },
                needs: Some("browse".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            fills: vec![Fill::stat("queue", "MeTube", 36)],
            settings: settings(),
            offers: vec![OfferedCapability::new(service::DOWNLOAD_SUBMIT).tag(palantarr_sdk::protocol::MEDIA_PAGE)],
            checks: vec![PluginCheck { id: "upstream".into(), label: "MeTube reachable".into() }],
            datasets: vec![Dataset {
                id: "downloads".into(),
                label: "MeTube downloads".into(),
                description: Some("Queued and completed MeTube downloads with format, quality and progress.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::status(),
                    Field::new("format", "Format", FieldKind::Enum),
                    Field::new("quality", "Quality", FieldKind::Enum),
                    Field::new("percent", "Progress %", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "metube-by-status".into(),
                name: "MeTube downloads by status".into(),
                description: Some("Queued vs completed downloads in MeTube.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Downloads",
                        "source": "dataset:metube-integration:downloads",
                        "metric": { "kind": "count" },
                        "group_by": "status",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("MeTube", "Download video or audio from YouTube and other supported sites."),
                Doc::administering("MeTube", "MeTube connection settings and download screen."),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "metube.js").then(|| UiFile::module(include_str!("../ui/metube.js")))
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        match http::probe(self.http.get(format!("{}/history", c.url)), "MeTube", None).await {
            Err(failed) => failed,
            Ok(_) => CheckOutcome::ok("MeTube reachable"),
        }
    }
}

#[async_trait]
impl Views for MeTube {
    async fn fill(&self, c: &Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "queue" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let h = self.history(c).await?;
        Ok(FillData::Stat {
            value: h.queue.len().to_string(),
            caption: Some(format!("{} queued · {} completed", h.queue.len(), h.done.len())),
            tone: Some(Tone::Ok),
            link: Some("#view?plugin=metube-integration&id=metube".into()),
        })
    }

    async fn app(&self, c: &Config, r: AppRequest) -> Result<Value, PluginError> {
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "history") => {
                let h = self.history(c).await?;
                Ok(json!({ "queue": h.queue, "done": h.done, "public_url": c.public_url }))
            }
            ("POST", "add") => {
                let body = r.body.ok_or_else(|| PluginError::BadRequest("JSON body required".into()))?;
                let url = text(&body, "url").ok_or_else(|| PluginError::BadRequest("url required".into()))?;
                let quality = body.get("quality").and_then(Value::as_str).unwrap_or("best");
                let format = body.get("format").and_then(Value::as_str).unwrap_or("any");
                self.add(c, url, quality, format, false).await?;
                Ok(json!({ "ok": true }))
            }
            ("POST", "delete") => {
                let body = r.body.ok_or_else(|| PluginError::BadRequest("JSON body required".into()))?;
                let id = body
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| PluginError::BadRequest("id required".into()))?;
                let where_from = body.get("where").and_then(Value::as_str).unwrap_or("done");
                self.http
                    .post(format!("{}/delete", c.url))
                    .json(&json!({ "ids": [id], "where": where_from }))
                    .map_err(PluginError::upstream)?
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .map_err(PluginError::upstream)?;
                Ok(json!({ "ok": true }))
            }
            _ => Err(PluginError::BadRequest(format!("no route {} {}", r.method, r.path))),
        }
    }
}

#[async_trait]
impl Datasets for MeTube {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "downloads" {
            return Err(PluginError::Unsupported);
        }
        let h = self.history(c).await?;
        let mut rows = Vec::new();
        for (status, items) in [("queued", h.queue), ("completed", h.done)] {
            for (key, item) in items {
                let title = item.get("title").and_then(Value::as_str).unwrap_or(&key);
                let format = item.get("format").and_then(Value::as_str).unwrap_or("any");
                let quality = item.get("quality").and_then(Value::as_str).unwrap_or("best");
                let percent = item.get("percent").and_then(Value::as_f64).unwrap_or(if status == "completed" {
                    100.0
                } else {
                    0.0
                });
                rows.push(BTreeMap::from([
                    ("title".into(), json!(title)),
                    ("status".into(), json!(status)),
                    ("format".into(), json!(format)),
                    ("quality".into(), json!(quality)),
                    ("percent".into(), json!(palantarr_sdk::rounded(percent, 1))),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Brokered for MeTube {
    async fn capability(&self, c: &Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DOWNLOAD_SUBMIT => self.submit(c, payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }
}

palantarr_sdk::lacks!(MeTube: Requests, Artwork, Assets, Watching, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<MeTube>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn parses_both_array_and_map_history_formats() {
        let arr: History = serde_json::from_str(
            r#"{"done":[{"id":"d1","title":"Done 1","status":"finished"}],"queue":[{"url":"https://youtu.be/x","title":"Clip"}]}"#,
        )
        .unwrap();
        assert_eq!(arr.done.len(), 1);
        assert_eq!(arr.done["d1"]["title"], "Done 1");
        assert_eq!(arr.queue.len(), 1);
        assert_eq!(arr.queue["https://youtu.be/x"]["title"], "Clip");

        let obj: History = serde_json::from_str(r#"{"done":{"k1":{"title":"Old"}},"queue":{}}"#).unwrap();
        assert_eq!(obj.done["k1"]["title"], "Old");
    }

    #[test]
    fn manifest_ui_and_docs_are_valid() {
        let p = MeTube::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.ui_file("metube.js").is_some());
        assert!(p.ui_file("nope.js").is_none());
        assert!(p.doc_file("operating.md").is_some());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("nope.md").is_none());
    }

    #[tokio::test]
    async fn a_brokered_download_is_added_to_metube() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| match asked.json()["url"].as_str() {
            Some("https://video.example/refused") => {
                Answer::text("application/json", r#"{"status":"error","msg":"unsupported URL"}"#)
            }
            _ => Answer::text("application/json", r#"{"status":"ok"}"#),
        })
        .await;
        let plugin = MeTube::default();
        let cfg = Config { url: up.url().to_owned(), public_url: None };
        let submit = |url: &str, paused: bool| {
            let asked = palantarr_sdk::DownloadSubmitRequest {
                url: url.into(),
                name: Some("A clip".into()),
                paused,
                ..Default::default()
            };
            plugin.capability(&cfg, "download.submit", json!(asked))
        };

        let added = submit("https://video.example/watch?v=1", false).await.unwrap();
        assert_eq!(added["protocol"], palantarr_sdk::protocol::MEDIA_PAGE);
        assert_eq!(added["source"], "https://video.example/watch?v=1");
        submit("https://video.example/watch?v=2", true).await.unwrap();
        let asked: Vec<Value> = up.asked().iter().map(|a| a.json()).collect();
        assert!(up.asked().iter().all(|a| a.is("POST", "/add")));
        assert_eq!(asked[0], json!({ "url": "https://video.example/watch?v=1", "quality": "best", "format": "any" }));
        assert_eq!(asked[1]["auto_start"], false, "added paused: {}", asked[1]);

        let refused = submit("https://video.example/refused", false).await.unwrap_err().to_string();
        assert!(refused.contains("unsupported URL"), "{refused}");
        for bad in ["", "ftp://video.example/x", "-o x"] {
            assert!(matches!(submit(bad, false).await, Err(PluginError::BadRequest(_))), "{bad:?}");
        }
        let offer = plugin.manifest().offers.into_iter().find(|o| o.capability == "download.submit").unwrap();
        assert_eq!(offer.tags, [palantarr_sdk::protocol::MEDIA_PAGE]);
    }

    #[tokio::test]
    async fn the_screen_adds_only_a_page_s_http_url() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|_| Answer::text("application/json", r#"{"status":"ok"}"#)).await;
        let plugin = MeTube::default();
        let cfg = Config { url: up.url().to_owned(), public_url: None };
        let add = |url: &str| {
            let body = Some(json!({ "url": url }));
            plugin.app(&cfg, AppRequest { method: "POST".into(), path: "add".into(), query: BTreeMap::new(), body })
        };

        for bad in ["ftp://video.example/x", "-o x", "file:///etc/passwd", "   "] {
            assert!(matches!(add(bad).await, Err(PluginError::BadRequest(_))), "{bad:?}");
        }
        assert!(up.asked().is_empty(), "nothing reached MeTube");
        add(" https://video.example/watch?v=1 ").await.unwrap();
        assert_eq!(up.asked()[0].json()["url"], "https://video.example/watch?v=1");
    }

    #[tokio::test]
    async fn the_queue_widget_links_to_the_metube_screen() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|_| Answer::text("application/json", r#"{"queue":[],"done":[]}"#)).await;
        let cfg = Config { url: up.url().to_owned(), public_url: None };
        let FillData::Stat { link, .. } = MeTube::default().fill(&cfg, "queue", Default::default()).await.unwrap()
        else {
            panic!("a stat")
        };
        assert_eq!(link.as_deref(), Some("#view?plugin=metube-integration&id=metube"));
    }

    #[tokio::test]
    async fn health_queue_add_and_delete_work_end_to_end() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/history") {
                Answer::text(
                    "application/json",
                    r#"{"queue":{"q1":{"title":"Clip 1","percent":50}},"done":{"d1":{"title":"Done 1"}}}"#,
                )
            } else if asked.is("POST", "/add") || asked.is("POST", "/delete") {
                Answer::text("application/json", r#"{"status":"ok"}"#)
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = MeTube::default();
        let cfg = Config { url, public_url: Some("https://metube.example".into()) };

        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok, "{ok:?}");

        let FillData::Stat { value, caption, .. } = plugin.fill(&cfg, "queue", Default::default()).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(value, "1");
        assert_eq!(caption.as_deref(), Some("1 queued · 1 completed"));
        assert!(matches!(plugin.fill(&cfg, "bad", Default::default()).await, Err(PluginError::BadRequest(_))));

        let hist = plugin
            .app(&cfg, AppRequest { method: "GET".into(), path: "history".into(), query: BTreeMap::new(), body: None })
            .await
            .unwrap();
        assert_eq!(hist["queue"]["q1"]["title"], "Clip 1");

        plugin
            .app(
                &cfg,
                AppRequest {
                    method: "POST".into(),
                    path: "add".into(),
                    query: BTreeMap::new(),
                    body: Some(json!({"url":"https://youtu.be/abc","format":"mp3"})),
                },
            )
            .await
            .unwrap();
        plugin
            .app(
                &cfg,
                AppRequest {
                    method: "POST".into(),
                    path: "delete".into(),
                    query: BTreeMap::new(),
                    body: Some(json!({"id":"d1","where":"done"})),
                },
            )
            .await
            .unwrap();
        assert!(matches!(
            plugin
                .app(
                    &cfg,
                    AppRequest {
                        method: "POST".into(),
                        path: "add".into(),
                        query: BTreeMap::new(),
                        body: Some(json!({}))
                    }
                )
                .await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(
            plugin
                .app(
                    &cfg,
                    AppRequest {
                        method: "POST".into(),
                        path: "delete".into(),
                        query: BTreeMap::new(),
                        body: Some(json!({}))
                    }
                )
                .await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(
            plugin
                .app(&cfg, AppRequest { method: "GET".into(), path: "nope".into(), query: BTreeMap::new(), body: None })
                .await,
            Err(PluginError::BadRequest(_))
        ));

        let ds = plugin.dataset(&cfg, "downloads").await.unwrap();
        assert_eq!(ds.rows.len(), 2);
        assert_eq!(ds.rows[0]["status"], "queued");
        assert_eq!(ds.rows[1]["status"], "completed");
        assert!(matches!(plugin.dataset(&cfg, "nope").await, Err(PluginError::Unsupported)));
    }
}
