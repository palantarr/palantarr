//! palantarr-plugin-activity: unified Activity queue, History timeline,
//! Discover lists, and scheduled media Retention rules built over palantarr's
//! generic capability broker (`host.call_capability`).
//!
//! Compiles to both a native HTTP service and a `wasm32-wasip2` component.

pub mod model;
mod same;

use std::{collections::BTreeMap, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use palantarr_sdk::{
    AppRequest, BrokerRequest, BrokerResponse, DISCOVER_LISTS, DispatchMode, Doc, Failure, Fill, FillContent,
    FillContext, FillData, ImageSize, JobOutcome, ListItem, Manifest, MediaRemoveRequest, NeededCapability,
    ParamOption, PluginEvent, ProgressQuery, ScheduledJob, Section, TtlCache, Ui, View, WidgetParam, WidgetSize,
    runtime::{Expect, Host, ImageResponse, Plugin, PluginError, UiFile, caller, host},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::{
    RetentionRule, evaluate_retention, merge_discover, merge_history, merge_queue, merge_watched, seen,
};

pub const ID: &str = "activity";
const RETENTION_COLLECTION: &str = "retention-rules";
const RETENTION_KEY: &str = "rules";

const ACTIVITY_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='22 12 18 12 15 21 9 3 6 12 2 12'/%3E%3C/svg%3E";
const HISTORY_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Ccircle cx='12' cy='12' r='10'/%3E%3Cpolyline points='12 6 12 12 16 14'/%3E%3C/svg%3E";
const DISCOVER_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Ccircle cx='12' cy='12' r='10'/%3E%3Cpolygon points='16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76'/%3E%3C/svg%3E";

const DISCOVER_CACHE_TTL: Duration = Duration::from_secs(300);
/// How many answers, each a set of lists for one user.
const DISCOVER_CACHED: usize = 50;

/// Whose lists, and which: the user (lists are asked for as them, so they're
/// theirs), the list, the media type and the limit.
type DiscoverCacheKey = (String, Option<String>, Option<String>, Option<usize>);
type DiscoverCacheEntry = (Vec<crate::model::MergedDiscoverList>, Vec<palantarr_sdk::Failure>);

#[derive(Clone)]
pub struct Activity {
    discover_cache: TtlCache<DiscoverCacheKey, DiscoverCacheEntry>,
}

impl Default for Activity {
    fn default() -> Self {
        Self { discover_cache: TtlCache::new(DISCOVER_CACHE_TTL, DISCOVER_CACHED) }
    }
}

fn the_host() -> Result<Host, PluginError> {
    host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

/// Asks the plugins offering `capability` (for `media_type`, where given)
/// with `payload`: their answers and failures.
async fn ask(
    h: &Host,
    capability: &str,
    media_type: Option<&str>,
    payload: Value,
) -> Result<BrokerResponse, PluginError> {
    h.call_capability(&BrokerRequest::new(capability).media_type(media_type).payload(payload))
        .await
        .map_err(PluginError::upstream)
}

/// A sidebar view in `section`, for those who may browse: its module `{id}.js`,
/// its element `palantarr-{id}`.
fn browse_view(id: &str, label: &str, icon: &str, section: Section, order: i32) -> View {
    View {
        id: id.into(),
        label: label.into(),
        icon: Some(icon.into()),
        section,
        order,
        ui: Ui { module: format!("{id}.js"), element: format!("palantarr-{id}") },
        needs: Some("browse".into()),
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    }
}

/// A query parameter, when given and not empty.
fn param<'a>(query: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    query.get(name).map(String::as_str).filter(|s| !s.is_empty())
}

/// A query parameter as a number, when it is one.
fn number(query: &BTreeMap<String, String>, name: &str) -> Option<usize> {
    query.get(name).and_then(|v| v.parse().ok())
}

/// A payload of the fields given, those `None` left out.
fn payload_of<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    Value::Object(fields.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?))).collect())
}

/// Each of `failures`, whose and why, in one line.
fn said(failures: Vec<Failure>) -> String {
    failures.into_iter().map(|f| format!("{}: {}", f.plugin, f.error)).collect::<Vec<_>>().join("; ")
}

/// Whether the caller may remove downloads from the queue.
fn may_remove() -> bool {
    caller().is_some_and(|c| c.may("manage_plugins") || c.may("approve_requests"))
}

