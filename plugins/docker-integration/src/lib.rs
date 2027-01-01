//! Docker integration plugin: connects to a read-only Docker HTTP socket proxy
//! (never a raw `/var/run/docker.sock` mount) to provide `dashboard.tiles`,
//! a `containers` dataset, a canned report, and an upstream Doctor check.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, DashboardTile, DashboardTiles, Dataset, DatasetRows, Doc, Field, FieldKind, Manifest,
    OfferedCapability, PluginCheck, PluginReport, Setting, SettingKind, TileStat, http,
    runtime::{Plugin, PluginError, settings},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub const ID: &str = "docker-integration";
const DEFAULT_LABEL_PREFIX: &str = "palantarr.dashboard";

/// Resolved runtime configuration for Docker integration.
#[derive(Clone, Debug)]
pub struct DockerConfig {
    pub url: String,
    pub token: Option<String>,
    pub label_prefix: String,
    pub include_unlabelled: bool,
}

impl DockerConfig {
    pub fn now() -> Result<Self, PluginError> {
        let s = settings();
        let url = s.need_url("url")?.to_owned();
        let token = s.text("token").map(str::to_owned);
        let label_prefix = s
            .str("labelPrefix")
            .map(|v| v.trim().trim_end_matches('.').to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_LABEL_PREFIX.to_owned());
        let include_unlabelled = s.bool("includeUnlabelled").unwrap_or(false);
        Ok(Self { url, token, label_prefix, include_unlabelled })
    }
}

/// Subset of Docker Engine `GET /containers/json?all=1` response.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DockerContainer {
    #[serde(rename = "Id", default)]
    pub id: String,
    #[serde(rename = "Names", default)]
    pub names: Vec<String>,
    #[serde(rename = "Image", default)]
    pub image: String,
    #[serde(rename = "State", default)]
    pub state: String,
    #[serde(rename = "Status", default)]
    pub status: String,
    #[serde(rename = "Labels", default)]
    pub labels: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct DockerVersion {
    #[serde(rename = "Version", default)]
    version: Option<String>,
    #[serde(rename = "ApiVersion", default)]
    api_version: Option<String>,
}

/// Docker integration plugin.
#[derive(Clone, Default)]
pub struct Docker {
    http: http::Client,
}

impl Docker {
    async fn get_raw(&self, cfg: &DockerConfig, path: &str) -> Result<http::Response, PluginError> {
        let url = format!("{}{path}", cfg.url);
        let mut req = self.http.get(url);
        if let Some(tok) = cfg.token.as_deref() {
            req = req.bearer_auth(tok);
        }
        let resp = req.send().await.map_err(|e| PluginError::Upstream(format!("Docker proxy request failed: {e}")))?;
        let status = resp.status();
        if !(200..300).contains(&status) {
            return Err(PluginError::Upstream(format!("Docker proxy returned HTTP {status} for {path}")));
        }
        Ok(resp)
    }

    async fn list_containers(&self, cfg: &DockerConfig) -> Result<Vec<DockerContainer>, PluginError> {
        let resp = self.get_raw(cfg, "/containers/json?all=1").await?;
        resp.json::<Vec<DockerContainer>>()
            .map_err(|e| PluginError::Upstream(format!("invalid Docker containers JSON: {e}")))
    }

    pub async fn check_upstream_with(&self, cfg: &DockerConfig) -> CheckOutcome {
        match self.get_raw(cfg, "/version").await {
            Ok(resp) => {
                if let Ok(ver) = resp.json::<DockerVersion>() {
                    let v = ver.version.unwrap_or_else(|| "unknown".into());
                    let api = ver.api_version.unwrap_or_else(|| "?".into());
                    return CheckOutcome::ok(format!("Docker Engine {v} (API {api}) reachable"));
                }
                CheckOutcome::ok("Docker socket proxy reachable")
            }
            Err(_) => match self.get_raw(cfg, "/_ping").await {
                Ok(_) => CheckOutcome::ok("Docker socket proxy ping OK"),
                Err(e) => CheckOutcome::failed(format!("Docker socket proxy unreachable: {e}")),
            },
        }
    }

