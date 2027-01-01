//! palantarr-plugin-dashboard: Services, a group-scoped board of links to
//! services, from manual admin-configured tiles and brokered
//! `dashboard.tiles` providers, with a premade Custom frontend.

use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, BrokerRequest, BrokerResponse, DashboardTile, DashboardTiles, Doc, Failure, Fill, FillContext,
    FillData, FrontendViewRef, ImageSize, Manifest, NeededCapability, PremadeFrontend, Section, Setting, SettingKind,
    Tone, Ui, View, http, outbound, relay,
    runtime::{Caller, Expect, Host, HostError, ImageResponse, Plugin, PluginError, UiFile, caller, host, settings},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod icons;

pub const ID: &str = "dashboard";
const CONFIG_COLLECTION: &str = "dashboard";
const CONFIG_KEY: &str = "board";
/// What the board names when the broker itself failed: no plugin.
const BROKER: &str = "palantarr";
/// The view, its frontend and its Home widget: what it shows is services.
const NAME: &str = "Services";
const VIEW: &str = "services";
const SUMMARY: &str = "services-summary";
const VIEW_LINK: &str = "#view?plugin=dashboard&id=services";

const GRID_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='3' y='3' width='7' height='7' rx='1'/%3E%3Crect x='14' y='3' width='7' height='7' rx='1'/%3E%3Crect x='14' y='14' width='7' height='7' rx='1'/%3E%3Crect x='3' y='14' width='7' height='7' rx='1'/%3E%3C/svg%3E";

/// A tile as the board shows it: `admin_preview` when an admin sees one
/// outside their own groups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardTile {
    #[serde(flatten)]
    pub tile: DashboardTile,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin_preview: bool,
}

/// Admin-managed group metadata (for custom ordering and descriptions).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Admin-managed manual service tile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualTile {
    pub id: String,
    pub group: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub allowed_groups: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(default)]
    pub ping: bool,
}

/// Persisted admin configuration for the Dashboard plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardConfig {
    #[serde(default)]
    pub groups: Vec<TileGroup>,
    #[serde(default)]
    pub tiles: Vec<ManualTile>,
}

/// Grouped section returned by `GET /v1/app/board`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardSection {
    pub name: String,
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub tiles: Vec<BoardTile>,
}

/// A plugin offering `dashboard.tiles`, as the broker found it: how many
/// tiles it gave, or why it gave none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileSource {
    pub plugin: String,
    pub tiles: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The board assembled: its sections, what failed beside them, and the
/// plugins that add tiles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Board {
    pub sections: Vec<BoardSection>,
    pub failures: Vec<Failure>,
    pub sources: Vec<TileSource>,
}

#[derive(Deserialize)]
struct DeleteById {
    id: String,
}

/// Dashboard plugin.
#[derive(Clone, Default)]
pub struct Dashboard {
    /// Pings a tile's link, wherever an admin's services live.
    http: http::Client,
    /// Fetches a tile's icon, as far as whoever gave it may reach.
    icons: icons::Fetchers,
}