/// The download queues merged, for `media_type` where the query names one.
async fn queue(h: &Host, query: &BTreeMap<String, String>) -> Result<Value, PluginError> {
    palantarr_sdk::runtime::require("browse")?;
    let media_type = param(query, "media_type");
    let resp = ask(h, "queue", media_type, payload_of([("media_type", media_type.map(Value::from))])).await?;
    let (items, failures) = merge_queue(resp, media_type);
    Ok(json!({ "items": items, "failures": failures, "can_remove": may_remove() }))
}

/// Removes the download `body` names from its client's queue.
async fn remove_from_queue(h: &Host, body: Option<Value>) -> Result<Value, PluginError> {
    if !may_remove() {
        return Err(PluginError::Forbidden("needs the manage_plugins or approve_requests permission".into()));
    }
    let req: QueueRemoveReq = serde_json::from_value(body.unwrap_or(Value::Null))
        .map_err(|e| PluginError::BadRequest(format!("invalid remove request: {e}")))?;
    if req.id.trim().is_empty() {
        return Err(PluginError::BadRequest("id is required".into()));
    }
    let resp = h
        .call_capability(
            &BrokerRequest::new(service::DOWNLOAD_REMOVE)
                .plugin(req.plugin)
                .media_type(req.media_type)
                .tag(req.tag)
                .payload(json!(palantarr_sdk::DownloadRemoveRequest {
                    id: req.id.clone(),
                    delete_files: req.delete_files
                })),
        )
        .await
        .map_err(PluginError::upstream)?;
    if resp.answers.is_empty() {
        let msg = said(resp.failures);
        return Err(PluginError::Upstream(if msg.is_empty() { "no plugin here can remove it".into() } else { msg }));
    }
    Ok(json!({ "removed": req.id, "answers": resp.answers, "failures": resp.failures }))
}

/// The histories merged, filtered and paged as the query says.
async fn history(h: &Host, query: &BTreeMap<String, String>) -> Result<Value, PluginError> {
    palantarr_sdk::runtime::require("browse")?;
    let event_type = param(query, "event_type");
    let plugin_filter = param(query, "plugin");
    let media_type = param(query, "media_type");
    let limit = number(query, "limit");
    let payload = payload_of([
        ("event_type", event_type.map(Value::from)),
        ("media_type", media_type.map(Value::from)),
        ("limit", limit.map(Value::from)),
        ("offset", number(query, "offset").map(Value::from)),
    ]);
    let resp = ask(h, "history", media_type, payload).await?;
    let (items, failures) = merge_history(resp, event_type, plugin_filter, media_type, limit);
    Ok(json!({ "items": items, "failures": failures }))
}

/// What the plugins list to discover, with what they list for the caller
/// from their own upstream account: without those, a failure says why.
async fn ask_discover(h: &Host, media_type: Option<&str>, payload: Value) -> Result<BrokerResponse, PluginError> {
    let mut all = ask(h, service::DISCOVER, media_type, payload.clone()).await?;
    match ask(h, service::DISCOVER_PERSONAL, media_type, payload).await {
        Ok(theirs) => {
            all.answers.extend(theirs.answers);
            // One not set up fails both alike: said once.
            let new: Vec<_> = theirs.failures.into_iter().filter(|f| !all.failures.contains(f)).collect();
            all.failures.extend(new);
        }
        Err(e) => {
            palantarr_sdk::log::warn!("the caller's own discover lists weren't read: {e}");
            all.failures.push(Failure::new(ID, format!("your own lists: {e}")));
        }
    }
    Ok(all)
}

/// The discovery lists merged, normalized, filtered as the query says, and
/// cached for the caller for `DISCOVER_CACHE_TTL`: what they may see of
/// them is asked each time ([`seen`]).
async fn discover(plugin: &Activity, h: &Host, query: &BTreeMap<String, String>) -> Result<Value, PluginError> {
    let who = palantarr_sdk::runtime::require("browse")?;
    let is_admin = who.may("manage_plugins");
    let list_filter = param(query, "list");
    let media_type = param(query, "media_type");
    let limit = number(query, "limit");
    let refresh = query.get("refresh").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let key: DiscoverCacheKey = (who.user, list_filter.map(str::to_owned), media_type.map(str::to_owned), limit);

    if !refresh && let Some((lists, failures)) = plugin.discover_cache.get(&key) {
        return Ok(json!({
            "lists": seen(lists).await,
            "failures": failures,
            "cached": true,
            "is_admin": is_admin,
        }));
    }

    let payload = payload_of([
        ("list", list_filter.map(Value::from)),
        ("media_type", media_type.map(Value::from)),
        ("limit", limit.map(Value::from)),
    ]);
    let resp = ask_discover(h, media_type, payload).await?;
    let (lists, failures) = merge_discover(resp, list_filter, media_type, limit);
    if !lists.is_empty() {
        plugin.discover_cache.insert(key, (lists.clone(), failures.clone()));
    }
    Ok(json!({
        "lists": seen(lists).await,
        "failures": failures,
        "cached": false,
        "is_admin": is_admin,
    }))
}

