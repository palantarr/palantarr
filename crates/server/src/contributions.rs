//! What the live plugins add to the app beyond media: views (sidebar entries
//! with their UI) and fills (contributions to slots), merged and in the
//! order the app shows them. The core places them; it never knows what they
//! do.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_api::SidebarGroupView;
use palantarr_sdk::{
    Dataset, DatasetRows, Doc, Fill, FillContent, FillData, FillKind, FromPlugin, ListItem, ListedItem, PluginReport,
    PolicyItem, SHELL_SLOTS, Section, View, Viewer, ViewerOpen,
};
use serde::{Deserialize, Serialize};

use crate::{
    accounts::Accounts,
    api::{AppState, error},
    auth::User,
    media::{self, Who},
    registry::Plugin,
    users::{Can, ToBrowse},
};

/// A slot, and who offers it: [`SHELL`] for the app's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotView {
    pub id: String,
    pub owner: String,
    pub label: String,
    pub accepts: Vec<FillKind>,
}

/// The owner the shell's own slots are listed under.
pub const SHELL: &str = "shell";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contributions {
    /// By section (main, then admin), then order, then label: of plugins
    /// set up.
    pub views: Vec<FromPlugin<View>>,
    /// Plugin-declared sidebar groups with at least one visible view, by section, order, label.
    pub sidebar_groups: Vec<SidebarGroupView>,
    /// Resolved group attachment per visible view: `"<plugin>:<view_id>" -> "<owner_plugin>:<group_id>"`.
    pub view_groups: BTreeMap<String, String>,
    /// The shell's, then the live plugins', by id.
    pub slots: Vec<SlotView>,
    /// By slot, then order, then label, each `item.*` fill with the media
    /// types it's for resolved. A fill whose slot no live plugin offers, or
    /// whose plugin isn't set up, is left out until it is.
    pub fills: Vec<FromPlugin<Fill>>,
    /// Documentation pages contributed by live plugins, by plugin id (in each
    /// plugin's declared order).
    pub docs: Vec<FromPlugin<Doc>>,
    /// Structured tabular datasets contributed by live plugins set up, for
    /// Reports.
    pub datasets: Vec<FromPlugin<Dataset>>,
    /// Canned report templates contributed by live plugins, for Reports.
    pub reports: Vec<FromPlugin<PluginReport>>,
    /// Media viewers contributed by live plugins set up, matched against item asset content types.
    pub viewers: Vec<FromPlugin<Viewer>>,
    /// The plugins whose screens run in the app, not framed: built-in ones.
    pub in_app: Vec<String>,
    /// The viewers whose threads an admin approved, each `"<plugin>:<id>"`.
    pub threads: Vec<String>,
    /// The origins a signed (or built-in) plugin's screens may reach, by
    /// plugin: a framed screen's network. Never an unsigned plugin's.
    pub connect: BTreeMap<String, Vec<String>>,
}

