//! Age restriction: per-group and per-user limits an admin sets, applied by
//! palantarr's server to everything a user sees (the `policy` capability).
//! Installed from the store; it acts with `manage_users`, once an admin
//! approves it.
//!
//! A limit is a maximum age (items rated above it are hidden), whether
//! unrated items are hidden, and media types hidden outright. A user's own
//! limit replaces their group's; with neither, nothing is hidden. Items
//! carry a `content_rating` whose `min_age` is their plugin's own mapping.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, Doc, Manifest, NamesUsers, OfferedCapability, PolicyAnswer, PolicyItem, PolicyQuery, PolicyUser,
    Section, Ui, View,
    runtime::{Expect, Plugin, PluginError, UiFile, host},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ID: &str = "age-restriction";

const COLLECTION: &str = "limits";
const KEY: &str = "all";

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M12 3 4 6v6c0 4.5 3.4 8.3 8 9 4.6-.7 8-4.5 8-9V6z'/%3E%3Cpath d='M9 12h6'/%3E%3C/svg%3E";

/// Whether a field rule denies matching items or requires a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldRuleMode {
    /// Hide items whose field contains any of `values`.
    Deny,
    /// Hide items unless their field contains at least one of `values`.
    Allow,
}

/// A generic content-limit rule evaluated against `PolicyItem::fields`
/// (e.g. `genres`, `tags`, `streaming_service`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldRule {
    pub field: String,
    pub mode: FieldRuleMode,
    #[serde(default)]
    pub values: Vec<String>,
}

impl FieldRule {
    fn allows(&self, fields: &BTreeMap<String, Value>) -> bool {
        let field = self.field.trim();
        let wanted: Vec<&str> = self.values.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if field.is_empty() || wanted.is_empty() {
            return true;
        }
        let present = fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(field))
            .map(|(_, v)| extract_field_values(v))
            .unwrap_or_default();
        let matched = present.iter().any(|p| wanted.iter().any(|w| p.eq_ignore_ascii_case(w)));
        match self.mode {
            FieldRuleMode::Deny => !matched,
            FieldRuleMode::Allow => matched,
        }
    }
}

fn extract_field_values(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.trim().to_owned()],
        Value::Number(n) => vec![n.to_string()],
        Value::Bool(b) => vec![b.to_string()],
        Value::Array(arr) => arr.iter().flat_map(extract_field_values).collect(),
        _ => vec![],
    }
}

/// What one group or user may see.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// Items rated for older than this are hidden. None: no age limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_age: Option<u32>,
    /// Hide items with no rating.
    #[serde(default)]
    pub hide_unrated: bool,
    /// Media types hidden outright.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_types: Vec<String>,
    /// Generic field-based deny/allow content rules (genres, tags, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_rules: Vec<FieldRule>,
}

impl Limit {
    pub fn allows(&self, item: &PolicyItem) -> bool {
        if self.hidden_types.iter().any(|t| t.eq_ignore_ascii_case(&item.media_type)) {
            return false;
        }
        let age_ok = match (item.min_age(), self.max_age) {
            (None, None) => !self.hide_unrated,
            (Some(_), None) => true,
            (Some(age), Some(max)) => age <= max,
            (None, Some(_)) => !self.hide_unrated,
        };
        if !age_ok {
            return false;
        }
        self.field_rules.iter().all(|rule| rule.allows(&item.fields))
    }
}

/// Every limit set: by group id, and by user id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default)]
    pub groups: BTreeMap<String, Limit>,
    #[serde(default)]
    pub users: BTreeMap<String, Limit>,
}

impl Limits {
    /// The user's own limit, else their group's, else none.
    pub fn for_user(&self, user: &PolicyUser) -> Option<&Limit> {
        self.users.get(&user.id).or_else(|| self.groups.get(&user.group))
    }

    pub fn verdicts(&self, q: &PolicyQuery) -> Vec<bool> {
        match self.for_user(&q.user) {
            Some(limit) => q.items.iter().map(|i| limit.allows(i)).collect(),
            None => vec![true; q.items.len()],
        }
    }
}

/// The age-restriction plugin.
#[derive(Clone, Default)]
pub struct AgeRestriction;