/// What `rules` need of `progress`: titles taken up, unless one that's on
/// goes by size alone, which any title can match.
fn retention_reads(rules: &[RetentionRule]) -> Result<Value, PluginError> {
    let any = rules.iter().any(|r| r.enabled && !r.needs_taken_up());
    let query = if any { ProgressQuery::default() } else { ProgressQuery::taken_up() };
    serde_json::to_value(query).map_err(|e| PluginError::BadRequest(e.to_string()))
}

/// What the retention rules `body` gives (else the saved ones) would
/// remove now.
async fn retention_preview(h: &Host, body: Option<Value>) -> Result<Value, PluginError> {
    palantarr_sdk::runtime::require("manage_plugins")?;
    let body: PreviewBody = serde_json::from_value(body.unwrap_or_else(|| json!({}))).unwrap_or_default();
    let rules = match body.rules {
        Some(rs) => {
            for r in &rs {
                r.validate().map_err(PluginError::BadRequest)?;
            }
            rs
        }
        None => Activity::load_rules(h).await?,
    };
    let resp = ask(h, "progress", None, retention_reads(&rules)?).await?;
    let (watched, failures) = merge_watched(resp);
    let candidates = evaluate_retention(&rules, &watched, Utc::now());
    Ok(json!({
        "candidates": candidates,
        "failures": failures,
        "watched_count": watched.len(),
    }))
}

/// For admins: the saved retention rules.
async fn retention_rules(h: &Host) -> Result<Value, PluginError> {
    palantarr_sdk::runtime::require("manage_plugins")?;
    Ok(json!({ "rules": Activity::load_rules(h).await? }))
}

/// For admins: saves the retention rules `body` gives, once each holds.
async fn save_retention_rules(h: &Host, body: Option<Value>) -> Result<Value, PluginError> {
    palantarr_sdk::runtime::require("manage_plugins")?;
    let body: RulesBody = serde_json::from_value(body.unwrap_or(Value::Null))
        .map_err(|e| PluginError::BadRequest(format!("invalid rules payload: {e}")))?;
    Activity::save_rules(h, &body.rules).await?;
    Ok(json!({ "rules": body.rules }))
}

/// The Home widget of active downloads: the first eight, problems first; an
/// error where there's none and some plugin didn't answer.
async fn active_downloads(h: &Host) -> Result<FillData, PluginError> {
    let (items, failures) = merge_queue(ask(h, "queue", None, json!({})).await?, None);
    if items.is_empty() && !failures.is_empty() {
        return Err(PluginError::Upstream(said(failures)));
    }
    let items = items
        .into_iter()
        .take(8)
        .map(|q| ListItem {
            title: q.item.title,
            subtitle: Some(format!("{} · {:.0}% · {}", q.item.status, q.item.progress, q.plugin)),
            image: None,
            link: Some("#view?plugin=activity&id=activity".into()),
            at: None,
            item: None,
        })
        .collect();
    Ok(FillData::List { items })
}

/// The Home widget of a discovery list: the one its `list` parameter
/// names (trending by default), eight long.
async fn discover_list(h: &Host, context: &FillContext) -> Result<FillData, PluginError> {
    let want = context.params.get("list").map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or("trending");
    let resp = ask_discover(h, None, json!({ "list": want, "limit": 8 })).await?;
    let (lists, _) = merge_discover(resp, Some(want), None, Some(8));
    let items = seen(lists)
        .await
        .into_iter()
        .flat_map(|l| l.items)
        .take(8)
        .map(|d| ListItem {
            title: d.item.title,
            subtitle: d.item.subtitle.or_else(|| d.item.year.map(|y| y.to_string())),
            image: d.item.image,
            link: Some("#view?plugin=activity&id=discover".into()),
            at: None,
            item: None,
        })
        .collect();
    Ok(FillData::List { items })
}

#[derive(Deserialize)]
struct QueueRemoveReq {
    /// The plugin that listed it: an id means nothing to another client.
    #[serde(default)]
    plugin: Option<String>,
    id: String,
    #[serde(default)]
    delete_files: bool,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Deserialize)]
