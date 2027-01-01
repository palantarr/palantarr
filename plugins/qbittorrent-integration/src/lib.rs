//! palantarr-plugin-qbittorrent-integration: connects palantarr to qBittorrent
//! for a live Downloads view (queue, progress, speeds, pause/resume), a Home
//! transfer-speed stat widget, Doctor checks covering reachability and
//! network/VPN connection state, brokered `download.*` capabilities, and a
//! scheduled download-health job emitting `download.completed`,
//! `download.failed`, and `download.stalled` events (each a `Download`).

mod downloads;
mod session;
mod upstream;
mod views;

use palantarr_sdk::integration::{Brokered, Configured, Integration, Jobs};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Dataset, Doc, Field, FieldKind, Fill, JobOutcome, Manifest, OfferedCapability, PluginCheck,
    ScheduledJob, Section, Setting, SettingKind, Ui, View,
    downloads::{DownloadWatch, HEALTH_JOB, stalled_minutes, stalled_setting},
    http,
    runtime::{self, PluginError, UiFile},
    service,
};
use serde_json::Value;

use crate::{upstream::TransferInfo, views::reports};

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4'/%3E%3Cpolyline points='7 10 12 15 17 10'/%3E%3Cline x1='12' y1='15' x2='12' y2='3'/%3E%3C/svg%3E";
#[derive(Clone, Default)]
pub struct QBittorrent {
    http: http::Client,
    sid: Arc<Mutex<Option<String>>>,
    watch: DownloadWatch,
}

