//! Shared brokered capability payload shapes, merge/deduplication helpers,
//! and media retention rule evaluation.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    BrokerResponse, DISCOVER_LISTS, DiscoverItem, Discovered, Download, DownloadQueue, Failure, HistoryEntry,
    HistoryPage, PolicyItem, Progress, ProgressItem, relay::Relayed, service,
};
use serde::{Deserialize, Serialize};

use crate::same::once_each;

const GIB: f64 = 1_073_741_824.0;

// ── Queue (`queue` capability) ───────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergedQueueItem {
    pub plugin: String,
    #[serde(flatten)]
    pub item: Download,
    /// The other plugins that list the same download.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listed_by: Vec<String>,
}

/// The queues of `resp`, a download several plugins list once
/// ([`once_each`]), problems first; and who couldn't say.
pub fn merge_queue(resp: BrokerResponse, media_type_filter: Option<&str>) -> (Vec<MergedQueueItem>, Vec<Failure>) {
    let mut items = vec![];
    let mut failures = resp.failures;
    for ans in resp.answers {
        match serde_json::from_value::<DownloadQueue>(ans.payload) {
            Ok(env) => {
                for mut item in env.items {
                    item.progress = item.progress.clamp(0.0, 100.0);
                    items.push(MergedQueueItem { plugin: ans.plugin.clone(), item, listed_by: vec![] });
                }
            }
            Err(e) => failures.push(Failure::new(ans.plugin, format!("invalid queue payload: {e}"))),
        }
    }
    let mut items = once_each(items);
    if let Some(want) = media_type_filter {
        items.retain(|i| i.item.media_type.as_deref() == Some(want));
    }
    items.sort_by(|a, b| {
        status_rank(&a.item.status)
            .cmp(&status_rank(&b.item.status))
            .then_with(|| a.item.title.to_lowercase().cmp(&b.item.title.to_lowercase()))
    });
    (items, failures)
}

fn status_rank(s: &str) -> u8 {
    match s {
        "failed" | "stalled" => 0,
        "downloading" | "importing" => 1,
        "queued" | "paused" => 2,
        "completed" => 3,
        _ => 4,
    }
}

// ── History (`history` capability) ───────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergedHistoryItem {
    pub plugin: String,
    #[serde(flatten)]
    pub item: HistoryEntry,
}

pub fn merge_history(
    resp: BrokerResponse,
    event_type: Option<&str>,
    plugin_filter: Option<&str>,
    media_type: Option<&str>,
    limit: Option<usize>,
) -> (Vec<MergedHistoryItem>, Vec<Failure>) {
    let mut items = vec![];
    let mut failures = resp.failures;
    for ans in resp.answers {
        if let Some(want_plugin) = plugin_filter
            && !ans.plugin.eq_ignore_ascii_case(want_plugin)
        {
            continue;
        }
        match serde_json::from_value::<HistoryPage>(ans.payload) {
            Ok(env) => {
                for item in env.items {
                    if let Some(et) = event_type
                        && !item.event_type.eq_ignore_ascii_case(et)
                    {
                        continue;
                    }
                    if let Some(mt) = media_type
                        && item.media_type.as_deref() != Some(mt)
                    {
                        continue;
                    }
                    items.push(MergedHistoryItem { plugin: ans.plugin.clone(), item });
                }
            }
            Err(e) => failures.push(Failure::new(ans.plugin, format!("invalid history payload: {e}"))),
        }
    }
    items.sort_by(|a, b| b.item.at.cmp(&a.item.at).then_with(|| a.item.id.cmp(&b.item.id)));
    if let Some(max) = limit {
        items.truncate(max);
    }
    (items, failures)
}

// ── Discover (`discover` capability) ─────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergedDiscoverItem {
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    #[serde(flatten)]
    pub item: DiscoverItem,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergedDiscoverList {
    pub id: String,
    pub label: String,
    pub items: Vec<MergedDiscoverItem>,
}

