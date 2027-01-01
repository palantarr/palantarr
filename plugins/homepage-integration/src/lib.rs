//! Homepage integration plugin: parses Homepage `services.yaml` (pasted or
//! fetched over HTTP/HTTPS) and `gethomepage.dev/*` annotation maps into
//! normalized `dashboard.tiles` capability responses.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, DashboardTile, DashboardTiles, Doc, Manifest, OfferedCapability, PluginCheck, Setting, SettingKind,
    TileStat, http,
    runtime::{Plugin, PluginError, settings},
    service,
};
use serde_json::{Value, json};
use serde_norway::Value as YamlValue;

pub const ID: &str = "homepage-integration";

/// Resolved runtime configuration for Homepage integration.
#[derive(Clone, Debug, Default)]
pub struct HomepageConfig {
    pub services_yaml: Option<String>,
    pub services_url: Option<String>,
    pub default_groups: Vec<String>,
}

impl HomepageConfig {
    pub fn now() -> Self {
        let s = settings();
        let services_yaml = s.text("servicesYaml").map(str::to_owned);
        let services_url = s.text("servicesUrl").map(str::to_owned);
        let default_groups = s.str("defaultGroups").map(parse_csv_groups).unwrap_or_default();
        Self { services_yaml, services_url, default_groups }
    }
}

/// Homepage integration plugin.
#[derive(Clone, Default)]
pub struct Homepage {
    http: http::Client,
}

impl Homepage {
    async fn load_yaml(&self, cfg: &HomepageConfig) -> Result<String, PluginError> {
        if let Some(url) = cfg.services_url.as_deref() {
            let lower = url.to_ascii_lowercase();
            if !lower.starts_with("http://") && !lower.starts_with("https://") {
                return Err(PluginError::BadRequest("servicesUrl must use http:// or https://".into()));
            }
            let resp = self
                .http
                .get(url)
                .send()
                .await
                .map_err(|e| PluginError::Upstream(format!("failed to fetch services.yaml: {e}")))?;
            let status = resp.status();
            let text = resp.text();
            if !(200..300).contains(&status) {
                return Err(PluginError::Upstream(format!("servicesUrl returned HTTP {status}")));
            }
            return Ok(text);
        }
        if let Some(yaml) = cfg.services_yaml.as_deref() {
            return Ok(yaml.to_owned());
        }
        Err(PluginError::BadRequest("configure either servicesYaml or servicesUrl".into()))
    }

    pub async fn tiles_with(&self, cfg: &HomepageConfig) -> Result<Vec<DashboardTile>, PluginError> {
        if cfg.services_yaml.is_none() && cfg.services_url.is_none() {
            return Ok(vec![]);
        }
        let yaml = self.load_yaml(cfg).await?;
        parse_services_yaml(&yaml, &cfg.default_groups).map_err(PluginError::BadRequest)
    }

    pub async fn check_services_with(&self, cfg: &HomepageConfig) -> CheckOutcome {
        if cfg.services_yaml.is_none() && cfg.services_url.is_none() {
            return CheckOutcome::failed("neither servicesYaml nor servicesUrl is configured");
        }
        match self.load_yaml(cfg).await {
            Err(e) => CheckOutcome::failed(e.to_string()),
            Ok(yaml) => match parse_services_yaml(&yaml, &cfg.default_groups) {
                Ok(tiles) => {
                    let mut groups = std::collections::BTreeSet::new();
                    for t in &tiles {
                        groups.insert(t.group.as_str());
                    }
                    CheckOutcome::ok(format!("parsed {} service tile(s) across {} group(s)", tiles.len(), groups.len()))
                }
                Err(e) => CheckOutcome::failed(format!("invalid services.yaml: {e}")),
            },
        }
    }
}