/// Plugin ids forced in-app by `PALANTARR_IN_APP_PLUGINS` (local dev convenience).
pub fn env_in_app_plugins() -> std::collections::BTreeSet<String> {
    std::env::var("PALANTARR_IN_APP_PLUGINS")
        .ok()
        .map(|v| v.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The contributions of `live` (the plugins that are on) that `user` may
/// see (see `View::needs`), resolving `in_app` screens from built-ins,
/// verified cosign signatures, admin per-plugin trust overrides, and
/// `PALANTARR_IN_APP_PLUGINS`.
pub fn contributions_with_trust(
    live: Vec<Arc<Plugin>>,
    user: &User,
    stored: &crate::trust::Stored,
    trust: &crate::trust::Trust,
) -> Contributions {
    let row = |id: &str| stored.of(id);
    let may = |needs: &Option<String>| needs.as_deref().is_none_or(|n| user.may(n));
    let slots = slots(&live);
    let declared_groups = declared_groups(&live);

    let mut views = vec![];
    let mut view_groups: BTreeMap<String, String> = BTreeMap::new();
    let mut non_empty_groups: HashSet<String> = HashSet::new();
    let mut fills = vec![];
    let mut docs = vec![];
    let mut datasets = vec![];
    let mut reports = vec![];
    let mut viewers = vec![];
    let mut in_app: Vec<String> = live
        .iter()
        .filter(|p| trust.in_app(&p.manifest.id, row(&p.manifest.id)))
        .map(|p| p.manifest.id.clone())
        .collect();
    in_app.sort();
    let connect: BTreeMap<String, Vec<String>> = live
        .iter()
        .filter(|p| !p.manifest.connect.is_empty())
        .filter(|p| trust.trusted_signer(row(&p.manifest.id)))
        .map(|p| {
            let origins = p.manifest.connect.iter().filter(|o| palantarr_sdk::is_https_origin(o)).cloned().collect();
            (p.manifest.id.clone(), origins)
        })
        .collect();
    for p in live {
        let plugin = p.manifest.id.clone();
        let own_group_for_view = own_group_for_view(&p);
        // A plugin not set up yet has nothing to show but how to set it up
        // (its docs), as media calls skip it.
        let set_up = p.unconfigured().is_none();
        for mut v in p.manifest.views.iter().filter(|v| set_up && may(&v.needs)).cloned() {
            if v.section == Section::Unknown {
                v.section = Section::Main;
            }
            if let Some(target_gid) = own_group_for_view.get(&v.id)
                && let Some(group) = declared_groups.get(target_gid)
                && (group.plugin == plugin || group.shareable)
            {
                view_groups.insert(format!("{plugin}:{}", v.id), target_gid.clone());
                if !v.unlisted {
                    non_empty_groups.insert(target_gid.clone());
                }
            }
            views.push(FromPlugin { plugin: plugin.clone(), item: v });
        }
        for mut f in p.manifest.fills.iter().filter(|f| set_up && may(&f.needs)).cloned() {
            let Some(slot) = slots.iter().find(|s| s.id == f.slot) else { continue };
            let kind = f.content.kind();
            if kind == FillKind::Unknown || !slot.accepts.contains(&kind) {
                continue;
            }
            f.media_types = f.media_types_for(&p.manifest.media_types);
            fills.push(FromPlugin { plugin: plugin.clone(), item: f });
        }
        for d in p.manifest.docs.iter().filter(|d| may(&d.needs)).cloned() {
            docs.push(FromPlugin { plugin: plugin.clone(), item: d });
        }
        for ds in p.manifest.datasets.iter().filter(|d| set_up && may(&d.needs)).cloned() {
            datasets.push(FromPlugin { plugin: plugin.clone(), item: ds });
        }
        for r in p.manifest.reports.iter().filter(|r| set_up && may(&r.needs)).cloned() {
            reports.push(FromPlugin { plugin: plugin.clone(), item: r });
        }
        for v in p.manifest.viewers.iter().filter(|v| set_up && may(&v.needs)).cloned() {
            viewers.push(FromPlugin { plugin: plugin.clone(), item: v });
        }
    }
    let sidebar_groups = declared_groups.into_values().filter(|g| non_empty_groups.contains(&g.id)).collect();
    let mut contributions = Contributions {
        views,
        sidebar_groups,
        view_groups,
        slots,
        fills,
        docs,
        datasets,
        reports,
        viewers,
        in_app,
        threads: vec![],
        connect,
    };
    contributions.sort();
    contributions
}

/// The shell's slots, then the live plugins', by id.
fn slots(live: &[Arc<Plugin>]) -> Vec<SlotView> {
    let mut slots: Vec<SlotView> = SHELL_SLOTS
        .iter()
        .map(|(id, accepts)| SlotView {
            id: (*id).into(),
            owner: SHELL.into(),
            label: (*id).into(),
            accepts: accepts.to_vec(),
        })
        .collect();
    let mut offered: Vec<SlotView> = live
        .iter()
        .flat_map(|p| {
            p.manifest.slots.iter().map(|s| SlotView {
                id: s.id.clone(),
                owner: p.manifest.id.clone(),
                label: s.label.clone(),
                accepts: s.accepts.clone(),
            })
        })
        .collect();
    offered.sort_by(|a, b| a.id.cmp(&b.id));
    slots.extend(offered);
    slots
}

/// Every live plugin's sidebar groups, by `"<plugin>:<group_id>"`.
fn declared_groups(live: &[Arc<Plugin>]) -> HashMap<String, SidebarGroupView> {
    let mut declared_groups: HashMap<String, SidebarGroupView> = HashMap::new();
    for p in live {
        for g in &p.manifest.sidebar_groups {
            let section = if g.section == Section::Unknown { Section::Main } else { g.section };
            let qualified = format!("{}:{}", p.manifest.id, g.id);
            declared_groups.insert(
                qualified.clone(),
                SidebarGroupView {
                    id: qualified,
                    plugin: p.manifest.id.clone(),
                    label: g.label.clone(),
                    icon: g.icon.clone(),
                    section,
                    order: g.order,
                    collapsible: g.collapsible,
                    shareable: g.shareable,
                },
            );
        }
    }
    declared_groups
}

/// The group `p` puts each of its views in, qualified: `view_groups` wins
/// over a group's own list.
fn own_group_for_view(p: &Plugin) -> HashMap<String, String> {
    let plugin = &p.manifest.id;
    let mut own_group_for_view: HashMap<String, String> = HashMap::new();
    for g in &p.manifest.sidebar_groups {
        for vid in &g.views {
            own_group_for_view.entry(vid.clone()).or_insert_with(|| format!("{plugin}:{}", g.id));
        }
    }
    for (vid, gref) in &p.manifest.view_groups {
        let qualified = if gref.contains(':') { gref.clone() } else { format!("{plugin}:{gref}") };
        own_group_for_view.insert(vid.clone(), qualified);
    }
    own_group_for_view
}

impl Contributions {
    /// These, and of `theirs` (the server followed's) those of the plugins
    /// `takes` says, in one order. A fill whose slot neither offers is left
    /// out; how that server trusts a plugin isn't taken.
    pub(crate) fn and(mut self, theirs: &Contributions, takes: impl Fn(&str) -> bool) -> Self {
        fn of<T: Clone>(theirs: &[FromPlugin<T>], takes: &impl Fn(&str) -> bool) -> Vec<FromPlugin<T>> {
            theirs.iter().filter(|x| takes(&x.plugin)).cloned().collect()
        }
        self.slots.extend(theirs.slots.iter().filter(|s| s.owner != SHELL && takes(&s.owner)).cloned());
        let slots = &self.slots;
        let fits = |f: &FromPlugin<Fill>| {
            slots.iter().any(|s| s.id == f.item.slot && s.accepts.contains(&f.item.content.kind()))
        };
        self.fills.extend(of(&theirs.fills, &takes).into_iter().filter(fits));
        self.views.extend(of(&theirs.views, &takes));
        self.docs.extend(of(&theirs.docs, &takes));
        self.datasets.extend(of(&theirs.datasets, &takes));
        self.reports.extend(of(&theirs.reports, &takes));
        // A session's stream isn't passed on (see `followed::pass`).
        let opens = |v: &FromPlugin<Viewer>| v.item.open != ViewerOpen::Session;
        self.viewers.extend(of(&theirs.viewers, &takes).into_iter().filter(opens));
        let of_theirs = |view: &str| view.split_once(':').is_some_and(|(plugin, _)| takes(plugin));
        for (view, group) in theirs.view_groups.iter().filter(|(view, _)| of_theirs(view)) {
            self.view_groups.insert(view.clone(), group.clone());
            let known = self.sidebar_groups.iter().any(|g| g.id == *group);
            self.sidebar_groups.extend(theirs.sidebar_groups.iter().filter(|g| !known && g.id == *group).cloned());
        }
        self.sort();
        self
    }

    /// In the order the app shows them (see each field).
    fn sort(&mut self) {
        let section = |s: Section| match s {
            Section::Main | Section::Unknown => 0u8,
            Section::Activity => 1,
            Section::Admin => 2,
        };
        self.sidebar_groups.sort_by(|a, b| {
            (section(a.section), a.order, &a.label, &a.id).cmp(&(section(b.section), b.order, &b.label, &b.id))
        });
        self.views.sort_by(|a, b| {
            (section(a.item.section), a.item.order, &a.item.label, &a.plugin).cmp(&(
                section(b.item.section),
                b.item.order,
                &b.item.label,
                &b.plugin,
            ))
        });
        self.fills.sort_by(|a, b| {
            (&a.item.slot, a.item.order, &a.item.label, &a.plugin).cmp(&(
                &b.item.slot,
                b.item.order,
                &b.item.label,
                &b.plugin,
            ))
        });
        self.docs.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        self.datasets.sort_by(|a, b| (&a.plugin, &a.item.label).cmp(&(&b.plugin, &b.item.label)));
        self.reports.sort_by(|a, b| (&a.plugin, &a.item.name).cmp(&(&b.plugin, &b.item.name)));
        self.viewers.sort_by(|a, b| {
            (a.item.verb, &a.item.label, &a.plugin, &a.item.id).cmp(&(
                b.item.verb,
                &b.item.label,
                &b.plugin,
                &b.item.id,
            ))
        });
    }
}

/// What `user` sees of the plugins that are on (`broker::on`), with the
/// plugins trusted as stored now.
pub async fn for_user(s: &AppState, user: &User) -> Contributions {
    let live = crate::broker::on(s).await;
    let mut all = contributions_with_trust(live, user, &crate::trust::Stored::read(&s.store).await, &s.trust);
    all.threads = with_threads(s, &all.viewers).await;
    Accounts::read(s, user).await.contributions(all)
}

/// Of `viewers`, those whose threads an admin approved. None, where that
/// can't be read.
async fn with_threads(s: &AppState, viewers: &[FromPlugin<Viewer>]) -> Vec<String> {
    if !viewers.iter().any(|v| v.item.threads) {
        return vec![];
    }
    let stored = s.store.all_capability_grants().await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "read which viewers' threads are approved: none are, this time");
        vec![]
    });
    let approved = |v: &&FromPlugin<Viewer>| {
        let name = threads_grant(&v.item.id);
        v.item.threads && stored.iter().any(|g| g.approved && g.consumer == v.plugin && g.capability == name)
    };
    viewers.iter().filter(approved).map(|v| format!("{}:{}", v.plugin, v.item.id)).collect()
}