fn shares_external_id(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> bool {
    a.iter().any(|(k, v)| {
        let vt = v.trim();
        !vt.is_empty() && b.get(k).is_some_and(|other| other.trim().eq_ignore_ascii_case(vt))
    })
}

fn normalize_list_id(raw: &str, label: String) -> (String, String) {
    let clean = raw.trim().to_ascii_lowercase();
    // The lists plugins' own list ids fold into.
    for (canon, canon_label) in DISCOVER_LISTS {
        if clean == canon
            || clean.starts_with(&format!("{canon}_"))
            || clean.starts_with(&format!("{canon}-"))
            || (canon == "recent" && matches!(clean.as_str(), "recently_added" | "recently-added" | "new" | "latest"))
            || (canon == "recommended" && matches!(clean.as_str(), "on_deck" | "on-deck"))
        {
            return (canon.to_owned(), canon_label.to_owned());
        }
    }
    let fallback_label = if label.trim().is_empty() { clean.clone() } else { label };
    (clean, fallback_label)
}

/// Where the merged list `id` (any case) is, added with `label` if it's new.
fn list_at(lists: &mut Vec<MergedDiscoverList>, raw_id: &str, label: String) -> usize {
    let (id, norm_label) = normalize_list_id(raw_id, label);
    lists.iter().position(|l| l.id == id).unwrap_or_else(|| {
        lists.push(MergedDiscoverList { id, label: norm_label, items: vec![] });
        lists.len() - 1
    })
}

/// Interleaves items across media types (round-robin in order of first
/// appearance) so mixed lists never bury other media types behind one source.
fn interleave_by_media_type(items: Vec<MergedDiscoverItem>) -> Vec<MergedDiscoverItem> {
    let mut groups: Vec<(String, std::collections::VecDeque<MergedDiscoverItem>)> = Vec::new();
    for item in items {
        if let Some((_, q)) = groups.iter_mut().find(|(mt, _)| *mt == item.item.media_type) {
            q.push_back(item);
        } else {
            let mt = item.item.media_type.clone();
            let mut q = std::collections::VecDeque::new();
            q.push_back(item);
            groups.push((mt, q));
        }
    }
    let mut out = Vec::new();
    loop {
        let mut pushed = false;
        for (_, q) in &mut groups {
            if let Some(item) = q.pop_front() {
                out.push(item);
                pushed = true;
            }
        }
        if !pushed {
            break;
        }
    }
    out
}

/// Whether `item`, from `plugin`, is the title `existing` already is: the
/// same media type, and an external id in common, or the same plugin's id.
fn same_title(existing: &MergedDiscoverItem, plugin: &str, item: &DiscoverItem) -> bool {
    existing.item.media_type == item.media_type
        && ((!existing.item.external_ids.is_empty()
            && shares_external_id(&existing.item.external_ids, &item.external_ids))
            || (existing.plugin == plugin && existing.item.id == item.id))
}

/// Adds `item`, from `plugin`, to `items`: as a source of the title it
/// already is, filling what that lacks, else as a title of its own. Its
/// image is one of this plugin's own, relayed from the plugin that gave it.
fn add_discovered(items: &mut Vec<MergedDiscoverItem>, plugin: &str, mut item: DiscoverItem) {
    // A screen in a frame shows only its own plugin's images.
    item.image = item.image.map(|i| Relayed::image(crate::ID, service::DISCOVER, Some(&item.media_type), plugin, &i));
    let Some(existing) = items.iter_mut().find(|e| same_title(e, plugin, &item)) else {
        items.push(MergedDiscoverItem { plugin: plugin.to_owned(), sources: vec![plugin.to_owned()], item });
        return;
    };
    if !existing.sources.iter().any(|s| s == plugin) {
        existing.sources.push(plugin.to_owned());
    }
    let had = &mut existing.item;
    had.in_library |= item.in_library;
    had.image = had.image.take().or(item.image);
    had.overview = had.overview.take().or(item.overview);
    had.year = had.year.or(item.year);
    had.subtitle = had.subtitle.take().or(item.subtitle);
    had.link = had.link.take().or(item.link);
    had.content_rating = had.content_rating.take().or(item.content_rating);
    for (k, v) in item.external_ids {
        had.external_ids.entry(k).or_insert(v);
    }
}

/// Of `lists`, what whoever is asking may see by the policies (an age
/// limit, a hidden media type); a list left with none goes.
pub async fn seen(lists: Vec<MergedDiscoverList>) -> Vec<MergedDiscoverList> {
    let mut kept = vec![];
    let mut all = vec![];
    for (n, mut list) in lists.into_iter().enumerate() {
        all.extend(std::mem::take(&mut list.items).into_iter().map(|i| (n, i)));
        kept.push(list);
    }
    let seen = palantarr_sdk::runtime::visible(all, |(_, i)| PolicyItem {
        plugin: i.plugin.clone(),
        media_type: i.item.media_type.clone(),
        item_id: i.item.id.clone(),
        content_rating: i.item.content_rating.clone(),
        ..Default::default()
    });
    for (n, item) in seen.await {
        kept[n].items.push(item);
    }
    kept.retain(|l| !l.items.is_empty());
    kept
}

pub fn merge_discover(
    resp: BrokerResponse,
    list_filter: Option<&str>,
    media_type_filter: Option<&str>,
    limit: Option<usize>,
) -> (Vec<MergedDiscoverList>, Vec<Failure>) {
    let mut lists: Vec<MergedDiscoverList> = vec![];
    let mut failures = resp.failures;

    for ans in resp.answers {
        match serde_json::from_value::<Discovered>(ans.payload) {
            Ok(env) => {
                failures.extend(env.failures.into_iter().map(|e| Failure::new(ans.plugin.clone(), e)));
                for src_list in env.lists {
                    let (norm_id, _) = normalize_list_id(&src_list.id, src_list.label.clone());
                    if let Some(want_list) = list_filter {
                        let (want_norm, _) = normalize_list_id(want_list, String::new());
                        if norm_id != want_norm {
                            continue;
                        }
                    }
                    let at = list_at(&mut lists, &src_list.id, src_list.label);
                    let wanted =
                        src_list.items.into_iter().filter(|i| media_type_filter.is_none_or(|mt| i.media_type == mt));
                    for item in wanted {
                        add_discovered(&mut lists[at].items, &ans.plugin, item);
                    }
                }
            }
            Err(e) => failures.push(Failure::new(ans.plugin, format!("invalid discover payload: {e}"))),
        }
    }

    for list in &mut lists {
        list.items = interleave_by_media_type(std::mem::take(&mut list.items));
        if let Some(max) = limit {
            list.items.truncate(max);
        }
    }
    (lists, failures)
}

// ── Progress state & Retention (`progress` + `media.remove`) ─────

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetentionRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_days_since_watched: Option<u32>,
    #[serde(default)]
    pub require_watched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size_gb: Option<f64>,
    /// Defaults to `true` so rules never delete media until explicitly armed.
    #[serde(default = "default_true")]
    pub dry_run: bool,
}