#[async_trait]
impl Plugin for Homepage {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            name: "Homepage".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::DASHBOARD_TILES)],
            settings: vec![
                Setting::new("servicesYaml", "Homepage services.yaml", SettingKind::Text)
                    .describe("Pasted Homepage services.yaml content to import as Services tiles."),
                Setting::new("servicesUrl", "services.yaml URL", SettingKind::Url)
            .example("http://homepage-config-server/services.yaml")
                    .describe("Optional HTTP/HTTPS URL serving a Homepage services.yaml file (read instead of what's pasted above)."),
                Setting::new("defaultGroups", "Default allowed groups", SettingKind::Text)
            .example("family,admins")
                    .describe("Optional comma-separated palantarr groups allowed to view imported tiles (leave empty for all signed-in users)."),
            ],
            checks: vec![PluginCheck {
                id: "services".into(),
                label: "Homepage services.yaml valid".into(),
            }],
            docs: vec![Doc::operating("Homepage", "Tiles for Services from your Homepage service list."), Doc::administering(
                "Homepage",
                "Import Homepage services.yaml files into Services.",
            )],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "services" => Ok(self.check_services_with(&HomepageConfig::now()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, _payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::DASHBOARD_TILES => {
                let tiles = self.tiles_with(&HomepageConfig::now()).await?;
                Ok(json!(DashboardTiles { tiles }))
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Homepage, Homepage::default());

// ── Parsers ──────────────────────────────────────────────────────────────────

/// Parses comma-separated group names into a deduplicated, trimmed list.
pub fn parse_csv_groups(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !out.iter().any(|g| g == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// Parses a Homepage `services.yaml` document into normalized [`DashboardTile`]s.
///
/// Supports standard Homepage structure:
/// ```yaml
/// - Media:
///     - Jellyfin:
///         href: https://jellyfin.example
///         description: Media server
///         icon: jellyfin.png
/// ```
/// as well as nested subgroups (`- Group: [ { Subgroup: [ { Service: { ... } } ] } ]`).
pub fn parse_services_yaml(yaml: &str, default_groups: &[String]) -> Result<Vec<DashboardTile>, String> {
    let doc: YamlValue = serde_norway::from_str(yaml).map_err(|e| format!("YAML parse error: {e}"))?;
    if doc.is_null() {
        return Ok(vec![]);
    }
    let groups =
        doc.as_sequence().ok_or_else(|| "services.yaml root must be a YAML sequence of group maps".to_owned())?;

    let mut tiles = Vec::new();
    let mut order_counter = 0i32;

    for group_item in groups {
        let Some(group_map) = group_item.as_mapping() else {
            return Err("each top-level entry in services.yaml must be a group mapping".into());
        };
        for (group_key, group_val) in group_map {
            let group_name = yaml_str(group_key).filter(|s| !s.is_empty()).unwrap_or_else(|| "Services".into());
            collect_group_entries(&group_name, group_val, default_groups, &mut order_counter, &mut tiles)?;
        }
    }
    // Ensure unique tile IDs even if two services normalize to the same slug.
    let mut seen_ids: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for tile in &mut tiles {
        let count = seen_ids.entry(tile.id.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            tile.id = format!("{}-{count}", tile.id);
        }
    }
    Ok(tiles)
}

fn collect_group_entries(
    group_name: &str,
    val: &YamlValue,
    default_groups: &[String],
    order_counter: &mut i32,
    out: &mut Vec<DashboardTile>,
) -> Result<(), String> {
    let Some(entries) = val.as_sequence() else {
        if val.is_null() {
            return Ok(());
        }
        return Err(format!("group {group_name:?} must contain a sequence of services"));
    };

    for entry in entries {
        let Some(entry_map) = entry.as_mapping() else {
            return Err(format!("each service entry in group {group_name:?} must be a mapping"));
        };
        for (svc_key, svc_val) in entry_map {
            let svc_name = yaml_str(svc_key).unwrap_or_else(|| "Service".into());
            if svc_val.is_sequence() {
                // Nested subgroup (e.g. `- Infrastructure: [ { Storage: [ { MinIO: { ... } } ] } ]`).
                let nested_group = format!("{group_name} / {svc_name}");
                collect_group_entries(&nested_group, svc_val, default_groups, order_counter, out)?;
            } else if let Some(cfg) = svc_val.as_mapping() {
                let tile = build_tile_from_yaml(group_name, &svc_name, cfg, default_groups, *order_counter);
                *order_counter += 1;
                out.push(tile);
            } else if svc_val.is_null() {
                let id = slug_id(&format!("homepage-{group_name}-{svc_name}"));
                out.push(DashboardTile {
                    id,
                    group: group_name.to_owned(),
                    name: svc_name,
                    url: None,
                    description: None,
                    icon: None,
                    status: Some("unknown".into()),
                    status_text: None,
                    stats: vec![],
                    allowed_groups: default_groups.to_vec(),
                    source: "homepage".into(),
                    order: Some(*order_counter),
                });
                *order_counter += 1;
            } else {
                return Err(format!(
                    "service {svc_name:?} in group {group_name:?} must be a mapping or subgroup sequence"
                ));
            }
        }
    }
    Ok(())
}

fn build_tile_from_yaml(
    group_name: &str,
    svc_name: &str,
    cfg: &serde_norway::Mapping,
    default_groups: &[String],
    order: i32,
) -> DashboardTile {
    let get_str = |k: &str| cfg.get(YamlValue::String(k.into())).and_then(yaml_str);
    let url = get_str("href").or_else(|| get_str("url"));
    let description = get_str("description");
    let icon = get_str("icon");

    let mut stats = Vec::new();
    if let Some(widget) = cfg.get(YamlValue::String("widget".into())).and_then(YamlValue::as_mapping)
        && let Some(wtype) = widget.get(YamlValue::String("type".into())).and_then(yaml_str)
    {
        stats.push(TileStat { label: "Widget".into(), value: wtype });
    }
    if let Some(server) = get_str("server") {
        stats.push(TileStat { label: "Server".into(), value: server });
    }

    let allowed_groups = extract_yaml_groups(cfg).unwrap_or_else(|| default_groups.to_vec());
    let explicit_order = cfg.get(YamlValue::String("weight".into())).and_then(YamlValue::as_i64).map(|v| v as i32);

    DashboardTile {
        id: slug_id(&format!("homepage-{group_name}-{svc_name}")),
        group: group_name.to_owned(),
        name: svc_name.to_owned(),
        url,
        description,
        icon,
        status: Some("unknown".into()),
        status_text: None,
        stats,
        allowed_groups,
        source: "homepage".into(),
        order: explicit_order.or(Some(order)),
    }
}

fn extract_yaml_groups(cfg: &serde_norway::Mapping) -> Option<Vec<String>> {
    for key in ["allowed_groups", "groups"] {
        if let Some(val) = cfg.get(YamlValue::String(key.into())) {
            if let Some(seq) = val.as_sequence() {
                let groups: Vec<String> = seq.iter().filter_map(yaml_str).filter(|s| !s.is_empty()).collect();
                if !groups.is_empty() {
                    return Some(groups);
                }
            } else if let Some(s) = yaml_str(val) {
                let groups = parse_csv_groups(&s);
                if !groups.is_empty() {
                    return Some(groups);
                }
            }
        }
    }
    None
}

/// Parses `gethomepage.dev/*` annotations (e.g. from Kubernetes Ingresses or
/// service metadata) into a [`DashboardTile`].
///
/// Returns `None` if `gethomepage.dev/enabled` is not `"true"`.
pub fn parse_homepage_annotations(
    annotations: &BTreeMap<String, String>,
    fallback_id: &str,
    fallback_name: &str,
    fallback_url: Option<&str>,
) -> Option<DashboardTile> {
    let enabled =
        annotations.get("gethomepage.dev/enabled").map(|v| v.trim().eq_ignore_ascii_case("true")).unwrap_or(false);
    if !enabled {
        return None;
    }
    let get = |key: &str| annotations.get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let name = get("gethomepage.dev/name").unwrap_or_else(|| fallback_name.to_owned());
    let group = get("gethomepage.dev/group").unwrap_or_else(|| "Services".into());
    let url = get("gethomepage.dev/href").or_else(|| fallback_url.map(str::to_owned));
    let description = get("gethomepage.dev/description");
    let icon = get("gethomepage.dev/icon");
    let order = get("gethomepage.dev/weight").and_then(|v| v.parse::<i32>().ok());
    let allowed_groups = get("gethomepage.dev/groups")
        .or_else(|| get("gethomepage.dev/allowed-groups"))
        .map(|s| parse_csv_groups(&s))
        .unwrap_or_default();

    let mut stats = Vec::new();
    if let Some(wtype) = get("gethomepage.dev/widget.type") {
        stats.push(TileStat { label: "Widget".into(), value: wtype });
    }

    Some(DashboardTile {
        id: slug_id(fallback_id),
        group,
        name,
        url,
        description,
        icon,
        status: Some("unknown".into()),
        status_text: None,
        stats,
        allowed_groups,
        source: "homepage".into(),
        order,
    })
}

fn yaml_str(v: &YamlValue) -> Option<String> {
    match v {
        YamlValue::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        YamlValue::Number(n) => Some(n.to_string()),
        YamlValue::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn slug_id(raw: &str) -> String {
    palantarr_sdk::payloads::tile_id(raw, "tile")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_HOMEPAGE_YAML: &str = r#"
- Media:
    - Jellyfin:
        href: https://jellyfin.example.com
        description: Watch movies and TV
        icon: jellyfin.png
        widget:
          type: jellyfin
          url: http://jellyfin:8096
    - Sonarr:
        href: https://sonarr.example.com
        description: Series management
        icon: sonarr.svg
        groups: [admins, family]
- Infrastructure:
    - Storage:
        - MinIO:
            href: https://minio.example.com
            description: Object storage
            weight: 10
"#;

    #[test]
    fn manifest_is_valid() {
        let m = palantarr_sdk::testing::sound_manifest(&Homepage::default(), ID);
        assert_eq!(m.offers.len(), 1);
        assert_eq!(m.offers[0].capability, "dashboard.tiles");
    }

    #[test]
    fn parses_real_homepage_services_yaml_and_nested_subgroups() {
        let defaults = vec!["members".to_string()];
        let tiles = parse_services_yaml(REAL_HOMEPAGE_YAML, &defaults).unwrap();
        assert_eq!(tiles.len(), 3);

        assert_eq!(tiles[0].group, "Media");
        assert_eq!(tiles[0].name, "Jellyfin");
        assert_eq!(tiles[0].url.as_deref(), Some("https://jellyfin.example.com"));
        assert_eq!(tiles[0].icon.as_deref(), Some("jellyfin.png"));
        assert_eq!(tiles[0].allowed_groups, vec!["members"]);
        assert_eq!(tiles[0].stats[0].value, "jellyfin");
        assert_eq!(tiles[0].source, "homepage");

        assert_eq!(tiles[1].name, "Sonarr");
        assert_eq!(tiles[1].allowed_groups, vec!["admins", "family"]);

        assert_eq!(tiles[2].group, "Infrastructure / Storage");
        assert_eq!(tiles[2].name, "MinIO");
        assert_eq!(tiles[2].order, Some(10));
    }

    #[test]
    fn rejects_invalid_services_yaml() {
        assert!(parse_services_yaml("not: a: sequence", &[]).is_err());
        assert!(parse_services_yaml("key: value", &[]).is_err());
    }

    #[test]
    fn parses_gethomepage_annotations() {
        let mut ann = BTreeMap::new();
        ann.insert("gethomepage.dev/enabled".into(), "true".into());
        ann.insert("gethomepage.dev/name".into(), "Grafana".into());
        ann.insert("gethomepage.dev/group".into(), "Monitoring".into());
        ann.insert("gethomepage.dev/description".into(), "Cluster metrics".into());
        ann.insert("gethomepage.dev/icon".into(), "grafana.svg".into());
        ann.insert("gethomepage.dev/weight".into(), "5".into());
        ann.insert("gethomepage.dev/groups".into(), "admins, ops".into());

        let tile = parse_homepage_annotations(&ann, "monitoring/grafana", "grafana", Some("https://grafana.example"))
            .expect("enabled annotation should produce tile");
        assert_eq!(tile.name, "Grafana");
        assert_eq!(tile.group, "Monitoring");
        assert_eq!(tile.url.as_deref(), Some("https://grafana.example"));
        assert_eq!(tile.order, Some(5));
        assert_eq!(tile.allowed_groups, vec!["admins", "ops"]);

        ann.insert("gethomepage.dev/enabled".into(), "false".into());
        assert!(parse_homepage_annotations(&ann, "x", "x", None).is_none());
    }
}