    pub async fn tiles_with(&self, cfg: &DockerConfig) -> Result<Vec<DashboardTile>, PluginError> {
        let containers = self.list_containers(cfg).await?;
        let tiles =
            containers.iter().filter_map(|c| container_to_tile(c, &cfg.label_prefix, cfg.include_unlabelled)).collect();
        Ok(tiles)
    }

    pub async fn dataset_containers_with(&self, cfg: &DockerConfig) -> Result<DatasetRows, PluginError> {
        let containers = self.list_containers(cfg).await?;
        let rows = containers
            .into_iter()
            .map(|c| {
                let name = container_display_name(&c);
                let (health_status, _) = map_container_status(&c.state, &c.status);
                let group = c
                    .labels
                    .get(&format!("{}.group", cfg.label_prefix))
                    .or_else(|| c.labels.get("homepage.group"))
                    .cloned()
                    .unwrap_or_else(|| "(none)".into());
                BTreeMap::from([
                    ("id".into(), json!(short_id(&c.id))),
                    ("name".into(), json!(name)),
                    ("image".into(), json!(c.image)),
                    ("state".into(), json!(c.state)),
                    ("health".into(), json!(health_status)),
                    ("status".into(), json!(c.status)),
                    ("group".into(), json!(group)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Plugin for Docker {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            name: "Docker".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::DASHBOARD_TILES)],
            settings: vec![
                Setting::new("url", "Docker socket proxy URL", SettingKind::Url)
            .example("http://docker-socket-proxy:2375")
                    .required()
                    .describe("Read-only HTTP Docker socket proxy URL (e.g. http://docker-socket-proxy:2375). Never mount /var/run/docker.sock directly."),
                Setting::new("token", "Bearer token (optional)", SettingKind::Secret)
                    .describe("Optional bearer token if your Docker socket proxy requires authentication."),
                Setting::new("labelPrefix", "Tile label prefix", SettingKind::Text)
                    .default_value(DEFAULT_LABEL_PREFIX)
                    .describe("Container label prefix for tile discovery (homepage.* labels are also supported automatically)."),
                Setting::new("includeUnlabelled", "Include unlabelled containers", SettingKind::Bool)
                    .default_value(false)
                    .describe("When enabled, containers without dashboard or homepage labels are also exposed under the Docker group."),
            ],
            checks: vec![PluginCheck {
                id: "upstream".into(),
                label: "Docker socket proxy reachable".into(),
            }],
            datasets: vec![Dataset {
                id: "containers".into(),
                label: "Docker containers".into(),
                description: Some("All containers discovered via the read-only Docker socket proxy.".into()),
                fields: vec![
                    Field::new("id", "Container ID", FieldKind::Text),
                    Field::new("name", "Name", FieldKind::Text),
                    Field::new("image", "Image", FieldKind::Text),
                    Field::new("state", "State", FieldKind::Enum),
                    Field::new("health", "Health", FieldKind::Enum),
                    Field::status(),
                    Field::new("group", "Services group", FieldKind::Enum),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "docker-containers-by-state".into(),
                name: "Docker containers by state".into(),
                description: Some("Container counts grouped by Docker lifecycle state.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Containers",
                        "source": "dataset:docker-integration:containers",
                        "metric": { "kind": "count" },
                        "group_by": "state",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![Doc::operating("Docker", "Tiles for Services from your labelled containers, with their status."), Doc::administering(
                "Docker",
                "Read-only Docker socket proxy setup, container labels, and tiles for Services.",
            )],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "upstream" => {
                CheckOutcome::configured(DockerConfig::now(), async |c| self.check_upstream_with(c).await).await
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        match id {
            "containers" => self.dataset_containers_with(&DockerConfig::now()?).await,
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, _payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DASHBOARD_TILES => {
                let tiles = self.tiles_with(&DockerConfig::now()?).await?;
                Ok(json!(DashboardTiles { tiles }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Docker, Docker::default());

// ── Mapping helpers ──────────────────────────────────────────────────────────

/// Maps Docker container `State` and `Status` strings into the shared
/// `dashboard.tiles` status enum (`up`, `degraded`, `down`, `unknown`).
pub fn map_container_status(state: &str, status: &str) -> (&'static str, String) {
    let state_l = state.trim().to_ascii_lowercase();
    let status_l = status.to_ascii_lowercase();
    let mapped = match state_l.as_str() {
        "running" => {
            if status_l.contains("unhealthy") {
                "degraded"
            } else {
                "up"
            }
        }
        "restarting" | "paused" | "created" => "degraded",
        "exited" | "dead" | "removing" => "down",
        _ => "unknown",
    };
    let text = if !status.trim().is_empty() {
        status.trim().to_owned()
    } else if !state.trim().is_empty() {
        state.trim().to_owned()
    } else {
        mapped.to_owned()
    };
    (mapped, text)
}

/// Converts a [`DockerContainer`] into a [`DashboardTile`] based on
/// `<label_prefix>.*` and `homepage.*` labels.
pub fn container_to_tile(c: &DockerContainer, label_prefix: &str, include_unlabelled: bool) -> Option<DashboardTile> {
    let lbl = |suffix: &str| {
        let primary = format!("{label_prefix}.{suffix}");
        c.labels.get(&primary).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    };
    let hp = |suffix: &str| {
        let key = format!("homepage.{suffix}");
        c.labels.get(&key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    };

    // Explicit opt-out always wins.
    if let Some(en) = lbl("enable")
        && en.eq_ignore_ascii_case("false")
    {
        return None;
    }

    let has_palantarr_labels = lbl("enable").map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false)
        || lbl("name").is_some()
        || lbl("group").is_some()
        || lbl("href").is_some();

    let has_homepage_labels = hp("name").is_some() || hp("group").is_some() || hp("href").is_some();

    if !has_palantarr_labels && !has_homepage_labels && !include_unlabelled {
        return None;
    }

    let fallback_name = container_display_name(c);
    let name = lbl("name").or_else(|| hp("name")).unwrap_or(fallback_name);
    let group = lbl("group").or_else(|| hp("group")).unwrap_or_else(|| "Docker".into());
    let url = lbl("href").or_else(|| lbl("url")).or_else(|| hp("href"));
    let description = lbl("description").or_else(|| hp("description"));
    let icon = lbl("icon").or_else(|| hp("icon"));
    let order = lbl("order").or_else(|| hp("weight")).and_then(|v| v.parse::<i32>().ok());
    let allowed_groups = lbl("groups")
        .or_else(|| hp("groups"))
        .map(|raw| raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();

    let (status, status_text) = map_container_status(&c.state, &c.status);
    let mut stats = Vec::new();
    if !c.image.is_empty() {
        let short_img = c.image.split('@').next().unwrap_or(&c.image);
        stats.push(TileStat { label: "Image".into(), value: short_img.to_owned() });
    }
    if !c.state.is_empty() {
        stats.push(TileStat { label: "State".into(), value: c.state.clone() });
    }

    Some(DashboardTile {
        id: format!("docker-{}", short_id(&c.id)),
        group,
        name,
        url,
        description,
        icon,
        status: Some(status.into()),
        status_text: Some(status_text),
        stats,
        allowed_groups,
        source: "docker".into(),
        order,
    })
}

fn container_display_name(c: &DockerContainer) -> String {
    c.names
        .first()
        .map(|n| n.trim_start_matches('/').to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| short_id(&c.id))
}

fn short_id(id: &str) -> String {
    id.chars().take(12).collect()
}

#[cfg(test)]
mod upstream_corpus {
    use palantarr_corpus::{self as corpus, Case, Upstream, outcome};

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(d: &Docker, c: &DockerConfig, case: &Case) -> Value {
        let c = DockerConfig { include_unlabelled: case.input["includeUnlabelled"] == json!(true), ..c.clone() };
        match case.call.as_str() {
            "check.upstream" => json!(d.check_upstream_with(&c).await),
            "dashboard.tiles" => outcome(d.tiles_with(&c).await.map(|tiles| DashboardTiles { tiles })),
            "dataset.containers" => outcome(d.dataset_containers_with(&c).await),
            other => panic!("{}: no call {other}", case.case),
        }
    }

    #[tokio::test]
    async fn held_to_what_docker_answers() {
        // What the engine says about the machine it runs on is kept out.
        let up = Upstream::start(DIR).await.hiding(&["KernelVersion", "NetworkSettings", "Mounts"]);
        let c = DockerConfig {
            url: up.url().into(),
            token: Some(up.secret().into()),
            label_prefix: DEFAULT_LABEL_PREFIX.into(),
            include_unlabelled: false,
        };
        let d = Docker::default();
        let mut results = vec![];
        for case in corpus::cases(DIR) {
            let got = call(&d, &c, &case).await;
            results.push((case, got));
        }
        up.finish();
        corpus::check(&results);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_container(state: &str, status: &str, labels: &[(&str, &str)]) -> DockerContainer {
        DockerContainer {
            id: "abcdef1234567890".into(),
            names: vec!["/jellyfin".into()],
            image: "jellyfin/jellyfin:latest".into(),
            state: state.into(),
            status: status.into(),
            labels: labels.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        }
    }

    #[test]
    fn manifest_is_valid() {
        let m = palantarr_sdk::testing::sound_manifest(&Docker::default(), ID);
        assert_eq!(m.offers.len(), 1);
        assert_eq!(m.offers[0].capability, "dashboard.tiles");
        assert_eq!(m.datasets.len(), 1);
        assert_eq!(m.reports.len(), 1);
    }

    #[test]
    fn maps_container_states_correctly() {
        assert_eq!(map_container_status("running", "Up 2 hours (healthy)").0, "up");
        assert_eq!(map_container_status("running", "Up 2 hours (unhealthy)").0, "degraded");
        assert_eq!(map_container_status("restarting", "Restarting (1)").0, "degraded");
        assert_eq!(map_container_status("paused", "Up 1 hour (Paused)").0, "degraded");
        assert_eq!(map_container_status("exited", "Exited (0) 3 minutes ago").0, "down");
        assert_eq!(map_container_status("dead", "Dead").0, "down");
    }

    #[test]
    fn maps_palantarr_and_homepage_labels_and_respects_opt_out() {
        let c1 = sample_container(
            "running",
            "Up 3 days (healthy)",
            &[
                ("palantarr.dashboard.enable", "true"),
                ("palantarr.dashboard.group", "Media"),
                ("palantarr.dashboard.name", "Jellyfin"),
                ("palantarr.dashboard.href", "https://jellyfin.example"),
                ("palantarr.dashboard.description", "Streaming"),
                ("palantarr.dashboard.groups", "family, admins"),
            ],
        );
        let t1 = container_to_tile(&c1, DEFAULT_LABEL_PREFIX, false).unwrap();
        assert_eq!(t1.group, "Media");
        assert_eq!(t1.name, "Jellyfin");
        assert_eq!(t1.status.as_deref(), Some("up"));
        assert_eq!(t1.allowed_groups, vec!["family", "admins"]);
        assert_eq!(t1.source, "docker");

        // Homepage labels work out of the box.
        let c2 = sample_container(
            "restarting",
            "Restarting (1)",
            &[("homepage.group", "Infra"), ("homepage.name", "Traefik"), ("homepage.href", "https://traefik.example")],
        );
        let t2 = container_to_tile(&c2, DEFAULT_LABEL_PREFIX, false).unwrap();
        assert_eq!(t2.group, "Infra");
        assert_eq!(t2.name, "Traefik");
        assert_eq!(t2.status.as_deref(), Some("degraded"));

        // Unlabelled container skipped unless include_unlabelled is true.
        let c3 = sample_container("exited", "Exited (137)", &[]);
        assert!(container_to_tile(&c3, DEFAULT_LABEL_PREFIX, false).is_none());
        let t3 = container_to_tile(&c3, DEFAULT_LABEL_PREFIX, true).unwrap();
        assert_eq!(t3.group, "Docker");
        assert_eq!(t3.status.as_deref(), Some("down"));

        // Explicit enable=false excludes even when include_unlabelled is true.
        let c4 = sample_container("running", "Up 1m", &[("palantarr.dashboard.enable", "false")]);
        assert!(container_to_tile(&c4, DEFAULT_LABEL_PREFIX, true).is_none());
    }
}