/// The approval a viewer with threads is asked as.
pub fn threads_grant(viewer: &str) -> String {
    format!("{}{viewer}", palantarr_sdk::Manifest::THREADS_APPROVAL)
}

/// The same in the app, with what the plugins of the server followed add
/// on a device following one (see [`crate::followed`]).
pub(crate) async fn in_the_app(s: &AppState, user: &User) -> Contributions {
    crate::followed::with_theirs(s, user, for_user(s, user).await).await
}

pub async fn list(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Response {
    let all = in_the_app(&s, &user).await;
    crate::frontends::shown_to(&s, &user, all).await.map_or_else(|refused| refused, |c| Json(c).into_response())
}

pub async fn list_datasets(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Json<Vec<FromPlugin<Dataset>>> {
    Json(in_the_app(&s, &user).await.datasets)
}

pub async fn list_plugin_reports(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
) -> Json<Vec<FromPlugin<PluginReport>>> {
    Json(in_the_app(&s, &user).await.reports)
}

/// Queries one live plugin's declared dataset rows, checking its permission.
pub async fn dataset_rows(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, id)): Path<(String, String)>,
) -> Response {
    let p = match asked(&s, &plugin).await {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    let Some(ds) = p.manifest.datasets.iter().find(|d| d.id == id) else {
        return error(StatusCode::NOT_FOUND, format!("{plugin} has no dataset {id}"));
    };
    if let Some(need) = &ds.needs
        && !user.may(need)
    {
        return error(StatusCode::FORBIDDEN, format!("you may not read {plugin}'s dataset {id}"));
    }
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let path = format!("datasets/{id}");
    let answer = tokio::time::timeout(Duration::from_secs(20), media::get::<DatasetRows, _>(who, &p, &path, &()))
        .await
        .unwrap_or_else(|_| Err(crate::body::CallFailed::timed_out("timed out")));
    match answer {
        Ok(data) => Json(Accounts::read(&s, &user).await.rows(&plugin, &ds.fields, data)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// The live plugin `plugin`, if it may be asked for what it adds (and so
/// given a user's grant): on (`broker::on`) and set up, as media calls
/// skip one that isn't. Refused otherwise.
async fn asked(s: &AppState, plugin: &str) -> Result<Arc<Plugin>, Box<Response>> {
    let all = crate::switches::all(s).await;
    let Some(crate::switches::Switched { plugin: p, off }) = all.into_iter().find(|p| p.plugin.manifest.id == plugin)
    else {
        return Err(Box::new(error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"))));
    };
    if let Some(off) = off {
        return Err(Box::new(error(StatusCode::CONFLICT, format!("{plugin}: {}", off.why))));
    }
    match p.unconfigured() {
        Some(why) => Err(Box::new(error(StatusCode::CONFLICT, format!("{plugin}: {why}")))),
        None => Ok(p),
    }
}

/// Keeps the lines of `plugin`'s list about nothing it has, or about what
/// the policies let the user see; why, when that leaves none because a
/// policy couldn't decide.
async fn keep_seen(s: &AppState, user: &User, plugin: &str, lines: &mut Vec<ListItem>) -> Option<String> {
    let (mut at, mut asked) = (vec![], vec![]);
    for (i, line) in lines.iter_mut().enumerate() {
        if let Some(ListedItem { id: item_id, media_type, content_rating, fields }) = line.item.take() {
            at.push(i);
            asked.push(PolicyItem { plugin: plugin.to_owned(), media_type, item_id, content_rating, fields });
        }
    }
    if asked.is_empty() {
        return None;
    }
    let said = crate::policy::verdicts(s, user, s.deadline(), asked).await;
    let hidden: Vec<usize> = at.into_iter().zip(said.allowed).filter(|(_, ok)| !ok).map(|(i, _)| i).collect();
    let mut i = 0..;
    lines.retain(|_| i.next().is_none_or(|i| !hidden.contains(&i)));
    let failed = said.failures.into_iter().next().filter(|_| lines.is_empty())?;
    Some(format!("{}: {}", failed.plugin, failed.error))
}

pub(crate) async fn serve_fill_data(
    user: &User,
    s: &AppState,
    plugin: &str,
    id: &str,
    query: &std::collections::BTreeMap<String, String>,
) -> Response {
    let p = match asked(s, plugin).await {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    match p
        .manifest
        .fills
        .iter()
        .find(|f| f.id == id && f.needs.as_deref().is_none_or(|n| user.may(n)))
        .map(|f| &f.content)
    {
        Some(FillContent::Stat | FillContent::Stats | FillContent::List) => {}
        Some(_) => return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{plugin}'s fill {id} draws itself")),
        None => return error(StatusCode::NOT_FOUND, format!("{plugin} has no fill {id}")),
    }
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let path = format!("fills/{id}");
    // A widget is a merged view's part: a plugin failing to answer isn't
    // waited on again while it fails.
    let answer = s.breaker.get::<FillData, _>(who, &p, &path, &query.clone(), s.deadline()).await;
    match answer {
        Ok(mut data) => {
            if let FillData::List { items } = &mut data {
                if let Some(why) = keep_seen(s, user, plugin, items).await {
                    return error(StatusCode::BAD_GATEWAY, why);
                }
                for item in items {
                    item.image = crate::artwork::rewrite_image(plugin, item.image.take());
                }
            }
            Json(data).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

/// What a plugin's declarative fill shows now, for the signed-in user: the
/// plugin is asked (with their grant), and any item context, shared dashboard
/// `time_range`, and widget `param.*` query values are forwarded intact.
pub async fn fill_data(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Path((plugin, id)): Path<(String, String)>,
    Query(query): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    serve_fill_data(&user, &s, &plugin, &id, &query).await
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::ViewerVerb;

    use super::*;

    #[test]
    fn a_followed_servers_viewers_are_offered_but_its_sessions() {
        let link = Viewer::link("away", "Away", ViewerVerb::Play, ["a/b"]);
        let session = Viewer { id: "here".into(), open: ViewerOpen::Session, ..link.clone() };
        let viewers = [link, session].map(|item| FromPlugin { plugin: "shelf".into(), item }).to_vec();
        let theirs = Contributions { viewers, ..Default::default() };
        let offered = Contributions::default().and(&theirs, |_| true).viewers;
        assert_eq!(offered.iter().map(|v| v.item.id.as_str()).collect::<Vec<_>>(), ["away"]);
    }
}