struct RulesBody {
    #[serde(default)]
    rules: Vec<RetentionRule>,
}

#[derive(Deserialize, Default)]
struct PreviewBody {
    #[serde(default)]
    rules: Option<Vec<RetentionRule>>,
}

impl Activity {
    async fn load_rules(h: &Host) -> Result<Vec<RetentionRule>, PluginError> {
        let doc = h
            .store()
            .get::<Vec<RetentionRule>>(RETENTION_COLLECTION, RETENTION_KEY)
            .await
            .map_err(PluginError::upstream)?;
        Ok(doc.map(|d| d.value).unwrap_or_default())
    }

    async fn save_rules(h: &Host, rules: &[RetentionRule]) -> Result<(), PluginError> {
        for r in rules {
            r.validate().map_err(PluginError::BadRequest)?;
        }
        let _ = h
            .store()
            .put(RETENTION_COLLECTION, RETENTION_KEY, &rules, Expect::Any)
            .await
            .map_err(PluginError::upstream)?;
        Ok(())
    }

    /// Evaluates enabled retention rules against `progress` and invokes
    /// `media.remove` only for candidates whose rule has `dry_run == false`.
    pub async fn run_retention_at(&self, h: &Host, now: DateTime<Utc>) -> Result<JobOutcome, PluginError> {
        let rules = Self::load_rules(h).await?;
        let active_count = rules.iter().filter(|r| r.enabled).count();
        if active_count == 0 {
            return Ok(JobOutcome::ok("No enabled retention rules"));
        }
        let resp = ask(h, "progress", None, retention_reads(&rules)?).await?;
        let (watched, failures) = merge_watched(resp);
        let candidates = evaluate_retention(&rules, &watched, now);

        let mut dry_run_count = 0usize;
        let mut removed = 0usize;
        let mut remove_failed = 0usize;

        for c in &candidates {
            if c.dry_run {
                dry_run_count += 1;
                palantarr_sdk::log::info!(
                    rule = c.rule_id,
                    plugin = c.plugin,
                    media_type = c.media_type,
                    item_id = c.item_id,
                    title = c.title,
                    reasons = c.reasons.join(", ");
                    "retention dry-run candidate"
                );
                continue;
            }
            let call = h
                .call_capability(&BrokerRequest::new(service::MEDIA_REMOVE).media_type(&c.media_type).payload(json!(
                    MediaRemoveRequest {
                        media_type: c.media_type.clone(),
                        item_id: c.item_id.clone(),
                        delete_files: true,
                        ..Default::default()
                    }
                )))
                .await;
            match call {
                Ok(r) if !r.answers.is_empty() => removed += 1,
                _ => remove_failed += 1,
            }
        }

        let msg = format!(
            "Retention evaluated {} item(s): {} dry-run, {} removed, {} failed ({} provider failure(s))",
            watched.len(),
            dry_run_count,
            removed,
            remove_failed,
            failures.len()
        );
        if remove_failed > 0 && removed == 0 && dry_run_count == 0 {
            Ok(JobOutcome::failed(msg))
        } else {
            Ok(JobOutcome::ok(msg))
        }
    }
}