/// What's stored, and its version (0: nothing yet).
async fn stored() -> Result<(Limits, i64), PluginError> {
    let h = host().ok_or_else(|| PluginError::upstream("not registered with a server"))?;
    Ok(match h.store().get::<Limits>(COLLECTION, KEY).await.map_err(PluginError::upstream)? {
        Some(d) => (d.value, d.version),
        None => (Limits::default(), 0),
    })
}

/// A change to one group's or user's limit; `limit` None removes it.
#[derive(Deserialize)]
struct Change {
    scope: String,
    id: String,
    limit: Option<Limit>,
    /// The version the change was made against.
    version: i64,
}

impl Change {
    /// Sets or clears its group's or user's limit in `limits`.
    fn apply(self, limits: &mut Limits) -> Result<(), PluginError> {
        let map = match self.scope.as_str() {
            "group" => &mut limits.groups,
            "user" => &mut limits.users,
            _ => return Err(PluginError::BadRequest("scope is group or user".into())),
        };
        match self.limit {
            Some(l) => map.insert(self.id, l),
            None => map.remove(&self.id),
        };
        Ok(())
    }
}

/// A change made against a version that's no longer the stored one.
fn changed_meanwhile() -> PluginError {
    PluginError::BadRequest("changed since you opened it: reload".into())
}

/// For the admin's screen: the limits and their version, and the users,
/// groups and media types to set them for.
async fn limits_view(h: &palantarr_sdk::runtime::Host) -> Result<Value, PluginError> {
    let (limits, version) = stored().await?;
    let users = h.users().await.map_err(PluginError::upstream)?;
    let types = h.media_types().await.map_err(PluginError::upstream)?;
    let types: Vec<Value> =
        types.into_iter().map(|t| json!({ "id": t.media_type.id, "name": t.media_type.name })).collect();
    Ok(
        json!({ "limits": limits, "version": version, "users": users.users, "groups": users.groups, "media_types": types }),
    )
}

/// Sets or clears one limit, as `who` asked in `body`: only over the version
/// it was made against, and audited.
async fn change_limit(h: &palantarr_sdk::runtime::Host, who: &str, body: Option<Value>) -> Result<Value, PluginError> {
    let c: Change = serde_json::from_value(body.unwrap_or_default())
        .map_err(|e| PluginError::BadRequest(format!("not a change: {e}")))?;
    let (mut limits, version) = stored().await?;
    if version != c.version {
        return Err(changed_meanwhile());
    }
    let audit =
        (if c.limit.is_none() { "policy.limit_clear" } else { "policy.limit_set" }, c.scope.clone(), c.id.clone());
    c.apply(&mut limits)?;
    let expect = if version == 0 { Expect::Absent } else { Expect::Version(version) };
    let v = h
        .store()
        .put(COLLECTION, KEY, &limits, expect)
        .await
        .map_err(PluginError::upstream)?
        .map_err(|_| changed_meanwhile())?;
    palantarr_sdk::log::audit(who, audit.0, &audit.1, &audit.2, &format!("version={v}"));
    Ok(json!({ "limits": limits, "version": v }))
}

