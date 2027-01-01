//! The portal's rules, as an admin sets them: who may ask for what, and
//! whose asking is approved at once; rolling-window quotas; and which
//! plugin a request goes to.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::record::{Record, Status};

/// Granular per-media-type / variant / group access & auto-approve rule.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoApproveRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// When `false`, non-approvers matching this rule cannot request matching items.
    #[serde(default = "default_true")]
    pub allow: bool,
    /// When `true` (and `allow` is `true`), requests matching this rule skip approval.
    #[serde(default)]
    pub auto_approve: bool,
}

/// Rolling-window request quota scoped by media type, variant, and group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Maximum weighted request units allowed within `period_days`.
    pub limit: u32,
    /// Rolling window length in days (e.g. 1, 7, 30).
    pub period_days: u32,
    /// Weight per selected part when `parts` is non-empty (defaults to 1).
    #[serde(default = "default_one")]
    pub part_weight: u32,
}

/// Routes a request to a target plugin when multiple plugins take requests for a media type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Optional item field name to match (e.g. `genres`, `tags`, `language`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Expected field value (matched case-insensitively against scalar or array elements).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Target plugin id to route matching requests to.
    pub target_plugin: String,
}

/// Admin-managed portal configuration stored in plugin storage (`config/portal`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalConfig {
    #[serde(default)]
    pub auto_approve_rules: Vec<AutoApproveRule>,
    #[serde(default)]
    pub quotas: Vec<QuotaRule>,
    #[serde(default)]
    pub routing_rules: Vec<RoutingRule>,
}

/// Context used to evaluate [`RoutingRule`]s for an incoming request.
pub struct RouteContext<'a> {
    pub requested_plugin: &'a str,
    pub media_type: &'a str,
    pub variant: Option<&'a str>,
    pub user: &'a str,
    pub group: &'a str,
    pub fields: &'a BTreeMap<String, Value>,
}

/// Evaluates access and auto-approve decision for a request.
/// Returns `Ok(auto_approve)` or `Err(reason)` when blocked by a deny rule.
pub fn evaluate_access(
    config: &PortalConfig,
    media_type: &str,
    variant: Option<&str>,
    group: &str,
    is_approver: bool,
    global_auto_approve: bool,
) -> Result<bool, String> {
    if is_approver {
        return Ok(true);
    }
    for rule in &config.auto_approve_rules {
        if opt_eq(rule.media_type.as_deref(), media_type)
            && opt_variant_eq(rule.variant.as_deref(), variant)
            && opt_eq(rule.group.as_deref(), group)
        {
            if !rule.allow {
                return Err(format!("requests for {media_type} are not allowed for your group"));
            }
            return Ok(rule.auto_approve || global_auto_approve);
        }
    }
    Ok(global_auto_approve)
}

/// Weight of one request under a quota rule.
pub fn request_weight(parts: &[String], part_weight: u32) -> u32 {
    if parts.is_empty() { 1 } else { (parts.len() as u32).saturating_mul(part_weight.max(1)) }
}

/// Checks all applicable rolling-window quota rules for `owner`.
pub fn check_quotas(
    config: &PortalConfig,
    existing: &[Record],
    media_type: &str,
    variant: Option<&str>,
    group: &str,
    incoming_parts: &[String],
    now: DateTime<Utc>,
) -> Result<(), String> {
    for rule in &config.quotas {
        if rule.limit == 0 || rule.period_days == 0 {
            continue;
        }
        if !opt_eq(rule.media_type.as_deref(), media_type)
            || !opt_variant_eq(rule.variant.as_deref(), variant)
            || !opt_eq(rule.group.as_deref(), group)
        {
            continue;
        }
        let cutoff = now - Duration::days(i64::from(rule.period_days));
        let used: u32 = existing
            .iter()
            .filter(|r| !matches!(r.status, Status::Declined | Status::Failed))
            .filter(|r| r.created_at >= cutoff)
            .filter(|r| opt_eq(rule.media_type.as_deref(), &r.media_type))
            .filter(|r| opt_variant_eq(rule.variant.as_deref(), r.variant.as_deref()))
            .map(|r| request_weight(&r.parts, rule.part_weight))
            .fold(0u32, u32::saturating_add);
        let incoming = request_weight(incoming_parts, rule.part_weight);
        if used.saturating_add(incoming) > rule.limit {
            return Err(format!(
                "quota exceeded: {used}/{} used in the last {} day(s) (this request needs {incoming})",
                rule.limit, rule.period_days
            ));
        }
    }
    Ok(())
}