#[async_trait]
impl Plugin for Activity {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            name: "Activity & Discovery".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            needs: vec![
                NeededCapability::new(service::QUEUE).reason("Display active downloads across download clients and media tools"),
                NeededCapability::new(service::HISTORY).reason("Display unified grabbed, imported, failed, and deleted history"),
                NeededCapability::new(service::DISCOVER).reason("Aggregate trending, popular, upcoming, and recommended lists"),
                NeededCapability::new(service::DISCOVER_PERSONAL)
                    .reason("Show each user the lists drawn from their own account's history"),
                NeededCapability::new(service::PROGRESS).reason("Evaluate retention rules against watched status"),
                NeededCapability::new(service::DOWNLOAD_REMOVE)
                    .mode(DispatchMode::One).reason("Remove items from the active download queue"),
                NeededCapability::new(service::MEDIA_REMOVE)
                    .mode(DispatchMode::One).reason("Execute non-dry-run retention cleanup rules"),
            ],
            subscriptions: vec!["download.*".into(), "media.*".into()],
            jobs: vec![
                ScheduledJob::cron("retention", "Run media retention rules", "0 3 * * *").describe(
                    "Evaluates enabled retention rules daily at 03:00 UTC (dry-run logs candidates; live rules call media.remove).",
                ),
            ],
            views: vec![
                browse_view("activity", "Activity", ACTIVITY_ICON, Section::Activity, 20),
                browse_view("history", "History", HISTORY_ICON, Section::Activity, 21),
                browse_view("discover", "Discover", DISCOVER_ICON, Section::Main, 22),
            ],
            fills: vec![
                Fill {
                    id: "active-downloads".into(),
                    slot: "home.widget".into(),
                    label: "Active downloads".into(),
                    order: 15,
                    content: FillContent::List,
                    needs: Some("browse".into()),
                    size: Some(WidgetSize::new(6, 4).min(3, 2)),
                    ..Default::default()
                },
                Fill {
                    id: "discover-list".into(),
                    slot: "home.widget".into(),
                    label: "Discover".into(),
                    order: 25,
                    content: FillContent::List,
                    needs: Some("browse".into()),
                    size: Some(WidgetSize::new(6, 4).min(3, 2)),
                    parameters: vec![
                        WidgetParam::select(
                            "list",
                            "List",
                            DISCOVER_LISTS.iter().map(|&(id, label)| ParamOption::new(id, label)).collect(),
                        )
                        .default_value("trending"),
                    ],
                    ..Default::default()
                },
            ],
            docs: vec![Doc::operating("Activity, History, Discover & Retention", "Activity & Discovery adds three screens to the sidebar that combine what your other plugins report, and two Home widgets."), Doc::administering(
                "Activity, History, Discover & Retention",
                "Unified download queue, history timeline, discovery lists, and scheduled retention rules.",
            )],
            ..Default::default()
        }
    }

    async fn on_event(&self, _event: PluginEvent) -> Result<(), PluginError> {
        Ok(())
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        if id != "retention" {
            return Err(PluginError::BadRequest(format!("no job {id}")));
        }
        let h = the_host()?;
        self.run_retention_at(&h, Utc::now()).await
    }

    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        palantarr_sdk::runtime::require("browse")?;
        let h = the_host()?;
        match id {
            "active-downloads" => active_downloads(&h).await,
            "discover-list" => discover_list(&h, &context).await,
            _ => Err(PluginError::BadRequest(format!("no fill {id}"))),
        }
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        let h = the_host()?;
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "queue") => queue(&h, &r.query).await,
            ("POST", "queue/remove") => remove_from_queue(&h, r.body).await,
            ("GET", "history") => history(&h, &r.query).await,
            ("GET", "discover") => discover(self, &h, &r.query).await,
            ("GET", "retention/rules") => retention_rules(&h).await,
            // POST: the one write the server passes on to a plugin's app.
            ("POST", "retention/rules") => save_retention_rules(&h, r.body).await,
            ("POST", "retention/preview") => retention_preview(&h, r.body).await,
            _ => Err(PluginError::BadRequest(format!("no {} {}", r.method, r.path))),
        }
    }

    /// The covers its Discover lists hand out: other plugins' images, relayed.
    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        palantarr_sdk::relay::image(reference, size, &[service::DISCOVER]).await
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "activity.js" => Some(UiFile::module(include_str!("../ui/activity.js"))),
            "history.js" => Some(UiFile::module(include_str!("../ui/history.js"))),
            "discover.js" => Some(UiFile::module(include_str!("../ui/discover.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Activity, Activity::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_and_declares_needs_views_fills_and_job() {
        let p = Activity::default();
        let m = p.manifest();
        assert_eq!(m.problems(), Vec::<String>::new());
        let needs: Vec<&str> = m.needs.iter().map(|n| n.capability.as_str()).collect();
        for cap in ["queue", "history", "discover", "discover.personal", "progress", "download.remove", "media.remove"]
        {
            assert!(needs.contains(&cap), "missing need {cap}");
        }
        assert!(m.subscriptions.iter().any(|s| s == "download.*"));
        assert!(m.subscriptions.iter().any(|s| s == "media.*"));
        assert_eq!(m.jobs.len(), 1);
        assert_eq!(m.jobs[0].id, "retention");
        assert_eq!(m.jobs[0].cron.as_deref(), Some("0 3 * * *"));
        assert_eq!(m.views.len(), 3);
        assert_eq!(m.fills.len(), 2);
        assert!(p.ui_file("activity.js").is_some());
        assert!(p.ui_file("history.js").is_some());
        assert!(p.ui_file("discover.js").is_some());
        assert!(p.doc_file("README.md").is_some());
    }
}