impl RetentionRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("retention rule id is required".into());
        }
        if self.name.trim().is_empty() {
            return Err(format!("retention rule {:?}: name is required", self.id));
        }
        if let Some(gb) = self.min_size_gb
            && (!gb.is_finite() || gb < 0.0)
        {
            return Err(format!("retention rule {:?}: min_size_gb must be >= 0", self.id));
        }
        if !self.require_watched && self.min_days_since_watched.is_none() && self.min_size_gb.is_none() {
            return Err(format!(
                "retention rule {:?} must specify at least one condition (require_watched, min_days_since_watched, or min_size_gb)",
                self.id
            ));
        }
        Ok(())
    }

    /// Only a title someone has taken up can match it: one watched, or one
    /// with a time it was last.
    pub fn needs_taken_up(&self) -> bool {
        self.require_watched || self.min_days_since_watched.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetentionCandidate {
    pub plugin: String,
    pub item_id: String,
    pub media_type: String,
    pub title: String,
    pub rule_id: String,
    pub rule_name: String,
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_at: Option<DateTime<Utc>>,
    pub reasons: Vec<String>,
}

pub fn merge_watched(resp: BrokerResponse) -> (Vec<(String, ProgressItem)>, Vec<Failure>) {
    let mut items = vec![];
    let mut failures = resp.failures;
    for ans in resp.answers {
        match serde_json::from_value::<Progress>(ans.payload) {
            Ok(env) => {
                for item in env.items {
                    items.push((ans.plugin.clone(), item));
                }
            }
            Err(e) => failures.push(Failure::new(ans.plugin, format!("invalid watched payload: {e}"))),
        }
    }
    (items, failures)
}

pub fn evaluate_retention(
    rules: &[RetentionRule],
    watched: &[(String, ProgressItem)],
    now: DateTime<Utc>,
) -> Vec<RetentionCandidate> {
    let mut out = vec![];
    let mut seen: HashSet<(String, String, String)> = HashSet::new();

    for rule in rules.iter().filter(|r| r.enabled) {
        for (plugin, item) in watched {
            if let Some(mt) = rule.media_type.as_deref().filter(|s| !s.trim().is_empty())
                && item.media_type != mt
            {
                continue;
            }
            let mut reasons = vec![];
            let is_watched = item.finished || item.count > 0;
            if rule.require_watched {
                if !is_watched {
                    continue;
                }
                reasons.push(format!("watched ({} play{})", item.count.max(1), if item.count <= 1 { "" } else { "s" }));
            }
            if let Some(min_days) = rule.min_days_since_watched {
                let Some(last) = item.last_at else {
                    continue;
                };
                let elapsed = (now - last).num_days();
                if elapsed < i64::from(min_days) {
                    continue;
                }
                reasons.push(format!("last played {elapsed}d ago (>= {min_days}d)"));
            }
            if let Some(min_gb) = rule.min_size_gb {
                let Some(bytes) = item.size_bytes else {
                    continue;
                };
                let gb = bytes as f64 / GIB;
                if gb < min_gb {
                    continue;
                }
                reasons.push(format!("size {:.2} GiB (>= {:.2} GiB)", gb, min_gb));
            }
            if reasons.is_empty() {
                continue;
            }
            let dedup_key = (plugin.clone(), item.media_type.clone(), item.item_id.clone());
            if seen.insert(dedup_key) {
                out.push(RetentionCandidate {
                    plugin: plugin.clone(),
                    item_id: item.item_id.clone(),
                    media_type: item.media_type.clone(),
                    title: item.title.clone(),
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    dry_run: rule.dry_run,
                    size_bytes: item.size_bytes,
                    last_at: item.last_at,
                    reasons,
                });
            }
        }
    }
    out
}