/// Chooses the target plugin for a request among `takers` (the plugins
/// taking requests for its media type, the admin's best first): the first
/// routing rule's that matches, else the one it names, else the first.
/// None when no taker fits, or the one it names isn't one.
pub fn resolve_target_plugin(config: &PortalConfig, takers: &[String], ctx: &RouteContext<'_>) -> Option<String> {
    let takes = |plugin: &str| takers.iter().any(|t| t == plugin);
    for rule in &config.routing_rules {
        let target = rule.target_plugin.trim();
        if target.is_empty() || !takes(target) {
            continue;
        }
        if !opt_eq(rule.media_type.as_deref(), ctx.media_type)
            || !opt_variant_eq(rule.variant.as_deref(), ctx.variant)
            || !opt_eq(rule.user.as_deref(), ctx.user)
            || !opt_eq(rule.group.as_deref(), ctx.group)
        {
            continue;
        }
        if let Some(f) = rule.field.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let Some(v) = rule.value.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !field_matches(ctx.fields, f, v) {
                continue;
            }
        }
        return Some(target.to_owned());
    }
    let req = ctx.requested_plugin.trim();
    if !req.is_empty() && !req.eq_ignore_ascii_case("auto") {
        return takes(req).then(|| req.to_owned());
    }
    takers.first().cloned()
}

fn default_true() -> bool {
    true
}

fn default_one() -> u32 {
    1
}

fn opt_eq(rule: Option<&str>, actual: &str) -> bool {
    match rule.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(want) => want.eq_ignore_ascii_case(actual.trim()),
    }
}

fn opt_variant_eq(rule: Option<&str>, actual: Option<&str>) -> bool {
    match rule.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(want) => actual.map(str::trim).is_some_and(|a| want.eq_ignore_ascii_case(a)),
    }
}