#[async_trait]
impl Plugin for AgeRestriction {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Access],
            names_users: vec![NamesUsers::not_theirs(COLLECTION, "what each user may see is the admin's to say")],
            id: ID.into(),
            name: "Age restriction".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            views: vec![View {
                id: "limits".into(),
                label: "Age limits".into(),
                icon: Some(ICON.into()),
                section: Section::Admin,
                order: 20,
                ui: Ui { module: "limits.js".into(), element: "palantarr-age-limits".into() },
                needs: Some("manage_users".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            docs: vec![
                Doc::operating("Age restriction", "Age restriction hides titles from people who shouldn't see them."),
                Doc::administering("Age restriction", "Per-group and per-user age limits."),
            ],
            acts_with: vec!["manage_users".into()],
            ..Default::default()
        }
    }

    // A read that fails is an error, and the server then shows the user
    // nothing: this never answers "allowed" without having read the limits.
    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        let (limits, _) = stored().await?;
        Ok(PolicyAnswer { allowed: limits.verdicts(&q) })
    }

    async fn app(&self, r: AppRequest) -> Result<Value, PluginError> {
        let caller = palantarr_sdk::runtime::require("manage_users")?;
        let h = host().ok_or_else(|| PluginError::upstream("not registered with a server"))?;
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "limits") => limits_view(&h).await,
            ("POST", "limits") => change_limit(&h, &caller.user, r.body).await,
            _ => Err(PluginError::BadRequest(format!("no {} {}", r.method, r.path))),
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "limits.js" => Some(UiFile::module(include_str!("../ui/limits.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(AgeRestriction, AgeRestriction);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn item(media_type: &str, min_age: Option<u32>) -> PolicyItem {
        PolicyItem {
            plugin: "p".into(),
            media_type: media_type.into(),
            item_id: "i".into(),
            content_rating: palantarr_sdk::ContentRating::of(None, min_age),
            fields: BTreeMap::new(),
        }
    }

    fn item_with_fields(media_type: &str, min_age: Option<u32>, fields: BTreeMap<String, Value>) -> PolicyItem {
        PolicyItem {
            plugin: "p".into(),
            media_type: media_type.into(),
            item_id: "i".into(),
            content_rating: palantarr_sdk::ContentRating::of(None, min_age),
            fields,
        }
    }

    fn user(id: &str, group: &str) -> PolicyUser {
        PolicyUser { id: id.into(), group: group.into() }
    }

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(AgeRestriction.manifest().problems(), Vec::<String>::new());
    }

    #[test]
    fn a_limit_hides_what_is_rated_above_it_and_unrated_if_asked() {
        let teen =
            Limit { max_age: Some(13), hide_unrated: true, hidden_types: vec!["game".into()], field_rules: vec![] };
        assert!(teen.allows(&item("movie", Some(12))));
        assert!(teen.allows(&item("movie", Some(13))));
        assert!(!teen.allows(&item("movie", Some(15))));
        assert!(!teen.allows(&item("movie", None)));
        assert!(!teen.allows(&item("game", Some(3))));
        let lenient = Limit { hide_unrated: false, ..teen };
        assert!(lenient.allows(&item("movie", None)));
        let no_age = Limit { max_age: None, hide_unrated: true, hidden_types: vec![], field_rules: vec![] };
        assert!(no_age.allows(&item("movie", Some(18))));
        assert!(!no_age.allows(&item("movie", None)));
    }

    #[test]
    fn field_rules_enforce_deny_and_allow_case_insensitively() {
        let limit = Limit {
            field_rules: vec![
                FieldRule {
                    field: "genre".into(),
                    mode: FieldRuleMode::Deny,
                    values: vec!["Horror".into(), "Thriller".into()],
                },
                FieldRule {
                    field: "streaming_service".into(),
                    mode: FieldRuleMode::Allow,
                    values: vec!["PBS".into(), "Archive".into()],
                },
            ],
            ..Default::default()
        };
        let allowed = item_with_fields(
            "movie",
            Some(7),
            BTreeMap::from([("genre".into(), json!(["Comedy", "Family"])), ("streaming_service".into(), json!("pbs"))]),
        );
        let denied_genre = item_with_fields(
            "movie",
            Some(7),
            BTreeMap::from([("genre".into(), json!(["horror", "Comedy"])), ("streaming_service".into(), json!("PBS"))]),
        );
        let denied_service = item_with_fields(
            "movie",
            Some(7),
            BTreeMap::from([("genre".into(), json!(["Comedy"])), ("streaming_service".into(), json!("Other"))]),
        );
        let missing_service = item_with_fields("movie", Some(7), BTreeMap::from([("genre".into(), json!(["Comedy"]))]));
        assert!(limit.allows(&allowed));
        assert!(!limit.allows(&denied_genre));
        assert!(!limit.allows(&denied_service));
        assert!(!limit.allows(&missing_service), "allow rule fails closed when field is missing");
    }

    #[test]
    fn a_users_own_limit_replaces_their_groups_and_none_hides_nothing() {
        let limits = Limits {
            groups: BTreeMap::from([("guest".into(), Limit { max_age: Some(7), ..Default::default() })]),
            users: BTreeMap::from([("teen@x".into(), Limit { max_age: Some(13), ..Default::default() })]),
        };
        let items = vec![item("movie", Some(5)), item("movie", Some(12)), item("movie", Some(18))];
        let ask = |u| limits.verdicts(&PolicyQuery { user: u, items: items.clone() });
        assert_eq!(ask(user("g@x", "guest")), [true, false, false]);
        assert_eq!(ask(user("teen@x", "guest")), [true, true, false]);
        assert_eq!(ask(user("a@x", "user")), [true, true, true]);
    }
}