fn the_host() -> Result<Host, PluginError> {
    host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

pub fn is_admin(c: &Caller) -> bool {
    c.may("admin") || c.may("manage_plugins")
}

pub fn caller_groups(c: &Caller) -> Vec<String> {
    c.group.split(',').map(str::trim).filter(|g| !g.is_empty()).map(str::to_owned).collect()
}

fn require_caller() -> Result<Caller, PluginError> {
    caller().ok_or_else(|| PluginError::Forbidden("sign in to view services".into()))
}

fn require_admin() -> Result<Caller, PluginError> {
    let c = require_caller()?;
    if is_admin(&c) { Ok(c) } else { Err(PluginError::Forbidden("admin permission required".into())) }
}

/// Returns `true` if `allowed_groups` permits a user belonging to `user_groups`.
pub fn tile_matches_groups(allowed_groups: &[String], user_groups: &[String]) -> bool {
    if allowed_groups.is_empty() {
        return true;
    }
    allowed_groups.iter().any(|allowed| user_groups.iter().any(|ug| ug.eq_ignore_ascii_case(allowed)))
}

/// Merges manual tiles + brokered `dashboard.tiles` answers, filters strictly by
/// caller groups (with `admin_preview` for admins), and groups/sorts the board.
pub fn assemble_board(
    config: &BoardConfig,
    manual_resolved: Vec<DashboardTile>,
    broker: Option<BrokerResponse>,
    user_groups: &[String],
    admin: bool,
) -> Board {
    let mut all_tiles = manual_resolved;
    let mut failures = Vec::new();
    let mut sources = Vec::new();

    if let Some(resp) = broker {
        failures = resp.failures;
        for ans in resp.answers {
            match serde_json::from_value::<DashboardTiles>(ans.payload) {
                Ok(parsed) => {
                    sources.push(TileSource { plugin: ans.plugin.clone(), tiles: parsed.tiles.len(), error: None });
                    for mut tile in parsed.tiles {
                        tile.icon = tile.icon.and_then(|i| icons::served(&i, &tile.id, Some(&ans.plugin)));
                        if tile.source.trim().is_empty() {
                            tile.source = ans.plugin.clone();
                        }
                        all_tiles.push(tile);
                    }
                }
                Err(e) => {
                    failures.push(Failure::new(ans.plugin, format!("invalid dashboard.tiles payload: {e}")));
                }
            }
        }
        let gave_none = failures.iter().filter(|f| f.plugin != BROKER);
        sources.extend(gave_none.map(|f| TileSource {
            plugin: f.plugin.clone(),
            tiles: 0,
            error: Some(f.error.clone()),
        }));
        sources.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    }

    // Strict group filtering.
    let mut visible = Vec::new();
    for tile in all_tiles {
        if tile_matches_groups(&tile.allowed_groups, user_groups) {
            visible.push(BoardTile { tile, admin_preview: false });
        } else if admin {
            visible.push(BoardTile { tile, admin_preview: true });
        }
    }

    // Group metadata index (case-insensitive name match).
    let group_meta: HashMap<String, &TileGroup> =
        config.groups.iter().map(|g| (g.name.to_ascii_lowercase(), g)).collect();

    let mut grouped: BTreeMap<String, Vec<BoardTile>> = BTreeMap::new();
    for tile in visible {
        let group = tile.tile.group.trim();
        let gname = if group.is_empty() { "Services".to_owned() } else { group.to_owned() };
        grouped.entry(gname).or_default().push(tile);
    }

    let mut sections: Vec<BoardSection> = grouped
        .into_iter()
        .map(|(name, mut tiles)| {
            tiles.sort_by(|a, b| {
                let (a, b) = (&a.tile, &b.tile);
                a.order
                    .unwrap_or(1000)
                    .cmp(&b.order.unwrap_or(1000))
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let meta = group_meta.get(&name.to_ascii_lowercase());
            BoardSection {
                name,
                order: meta.map(|m| m.order).unwrap_or(1000),
                description: meta.and_then(|m| m.description.clone()),
                tiles,
            }
        })
        .collect();

    sections.sort_by(|a, b| {
        a.order.cmp(&b.order).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    Board { sections, failures, sources }
}

/// A request's JSON body as a `T`; `what` names it when it isn't one.
fn body_of<T: serde::de::DeserializeOwned>(body: Option<Value>, what: &str) -> Result<T, PluginError> {
    let body = body.ok_or_else(|| PluginError::BadRequest("JSON body required".into()))?;
    serde_json::from_value(body).map_err(|e| PluginError::BadRequest(format!("invalid {what}: {e}")))
}

/// `one` in `all` in place of the one with its `id`, else added.
fn upsert<T>(all: &mut Vec<T>, one: T, id: impl Fn(&T) -> &str) {
    match all.iter_mut().find(|t| id(t) == id(&one)) {
        Some(existing) => *existing = one,
        None => all.push(one),
    }
}

impl Dashboard {
    async fn load_config(h: &Host) -> Result<BoardConfig, PluginError> {
        let doc = h.store().get::<BoardConfig>(CONFIG_COLLECTION, CONFIG_KEY).await.map_err(PluginError::upstream)?;
        Ok(doc.map(|d| d.value).unwrap_or_default())
    }

    async fn save_config(h: &Host, cfg: &BoardConfig) -> Result<(), PluginError> {
        let _ = h.store().put(CONFIG_COLLECTION, CONFIG_KEY, cfg, Expect::Any).await.map_err(PluginError::upstream)?;
        Ok(())
    }

    /// The board as the caller sees it; an admin's with the manual tiles
    /// and groups to edit.
    async fn board(&self) -> Result<Value, PluginError> {
        let c = require_caller()?;
        let admin = is_admin(&c);
        let (cfg, board) = self.fetch_board(&caller_groups(&c), admin).await?;
        let total_tiles: usize = board.sections.iter().map(|s| s.tiles.len()).sum();
        Ok(json!({
            "title": settings().text("title"),
            "groups": board.sections,
            "failures": board.failures,
            "sources": if admin { board.sources } else { vec![] },
            "is_admin": admin,
            "caller_groups": caller_groups(&c),
            "total_tiles": total_tiles,
            "manual_tiles": if admin { cfg.tiles } else { vec![] },
            "manual_groups": if admin { cfg.groups } else { vec![] },
        }))
    }

    /// The board's configuration changed by `change` and kept: as kept.
    async fn edit_config(change: impl FnOnce(&mut BoardConfig)) -> Result<Value, PluginError> {
        let h = the_host()?;
        let mut cfg = Self::load_config(&h).await?;
        change(&mut cfg);
        Self::save_config(&h, &cfg).await?;
        Ok(json!(cfg))
    }

    /// Each tile, its URL pinged if it asks: every ping at once.
    async fn resolve_manual_tiles(&self, tiles: &[ManualTile]) -> Vec<DashboardTile> {
        futures::future::join_all(tiles.iter().map(|t| async move {
            let (status, status_text) = if t.ping {
                if let Some(url) = t.url.as_deref() {
                    self.ping_url(url).await
                } else {
                    (Some("unknown".into()), Some("no URL".into()))
                }
            } else {
                (None, None)
            };
            DashboardTile {
                id: t.id.clone(),
                group: t.group.clone(),
                name: t.name.clone(),
                url: t.url.clone(),
                description: t.description.clone(),
                icon: t.icon.as_deref().and_then(|i| icons::served(i, &t.id, None)),
                status,
                status_text,
                stats: vec![],
                allowed_groups: t.allowed_groups.clone(),
                source: "manual".into(),
                order: t.order,
            }
        }))
        .await
    }

    /// The icon on the web of the tile `tile` names, as the caller sees
    /// it: none when there's no such tile, it isn't theirs to see, or its
    /// icon is no web address.
    async fn icon_of(&self, tile: &icons::Tile) -> Result<Option<String>, PluginError> {
        let c = require_caller()?;
        let h = the_host()?;
        let found = match tile {
            icons::Tile::Manual(id) => {
                let cfg = Self::load_config(&h).await?;
                cfg.tiles.into_iter().find(|t| t.id == *id).map(|t| (t.allowed_groups, t.icon))
            }
            icons::Tile::Provided { plugin, id } => {
                let asked = BrokerRequest::new(service::DASHBOARD_TILES)
                    .plugin(plugin)
                    .payload(json!({ "groups": caller_groups(&c) }));
                let answered = h.call_capability(&asked).await?;
                let theirs = answered.answers.into_iter().filter(|a| a.plugin == *plugin);
                let tiles = theirs.filter_map(|a| serde_json::from_value::<DashboardTiles>(a.payload).ok());
                tiles.flat_map(|t| t.tiles).find(|t| t.id == *id).map(|t| (t.allowed_groups, t.icon))
            }
        };
        let seen = found.filter(|(allowed, _)| is_admin(&c) || tile_matches_groups(allowed, &caller_groups(&c)));
        Ok(seen.and_then(|(_, icon)| icon).filter(|i| outbound::http_scheme(i.trim()).is_some()))
    }

    async fn ping_url(&self, url: &str) -> (Option<String>, Option<String>) {
        match self.http.get(url).send().await {
            Ok(resp) => {
                let code = resp.status();
                if (200..400).contains(&code) {
                    (Some("up".into()), Some(format!("HTTP {code}")))
                } else {
                    (Some("degraded".into()), Some(format!("HTTP {code}")))
                }
            }
            Err(_) => (Some("down".into()), Some("unreachable".into())),
        }
    }

    /// The board for a viewer in `groups`: its tiles, and what failed
    /// beside them, the server's broker included.
    async fn fetch_board(&self, groups: &[String], admin: bool) -> Result<(BoardConfig, Board), PluginError> {
        let (cfg, broker) = if let Some(h) = host() {
            let cfg = Self::load_config(&h).await?;
            let asked = BrokerRequest::new(service::DASHBOARD_TILES).payload(json!({ "groups": groups }));
            // Not yet approved to ask is the admin's to fix, not a source
            // that failed: refused as that permission, so the app offers it.
            let broker = match h.call_capability(&asked).await {
                Ok(answered) => answered,
                Err(e @ HostError::PermissionDenied { .. }) => return Err(e.into()),
                Err(e) => BrokerResponse {
                    answers: vec![],
                    failures: vec![Failure::new(BROKER, format!("dashboard.tiles: {e}"))],
                },
            };
            (cfg, Some(broker))
        } else {
            (BoardConfig::default(), None)
        };
        let manual = self.resolve_manual_tiles(&cfg.tiles).await;
        let board = assemble_board(&cfg, manual, broker, groups, admin);
        Ok((cfg, board))
    }
}

fn validate_manual_tile(mut tile: ManualTile) -> Result<ManualTile, PluginError> {
    tile.name = tile.name.trim().to_owned();
    tile.group = tile.group.trim().to_owned();
    if tile.name.is_empty() {
        return Err(PluginError::BadRequest("tile name is required".into()));
    }
    if tile.group.is_empty() {
        tile.group = "Services".into();
    }
    if let Some(u) = tile.url.as_deref() {
        let trimmed = u.trim();
        if trimmed.is_empty() {
            tile.url = None;
        } else {
            if trimmed.contains('\r') || trimmed.contains('\n') || trimmed.contains('\0') {
                return Err(PluginError::BadRequest("tile url must not contain newlines or control characters".into()));
            }
            let lower = trimmed.to_ascii_lowercase();
            if !lower.starts_with("http://") && !lower.starts_with("https://") {
                return Err(PluginError::BadRequest("tile url must use http:// or https://".into()));
            }
            tile.url = Some(trimmed.to_owned());
        }
    }
    tile.icon = tile.icon.map(|i| i.trim().to_owned()).filter(|i| !i.is_empty());
    if let Some(why) = tile.icon.as_deref().and_then(icons::refused) {
        return Err(PluginError::BadRequest(why));
    }
    tile.allowed_groups =
        tile.allowed_groups.into_iter().map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()).collect();
    if tile.id.trim().is_empty() {
        tile.id = slug_id(&format!("manual-{}-{}", tile.group, tile.name));
    } else {
        tile.id = slug_id(&tile.id);
    }
    Ok(tile)
}

fn validate_group(mut group: TileGroup) -> Result<TileGroup, PluginError> {
    group.name = group.name.trim().to_owned();
    if group.name.is_empty() {
        return Err(PluginError::BadRequest("group name is required".into()));
    }
    if group.id.trim().is_empty() {
        group.id = slug_id(&group.name);
    } else {
        group.id = slug_id(&group.id);
    }
    Ok(group)
}

fn slug_id(raw: &str) -> String {
    palantarr_sdk::payloads::tile_id(raw, "item")
}

#[async_trait]
impl Plugin for Dashboard {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            name: NAME.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: VIEW.into(),
                label: NAME.into(),
                icon: Some(GRID_ICON.into()),
                section: Section::Activity,
                order: 5,
                ui: Ui { module: "dashboard.js".into(), element: "palantarr-dashboard".into() },
                needs: Some("browse".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            fills: vec![Fill::stat(SUMMARY, NAME, 8)],
            needs: vec![
                NeededCapability::new(service::DASHBOARD_TILES)
                    .reason("Aggregate service tiles from the plugins that offer them."),
            ],
            frontends: vec![PremadeFrontend {
                id: VIEW.into(),
                name: NAME.into(),
                description: Some("Links to your services, per group, with no sidebar.".into()),
                default_slug: VIEW.into(),
                views: vec![FrontendViewRef { plugin: ID.into(), view: VIEW.into() }],
                widgets: vec![],
                allow_search: false,
                hide_sidebar: true,
                ..Default::default()
            }],
            settings: vec![
                Setting::new("title", "Heading", SettingKind::Text)
                    .example("Homelab Services")
                    .describe("A heading above the tiles. None by default: the page is headed Services."),
            ],
            docs: vec![
                Doc::operating(NAME, "Links to your services, grouped by section."),
                Doc::administering(NAME, "Manual tiles and groups, who sees them, and the premade Services frontend."),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "dashboard.js" => Some(UiFile::module(include_str!("../ui/dashboard.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();

    /// Tile icons: a provider's own relayed; one on the web, named by its
    /// tile, fetched.
    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        if relay::Relayed::parse(reference).is_some() {
            return relay::image(reference, size, &[service::DASHBOARD_TILES]).await;
        }
        let Some(tile) = icons::Tile::named(reference) else {
            return Ok(None);
        };
        match self.icon_of(&tile).await? {
            Some(icon) => self.icons.fetch(&tile, icon.trim()).await,
            None => Ok(None),
        }
    }

    async fn fill(&self, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != SUMMARY {
            return Err(PluginError::Unsupported);
        }
        let c = match caller() {
            Some(c) => c,
            None => {
                return Ok(FillData::Stat {
                    value: "0".into(),
                    caption: Some("service tiles".into()),
                    tone: None,
                    link: Some(VIEW_LINK.into()),
                });
            }
        };
        let sections = self.fetch_board(&caller_groups(&c), is_admin(&c)).await?.1.sections;
        let mut total = 0usize;
        let mut down = 0usize;
        let mut degraded = 0usize;
        for sec in &sections {
            for t in &sec.tiles {
                total += 1;
                match t.tile.status.as_deref() {
                    Some("down") => down += 1,
                    Some("degraded") => degraded += 1,
                    _ => {}
                }
            }
        }
        let (caption, tone) = if down > 0 {
            (Some(format!("{down} down · {} groups", sections.len())), Some(Tone::Err))
        } else if degraded > 0 {
            (Some(format!("{degraded} degraded · {} groups", sections.len())), Some(Tone::Warn))
        } else {
            (Some(format!("{} group{}", sections.len(), if sections.len() == 1 { "" } else { "s" })), Some(Tone::Ok))
        };
        Ok(FillData::Stat { value: total.to_string(), caption, tone, link: Some(VIEW_LINK.into()) })
    }

    async fn app(&self, req: AppRequest) -> Result<Value, PluginError> {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "board") => self.board().await,
            ("GET", "tiles") => {
                require_admin()?;
                Ok(json!(Self::load_config(&the_host()?).await?))
            }
            ("POST", "tiles") => {
                require_admin()?;
                let tile = validate_manual_tile(body_of(req.body, "tile")?)?;
                Self::edit_config(|cfg| upsert(&mut cfg.tiles, tile, |t| &t.id)).await
            }
            ("POST", "tiles/delete") => {
                require_admin()?;
                let del: DeleteById = body_of(req.body, "body")?;
                Self::edit_config(|cfg| cfg.tiles.retain(|t| t.id != del.id)).await
            }
            ("POST", "groups") => {
                require_admin()?;
                let group = validate_group(body_of(req.body, "group")?)?;
                Self::edit_config(|cfg| upsert(&mut cfg.groups, group, |g| &g.id)).await
            }
            ("POST", "groups/delete") => {
                require_admin()?;
                let del: DeleteById = body_of(req.body, "body")?;
                Self::edit_config(|cfg| cfg.groups.retain(|g| g.id != del.id)).await
            }
            _ => Err(PluginError::BadRequest(format!("no route {} {}", req.method, req.path))),
        }
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Dashboard, Dashboard::default());

#[cfg(test)]
mod tests {
    use palantarr_sdk::BrokerAnswer;

    use super::*;

    #[tokio::test]
    async fn tiles_are_pinged_side_by_side() {
        use palantarr_sdk::testing::{Answer, Upstream};
        // Answers only once both pings have arrived: one at a time, the first waits out.
        let both = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let up = Upstream::serving(move |_| {
            let both = both.clone();
            async move {
                match tokio::time::timeout(palantarr_sdk::testing::COMES_IN, both.wait()).await {
                    Ok(_) => Answer::json(json!({})),
                    Err(_) => Answer::json(json!({})).with_status(503),
                }
            }
        })
        .await;
        let tile = |id: &str| ManualTile {
            id: id.into(),
            group: "g".into(),
            name: id.into(),
            url: Some(format!("{}/{id}", up.url())),
            ping: true,
            ..Default::default()
        };
        let got = Dashboard::default().resolve_manual_tiles(&[tile("a"), tile("b")]).await;
        let seen: Vec<_> = got.iter().map(|t| (t.id.as_str(), t.status.as_deref())).collect();
        assert_eq!(seen, [("a", Some("up")), ("b", Some("up"))]);
    }

    #[tokio::test]
    async fn each_tiles_icon_is_handed_out_as_one_a_framed_screen_can_show() {
        let manual = ManualTile {
            id: "m".into(),
            group: "g".into(),
            name: "Manual".into(),
            icon: Some("https://icons.example/m.png".into()),
            ..Default::default()
        };
        let resolved = Dashboard::default().resolve_manual_tiles(&[manual]).await;
        let broker = BrokerResponse {
            answers: vec![BrokerAnswer {
                plugin: "rack".into(),
                payload: json!({ "tiles": [
                    { "id": "a", "group": "g", "name": "A", "icon": "plugin-image:icons/a.png", "source": "links" },
                    { "id": "b", "group": "g", "name": "B", "icon": "data:image/png;base64,AA==" },
                    { "id": "c", "group": "g", "name": "C", "icon": "javascript:alert(1)" }
                ] }),
            }],
            failures: vec![],
        };
        let board = assemble_board(&BoardConfig::default(), resolved, Some(broker), &[], false);
        let icons: Vec<_> =
            board.sections[0].tiles.iter().map(|t| (t.tile.name.as_str(), t.tile.icon.as_deref())).collect();
        let [a, b, c, (_, Some(fetched))] = icons[..] else { panic!("{icons:?}") };
        assert_eq!(
            [a, b, c],
            [
                ("A", Some("/api/v1/plugins/dashboard/images/relay/dashboard.tiles/-/rack/icons/a.png")),
                ("B", Some("data:image/png;base64,AA==")),
                ("C", None),
            ]
        );
        // The manual tile's, named by the tile (`bQ` is `m`), not its address.
        let reference = fetched.strip_prefix("/api/v1/plugins/dashboard/images/").unwrap();
        assert!(reference.starts_with("icon/manual/bQ/"), "{fetched}");
        assert_eq!(icons::Tile::named(reference), Some(icons::Tile::Manual("m".into())));
    }

    #[test]
    fn it_is_called_services_wherever_it_shows() {
        let m = Dashboard::default().manifest();
        assert_eq!(m.name, "Services");
        assert_eq!((m.views[0].id.as_str(), m.views[0].label.as_str()), ("services", "Services"));
        assert_eq!((m.fills[0].id.as_str(), m.fills[0].label.as_str()), ("services-summary", "Services"));
        let frontend = &m.frontends[0];
        assert_eq!(
            (frontend.id.as_str(), frontend.name.as_str(), frontend.default_slug.as_str()),
            ("services", "Services", "services")
        );
        assert!(m.docs.iter().all(|d| d.label == "Services"), "{:?}", m.docs);
        // The page's head names it: a heading of its own only when one is set.
        let title = m.settings.iter().find(|s| s.id == "title").unwrap();
        assert_eq!(title.default, None);
    }

    #[test]
    fn an_admin_is_told_which_plugins_add_tiles_and_why_one_gave_none() {
        let broker = BrokerResponse {
            answers: vec![
                BrokerAnswer { plugin: "rack".into(), payload: json!({ "tiles": [] }) },
                BrokerAnswer {
                    plugin: "links-board".into(),
                    payload: json!({ "tiles": [
                        { "id": "a", "group": "Media", "name": "A" },
                        { "id": "b", "group": "Media", "name": "B", "allowed_groups": ["admins"] }
                    ] }),
                },
                BrokerAnswer { plugin: "garbled".into(), payload: json!({ "tiles": 7 }) },
            ],
            failures: vec![
                Failure::new("containers", "not configured: Proxy URL (set PALANTARR_CONTAINERS_URL, or in Settings)"),
                Failure::new(BROKER, "dashboard.tiles: the server is down"),
            ],
        };
        let board = assemble_board(&BoardConfig::default(), vec![], Some(broker), &["family".into()], false);
        let source = |plugin: &str, tiles: usize, error: Option<&str>| TileSource {
            plugin: plugin.into(),
            tiles,
            error: error.map(str::to_owned),
        };
        // Each by id; the broker itself is no plugin, only a failure.
        assert_eq!(
            board.sources,
            [
                source(
                    "containers",
                    0,
                    Some("not configured: Proxy URL (set PALANTARR_CONTAINERS_URL, or in Settings)")
                ),
                source(
                    "garbled",
                    0,
                    Some("invalid dashboard.tiles payload: invalid type: integer `7`, expected a sequence")
                ),
                source("links-board", 2, None),
                source("rack", 0, None),
            ]
        );
        assert_eq!(board.failures.len(), 3, "{:?}", board.failures);
    }

    #[test]
    fn manifest_validates_with_premade_frontend_and_ui() {
        let p = Dashboard::default();
        let m = p.manifest();
        assert_eq!(m.id, ID);
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.views.len(), 1);
        // Tiles come through `dashboard.tiles`, not fills: no slot to fill.
        assert!(m.slots.is_empty(), "{:?}", m.slots);
        assert_eq!(m.needs.len(), 1);
        assert_eq!(m.needs[0].capability, "dashboard.tiles");
        assert!(!m.needs[0].required, "the admin's own tiles do without");
        assert_eq!(m.frontends.len(), 1);
        assert_eq!(m.frontends[0].default_slug, "services");
        assert!(p.ui_file("dashboard.js").is_some());
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn tiles_not_yet_approved_are_refused_as_that_permission_not_blamed_on_a_source() {
        let server = palantarr_sdk::testing::FakeServer::start().await;
        server.refuse_broker("dashboard.tiles");
        let got = server.within(Dashboard::default().fetch_board(&["family".into()], false)).await;
        assert!(
            matches!(&got, Err(PluginError::PermissionDenied { permission, .. }) if permission == "dashboard.tiles"),
            "{:?}",
            got.map(|(_, board)| board.failures)
        );
    }

    #[tokio::test]
    async fn a_broker_that_fails_is_a_failure_beside_the_board() {
        let server = palantarr_sdk::testing::FakeServer::start().await;
        server.answer_broker(|_| Err("the server is down".into()));
        let (_, board) = server.within(Dashboard::default().fetch_board(&["family".into()], false)).await.unwrap();
        assert!(board.sections.is_empty());
        assert_eq!(board.failures.len(), 1, "{:?}", board.failures);
        assert!(board.failures[0].error.contains("the server is down"), "{:?}", board.failures);
        assert!(board.sources.is_empty(), "{:?}", board.sources);
    }

    #[test]
    fn assemble_board_filters_groups_sorts_and_reports_partial_failures() {
        let cfg = BoardConfig {
            groups: vec![
                TileGroup { id: "media".into(), name: "Media".into(), order: 1, description: Some("Streaming".into()) },
                TileGroup { id: "infra".into(), name: "Infra".into(), order: 2, description: None },
            ],
            tiles: vec![],
        };
        let manual = vec![DashboardTile {
            id: "m1".into(),
            group: "Infra".into(),
            name: "Proxmox".into(),
            url: Some("https://pve.example".into()),
            description: None,
            icon: None,
            status: Some("up".into()),
            status_text: None,
            stats: vec![],
            allowed_groups: vec!["admins".into()],
            source: "manual".into(),
            order: Some(1),
        }];
        let broker = BrokerResponse {
            answers: vec![BrokerAnswer {
                plugin: "links-board".into(),
                payload: json!({
                    "tiles": [
                        {
                            "id": "h1",
                            "group": "Media",
                            "name": "Player",
                            "url": "https://player.example",
                            "allowed_groups": ["family", "admins"],
                            "source": "links",
                            "order": 2
                        },
                        {
                            "id": "h2",
                            "group": "Media",
                            "name": "Listening",
                            "url": "https://abs.example",
                            "source": "links",
                            "order": 1
                        }
                    ]
                }),
            }],
            failures: vec![Failure::new("docker-integration", "proxy unreachable")],
        };

        // Non-admin in group "family" sees Media tiles (both unrestricted + family), NOT Proxmox.
        let Board { sections, failures, .. } =
            assemble_board(&cfg, manual.clone(), Some(broker.clone()), &["family".into()], false);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].plugin, "docker-integration");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].name, "Media");
        assert_eq!(sections[0].tiles.len(), 2);
        assert_eq!(sections[0].tiles[0].tile.name, "Listening"); // order 1 before order 2
        assert_eq!(sections[0].tiles[1].tile.name, "Player");

        // Admin in group "family" sees all tiles; Proxmox is marked admin_preview=true.
        let admin_sections = assemble_board(&cfg, manual, Some(broker), &["family".into()], true).sections;
        assert_eq!(admin_sections.len(), 2);
        assert_eq!(admin_sections[0].name, "Media");
        assert_eq!(admin_sections[1].name, "Infra");
        assert!(admin_sections[1].tiles[0].admin_preview);
    }
}