fn field_matches(fields: &BTreeMap<String, Value>, field: &str, expected: &str) -> bool {
    let want = expected.trim().to_ascii_lowercase();
    if want.is_empty() {
        return false;
    }
    let Some((_, val)) = fields.iter().find(|(k, _)| k.eq_ignore_ascii_case(field.trim())) else {
        return false;
    };
    match val {
        Value::String(s) => s.trim().to_ascii_lowercase() == want,
        Value::Number(n) => n.to_string().to_ascii_lowercase() == want,
        Value::Bool(b) => b.to_string() == want,
        Value::Array(items) => items.iter().any(|el| match el {
            Value::String(s) => s.trim().to_ascii_lowercase() == want,
            Value::Number(n) => n.to_string().to_ascii_lowercase() == want,
            Value::Bool(b) => b.to_string() == want,
            _ => false,
        }),
        _ => false,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::record::tests::sample_record;

    #[test]
    fn evaluate_access_enforces_group_gating_and_variant_auto_approve() {
        let cfg = PortalConfig {
            auto_approve_rules: vec![
                AutoApproveRule {
                    media_type: Some("movie".into()),
                    variant: Some("4k".into()),
                    group: Some("user".into()),
                    allow: false,
                    auto_approve: false,
                },
                AutoApproveRule {
                    media_type: Some("book".into()),
                    variant: None,
                    group: Some("user".into()),
                    allow: true,
                    auto_approve: true,
                },
            ],
            ..Default::default()
        };

        // 4K movie denied for regular user, allowed + auto-approved for approver.
        assert!(evaluate_access(&cfg, "movie", Some("4k"), "user", false, false).is_err());
        assert_eq!(evaluate_access(&cfg, "movie", Some("4k"), "user", true, false), Ok(true));
        // HD movie falls through to default (waiting).
        assert_eq!(evaluate_access(&cfg, "movie", Some("hd"), "user", false, false), Ok(false));
        // Books auto-approve for user group.
        assert_eq!(evaluate_access(&cfg, "book", None, "user", false, false), Ok(true));
    }

    #[test]
    fn quotas_enforce_rolling_window_and_part_weighting() {
        let now = Utc::now();
        let cfg = PortalConfig {
            quotas: vec![QuotaRule {
                media_type: Some("series".into()),
                variant: Some("4k".into()),
                group: Some("user".into()),
                limit: 5,
                period_days: 7,
                part_weight: 2,
            }],
            ..Default::default()
        };
        let existing = vec![
            // Within window: 2 parts * weight 2 = 4 units.
            sample_record("series", Some("4k"), vec!["s1", "s2"], now - Duration::days(2)),
            // Older than 7 days: ignored.
            sample_record("series", Some("4k"), vec!["s1", "s2", "s3"], now - Duration::days(10)),
            // Declined: ignored.
            Record {
                status: Status::Declined,
                ..sample_record("series", Some("4k"), vec!["s3"], now - Duration::days(1))
            },
        ];
        // Whole item (weight 1): 4 + 1 <= 5 -> OK.
        assert!(check_quotas(&cfg, &existing, "series", Some("4k"), "user", &[], now).is_ok());
        // 1 part (weight 2): 4 + 2 > 5 -> exceeded.
        assert!(check_quotas(&cfg, &existing, "series", Some("4k"), "user", &["s3".into()], now).is_err());
        // Different variant not affected.
        assert!(check_quotas(&cfg, &existing, "series", Some("hd"), "user", &["s3".into()], now).is_ok());
    }

    /// Where a request for a movie goes, with `takers` taking movies.
    fn routed(
        cfg: &PortalConfig,
        takers: &[&str],
        requested: &str,
        variant: Option<&str>,
        fields: &BTreeMap<String, Value>,
    ) -> Option<String> {
        let takers: Vec<String> = takers.iter().map(|&t| t.to_owned()).collect();
        let ctx = RouteContext {
            requested_plugin: requested,
            media_type: "movie",
            variant,
            user: "bo",
            group: "user",
            fields,
        };
        resolve_target_plugin(cfg, &takers, &ctx)
    }

    #[test]
    fn routing_rules_select_plugin_by_variant_group_or_field() {
        let takers = ["films-hd", "films-4k", "anime-films"];
        let cfg = PortalConfig {
            routing_rules: vec![
                RoutingRule {
                    media_type: Some("movie".into()),
                    field: Some("genre".into()),
                    value: Some("Anime".into()),
                    target_plugin: "anime-films".into(),
                    ..Default::default()
                },
                RoutingRule {
                    media_type: Some("movie".into()),
                    variant: Some("4k".into()),
                    target_plugin: "films-4k".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let anime_fields = BTreeMap::from([("genre".into(), json!(["Animation", "Anime"]))]);
        let empty = BTreeMap::new();
        assert_eq!(routed(&cfg, &takers, "films-hd", Some("4k"), &anime_fields), Some("anime-films".into()));
        assert_eq!(routed(&cfg, &takers, "films-hd", Some("4k"), &empty), Some("films-4k".into()));
        assert_eq!(routed(&cfg, &takers, "films-hd", Some("hd"), &empty), Some("films-hd".into()));
    }

    #[test]
    fn a_rule_naming_a_plugin_not_taking_the_type_is_passed_over() {
        let cfg = PortalConfig {
            routing_rules: vec![RoutingRule { target_plugin: "shows".into(), ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(routed(&cfg, &["films"], "auto", None, &BTreeMap::new()), Some("films".into()));
    }

    #[test]
    fn with_none_named_the_admins_first_taker_is_picked_not_the_first_by_id() {
        let cfg = PortalConfig::default();
        let empty = BTreeMap::new();
        assert_eq!(routed(&cfg, &["films-b", "films-a"], "auto", None, &empty), Some("films-b".into()));
        assert_eq!(routed(&cfg, &["films-b", "films-a"], "", None, &empty), Some("films-b".into()));
        assert_eq!(routed(&cfg, &[], "auto", None, &empty), None);
    }

    #[test]
    fn a_named_plugin_not_taking_the_type_is_refused() {
        let cfg = PortalConfig {
            routing_rules: vec![RoutingRule {
                variant: Some("4k".into()),
                target_plugin: "films-4k".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(routed(&cfg, &["films"], "shows", None, &BTreeMap::new()), None);
    }
}