impl Configured for QBittorrent {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for QBittorrent {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Downloader],
            id: "qbittorrent-integration".into(),
            name: "qBittorrent".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new(service::DOWNLOAD_SUBMIT)
                    .tag(palantarr_sdk::protocol::TORRENT)
                    .tag(palantarr_sdk::protocol::MAGNET),
                OfferedCapability::new(service::DOWNLOAD_REMOVE)
                    .tag(palantarr_sdk::protocol::TORRENT)
                    .tag(palantarr_sdk::protocol::MAGNET),
                OfferedCapability::new(service::QUEUE)
                    .tag(palantarr_sdk::protocol::TORRENT)
                    .tag(palantarr_sdk::protocol::MAGNET),
            ],
            jobs: vec![
                ScheduledJob::every(HEALTH_JOB, "Download health check", 60)
                    .describe("Detects completed, failed, and stalled torrents and emits download events."),
            ],
            views: vec![View {
                id: "downloads".into(),
                label: "Downloads".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: 35,
                ui: Ui { module: "downloads.js".into(), element: "palantarr-qbittorrent-downloads".into() },
                needs: Some("browse".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            fills: vec![Fill::stat("speed", "Downloads (qBittorrent)", 34)],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "qBittorrent reachable".into() }],
            datasets: vec![Dataset {
                id: "torrents".into(),
                label: "qBittorrent torrents".into(),
                description: Some("All torrents with state, category, size, transfer speeds and share ratio.".into()),
                fields: vec![
                    Field::new("name", "Torrent", FieldKind::Text),
                    Field::new("category", "Category", FieldKind::Enum),
                    Field::new("state", "State", FieldKind::Enum),
                    Field::new("progress_pct", "Progress %", FieldKind::Number),
                    Field::size(),
                    Field::new("dl_kbs", "Download (KiB/s)", FieldKind::Number),
                    Field::new("up_kbs", "Upload (KiB/s)", FieldKind::Number),
                    Field::new("ratio", "Share ratio", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: reports(),
            docs: vec![
                Doc::operating("Downloads", "Check active downloads, speeds, and pause or resume transfers."),
                Doc::administering(
                    "qBittorrent",
                    "qBittorrent WebUI connection, Downloads screen and VPN status check.",
                ),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "downloads.js").then(|| UiFile::module(include_str!("../ui/downloads.js")))
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let ver = match self.get_raw(c, "app/version", &[]).await {
            Ok(r) => r.text().trim().to_owned(),
            Err(e) => return CheckOutcome::failed(format!("qBittorrent unreachable: {e}")),
        };
        match self
            .get_raw(c, "transfer/info", &[])
            .await
            .and_then(|r| r.json::<TransferInfo>().map_err(PluginError::upstream))
        {
            Ok(info) if info.connection_status == "disconnected" => {
                CheckOutcome::failed(format!("qBittorrent {ver} is disconnected (check VPN/network)"))
            }
            Ok(info) => CheckOutcome::ok(format!("qBittorrent {ver} ({})", info.connection_status)),
            Err(_) => CheckOutcome::ok(format!("qBittorrent {ver}")),
        }
    }
}

#[async_trait]
impl Brokered for QBittorrent {
    async fn capability(&self, c: &Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DOWNLOAD_SUBMIT => self.download_submit(c, payload).await,
            service::DOWNLOAD_REMOVE => self.download_remove(c, payload).await,
            service::QUEUE => self.queue(c, payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }
}

palantarr_sdk::lacks!(QBittorrent: Requests, Artwork, Assets, Watching, Arrivals);
#[async_trait]
impl Jobs for QBittorrent {
    async fn run_job(&self, c: &Config, id: &str) -> Result<JobOutcome, PluginError> {
        DownloadWatch::job(id, async |now| self.run_download_health_at(c, now).await).await
    }
}

pub struct Config {
    url: String,
    login: Option<(String, String)>,
    public_url: Option<String>,
    stalled_minutes: i64,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let url = s.need_url("url")?.to_owned();
        let login = match (s.str("username"), s.str("password")) {
            (Some(u), Some(p)) if !u.is_empty() => Some((u.to_owned(), p.to_owned())),
            _ => None,
        };
        let stalled_minutes = stalled_minutes(&s);
        Ok(Config { url, login, public_url: s.url("publicUrl").map(str::to_owned), stalled_minutes })
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "qBittorrent URL", SettingKind::Url)
            .example("http://qbittorrent:8080")
            .required()
            .describe("qBittorrent WebUI as the plugin reaches it, e.g. http://qbittorrent:8080"),
        Setting::new("username", "Username", SettingKind::Text)
            .example("admin")
            .describe("WebUI username (leave blank if subnet auth bypass is enabled)"),
        Setting::new("password", "Password", SettingKind::Secret).describe("WebUI password"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://qbittorrent.example")
            .describe("qBittorrent WebUI as your browser reaches it"),
        stalled_setting("A torrent that hasn't moved for this many minutes is stalled: Notifications can say so"),
    ]
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<QBittorrent>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use palantarr_sdk::{
        FillData, Tone,
        integration::Views,
        testing::{Answer, Upstream},
    };
    use serde_json::json;

    use super::*;
    use crate::{downloads::QBT_ETA_INFINITY, upstream::Torrent};

    pub(crate) fn torrent(hash: &str, name: &str, state: &str, progress: f64) -> Torrent {
        Torrent {
            hash: hash.into(),
            name: name.into(),
            progress,
            dlspeed: 0,
            upspeed: 0,
            eta: QBT_ETA_INFINITY,
            state: state.into(),
            size: 1_000_000,
            amount_left: ((1.0 - progress) * 1_000_000.0) as i64,
            ratio: 0.0,
            max_ratio: -1.0,
            seeding_time: 0,
            max_seeding_time: -1,
            category: "movies".into(),
            save_path: "/media/downloads/movies".into(),
            content_path: format!("/media/downloads/movies/{name}"),
            added_on: 1_000,
            last_activity: 1_000,
            completion_on: if progress >= 1.0 { 2_000 } else { -1 },
            tags: String::new(),
        }
    }

    /// A qBittorrent behind a cookie login, with one tagged torrent
    /// downloading; its torrents and its VPN's state can be changed.
    pub(crate) struct FakeQbittorrent {
        up: Upstream,
        pub(crate) cfg: Config,
        pub(crate) torrents: Arc<Mutex<Vec<Torrent>>>,
        disconnected: Arc<AtomicBool>,
    }

    impl FakeQbittorrent {
        pub(crate) async fn start() -> Self {
            let disconnected = Arc::new(AtomicBool::new(false));
            let mut tagged = torrent("h1", "Ubuntu.iso", "downloading", 0.5);
            tagged.tags = "palantarr, palantarr:movie:7".into();
            let torrents = Arc::new(Mutex::new(vec![tagged]));
            let up = Upstream::start({
                let (disconnected, torrents) = (disconnected.clone(), torrents.clone());
                move |asked| {
                    if asked.is("POST", "/api/v2/auth/login") {
                        if asked.text().contains("username=admin&password=pw") {
                            Answer::text("text/plain", "Ok.").with_header("Set-Cookie", "SID=goodsid; HttpOnly; Path=/")
                        } else {
                            Answer::text("text/plain", "Fails.")
                        }
                    } else if !asked.header("cookie").is_some_and(|c| c.to_ascii_lowercase().contains("sid=goodsid")) {
                        Answer::status(403)
                    } else if asked.is("GET", "/api/v2/app/version") {
                        Answer::text("text/plain", "v5.0.3")
                    } else if asked.is("GET", "/api/v2/transfer/info") {
                        let st = if disconnected.load(Ordering::SeqCst) { "disconnected" } else { "connected" };
                        Answer::json(json!({"dl_info_speed":2097152,"up_info_speed":512000,"connection_status":st}))
                    } else if asked.is("GET", "/api/v2/torrents/info") {
                        Answer::json(&*torrents.lock().expect("the torrents, unpoisoned"))
                    } else if asked.is("POST", "/api/v2/torrents/add") {
                        Answer::text("text/plain", if asked.text().contains("rejectme") { "Fails." } else { "Ok." })
                    } else if asked.is("POST", "/api/v2/torrents/delete") {
                        Answer::status(200)
                    } else if asked.is("POST", "/api/v2/torrents/stop") {
                        Answer::status(404)
                    } else if asked.is("POST", "/api/v2/torrents/pause") || asked.is("POST", "/api/v2/torrents/start") {
                        Answer::status(200)
                    } else {
                        Answer::status(404)
                    }
                }
            })
            .await;
            let cfg = Config {
                url: up.url().to_owned(),
                login: Some(("admin".into(), "pw".into())),
                public_url: Some("https://qb.example".into()),
                stalled_minutes: 15,
            };
            FakeQbittorrent { up, cfg, torrents, disconnected }
        }

        /// The body of the last torrent added or deleted.
        pub(crate) fn last_post(&self) -> String {
            self.up
                .asked()
                .into_iter()
                .rev()
                .find(|a| a.is("POST", "/api/v2/torrents/add") || a.is("POST", "/api/v2/torrents/delete"))
                .map(|a| a.text())
                .unwrap_or_default()
        }
    }

    #[test]
    fn manifest_ui_and_docs_are_valid() {
        let p = QBittorrent::default();
        let m = p.manifest();
        assert!(m.problems().is_empty());
        let caps: Vec<&str> = m.offers.iter().map(|o| o.capability.as_str()).collect();
        assert_eq!(caps, vec!["download.submit", "download.remove", "queue"]);
        assert!(m.offers.iter().all(|o| o.tags == vec!["torrent", "magnet"]));
        assert_eq!(m.jobs.len(), 1);
        assert_eq!(m.jobs[0].id, "download-health");
        assert!(p.ui_file("downloads.js").is_some());
        assert!(p.ui_file("missing.js").is_none());
        assert!(p.doc_file("operating.md").is_some());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("other.md").is_none());
    }

    #[tokio::test]
    async fn a_disconnected_vpn_fails_the_check_and_the_widget() {
        let q = FakeQbittorrent::start().await;
        let plugin = QBittorrent::default();
        q.disconnected.store(true, Ordering::SeqCst);
        let vpn_down = plugin.check_upstream(&q.cfg).await;
        assert!(!vpn_down.ok && vpn_down.message.contains("disconnected"), "{vpn_down:?}");
        let FillData::Stat { tone, .. } = plugin.fill(&q.cfg, "speed", Default::default()).await.unwrap() else {
            panic!()
        };
        assert_eq!(tone, Some(Tone::Err));
    }

    #[tokio::test]
    async fn the_speed_widget_links_to_the_downloads_screen() {
        let q = FakeQbittorrent::start().await;
        let FillData::Stat { link, .. } =
            QBittorrent::default().fill(&q.cfg, "speed", Default::default()).await.unwrap()
        else {
            panic!("a stat")
        };
        assert_eq!(link.as_deref(), Some("#view?plugin=qbittorrent-integration&id=downloads"));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_qbittorrent_answers() {
        let up = Upstream::start(DIR).await.hiding(&["last_external_address_v4", "last_external_address_v6"]);
        let c = Config {
            url: up.url().into(),
            login: Some(("admin".into(), up.secret().into())),
            public_url: Some("https://qbittorrent.example".into()),
            stalled_minutes: 30,
        };
        let q = QBittorrent::default();
        up.hold(async |case| palantarr_corpus::answered(&q, &c, case).await).await;
    }
}
