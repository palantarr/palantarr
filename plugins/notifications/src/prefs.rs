//! Per-user notification preferences, event pattern matching, quiet-hours
//! evaluation, and digest batch formatting.

use chrono::{DateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::channels::{Notification, Severity};

/// Whether matching notifications are delivered immediately or batched into
/// periodic digests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMode {
    #[default]
    Instant,
    Digest,
}

/// A user's notification preferences, kept as theirs: `host.user_store()`
/// in a call for them, `host.store_of(user)` from events and digests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPreferences {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub mode: DeliveryMode,
    /// Enabled high-level categories (`requests`, `media`, `downloads`, `jobs`, `follows`).
    #[serde(default = "default_categories")]
    pub categories: Vec<String>,
    /// Optional quiet hours start in UTC (`HH:MM`, e.g. `22:00`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_start_utc: Option<String>,
    /// Optional quiet hours end in UTC (`HH:MM`, e.g. `07:00`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_end_utc: Option<String>,
    /// Optional personal webhook URL (receives generic JSON notifications for this user).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_webhook_url: Option<String>,
}

fn default_true() -> bool {
    true
}

pub fn default_categories() -> Vec<String> {
    vec!["requests".into(), "media".into(), "downloads".into(), "jobs".into(), "follows".into()]
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: DeliveryMode::Instant,
            categories: default_categories(),
            quiet_start_utc: None,
            quiet_end_utc: None,
            personal_webhook_url: None,
        }
    }
}

impl UserPreferences {
    /// Returns true if the user wants notifications for `event_kind`.
    pub fn wants_event(&self, event_kind: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let cat = category_for_event(event_kind);
        self.categories.iter().any(|c| c.eq_ignore_ascii_case(cat) || c == "*")
    }

    /// Validates user-supplied fields before saving.
    pub fn validate(&self) -> Result<(), String> {
        let start = self.quiet_start_utc.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let end = self.quiet_end_utc.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if start.is_some() != end.is_some() {
            return Err("both quiet_start_utc and quiet_end_utc must be set together".into());
        }
        if let Some(s) = start {
            parse_hhmm(s).ok_or_else(|| format!("invalid quiet_start_utc {s:?}: expected HH:MM"))?;
        }
        if let Some(e) = end {
            parse_hhmm(e).ok_or_else(|| format!("invalid quiet_end_utc {e:?}: expected HH:MM"))?;
        }
        if let Some(url) = self.personal_webhook_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            palantarr_sdk::outbound::check_public_url(url).map_err(|why| format!("personal_webhook_url {why}"))?;
        }
        Ok(())
    }
}

/// One queued notification awaiting the scheduled digest job, kept as its
/// user's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedDigestItem {
    pub event_kind: String,
    pub title: String,
    pub body: String,
    pub at: DateTime<Utc>,
}

/// Maps a dotted event kind (`request.approved`, `media.available`, etc.) to a
/// user-facing preference category.
pub fn category_for_event(kind: &str) -> &'static str {
    let prefix = kind.split('.').next().unwrap_or(kind);
    match prefix {
        "request" => "requests",
        "media" => "media",
        "download" => "downloads",
        "job" => "jobs",
        "follow" => "follows",
        _ => "other",
    }
}

/// Matches an event kind against a comma-separated list of glob patterns
/// (supporting `*`, `prefix.*`, or exact match). An empty filter matches all.
pub fn event_matches_filter(event_kind: &str, filter: Option<&str>) -> bool {
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    raw.split(',').map(str::trim).filter(|p| !p.is_empty()).any(|pat| event_matches_pattern(event_kind, pat))
}

/// Matches a single event kind against one pattern (`*`, `prefix.*`, or exact).
pub fn event_matches_pattern(event_kind: &str, pattern: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        return event_kind == prefix || event_kind.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.'));
    }
    event_kind == pattern
}

/// Parses `"HH:MM"` into minutes since midnight UTC (`0..1440`).
pub fn parse_hhmm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let hour: u32 = h.parse().ok()?;
    let min: u32 = m.parse().ok()?;
    if hour < 24 && min < 60 { Some(hour * 60 + min) } else { None }
}

/// Returns true if `now` (UTC) falls within `[start, end)`.
///
/// Supports both daytime windows (`09:00`–`17:00`) and overnight wrap-around
/// windows (`22:00`–`07:00`). Returns `false` if either bound is missing,
/// invalid, or equal.
pub fn is_in_quiet_hours(now: DateTime<Utc>, start: Option<&str>, end: Option<&str>) -> bool {
    let (Some(s), Some(e)) = (start.and_then(parse_hhmm), end.and_then(parse_hhmm)) else {
        return false;
    };
    if s == e {
        return false;
    }
    let cur = now.hour() * 60 + now.minute();
    if s < e { cur >= s && cur < e } else { cur >= s || cur < e }
}

/// Combines a user's queued digest items into one summary [`Notification`].
/// A digest's lines for an assistant to summarise: fenced as data, with
/// anything that could close the fence taken out (the lines are titles and
/// text from events, not the user's).
pub fn summary_prompt(body: &str) -> String {
    format!("<events>\n{}\n</events>", body.replace(['<', '>'], " "))
}

pub fn format_digest(instance: &str, items: &[QueuedDigestItem], now: DateTime<Utc>) -> Notification {
    let count = items.len();
    let title = format!("{instance} digest ({count} update{})", if count == 1 { "" } else { "s" });
    let mut lines = Vec::with_capacity(count);
    for item in items.iter().take(20) {
        if item.body.is_empty() {
            lines.push(format!("- {}", item.title));
        } else {
            lines.push(format!("- {}: {}", item.title, item.body));
        }
    }
    if count > 20 {
        lines.push(format!("... and {} more", count - 20));
    }
    Notification {
        instance: instance.to_owned(),
        event_kind: "notifications.digest".into(),
        category: "digest".into(),
        severity: Severity::Info,
        title,
        body: lines.join("\n"),
        at: now,
    }
}
