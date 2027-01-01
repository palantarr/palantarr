//! What admins do with frontends: the ones there are, made (or taken from a
//! plugin's ready-made ones), changed and removed, and which group is locked
//! to which.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_api::{CustomFrontend, CustomFrontendUpdate, FrontendBrandingOverride, GroupFrontendLock};
use palantarr_sdk::{PremadeFrontend, is_valid_frontend_slug};
use serde::{Deserialize, Serialize};

use super::{Refusal, StoredFrontends, change_stored, load_stored};
use crate::{
    api::{AppState, error},
    branding,
    sent::Sent,
    users::{Can, ToManagePlugins},
};

#[derive(Serialize)]
struct PremadeEntry {
    plugin: String,
    plugin_name: String,
    #[serde(flatten)]
    frontend: PremadeFrontend,
}

#[derive(Serialize)]
struct FrontendsOverview {
    frontends: Vec<CustomFrontend>,
    locks: Vec<GroupFrontendLock>,
    premade: Vec<PremadeEntry>,
}

#[derive(Deserialize, Default)]
pub struct PremadeEnableRequest {
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub allowed_groups: Option<Vec<String>>,
    #[serde(default)]
    pub clone: bool,
}

#[derive(Deserialize)]
pub struct LocksUpdate {
    pub locks: Vec<GroupFrontendLock>,
}

fn validate_branding_override(b: Option<&FrontendBrandingOverride>) -> Result<(), String> {
    let Some(b) = b else { return Ok(()) };
    if let Some(name) = b.app_name.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && (name.chars().count() > branding::APP_NAME_MAX_LEN || name.chars().any(char::is_control))
    {
        return Err("invalid branding app_name override".into());
    }
    if let Some(logo) = b.logo_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        branding::validate_logo(logo)?;
    }
    if let Some(theme) = b.theme.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && (theme.len() > branding::DEFAULT_THEME_MAX_LEN || theme.chars().any(char::is_control))
    {
        return Err("invalid branding theme override".into());
    }
    Ok(())
}

/// `GET /api/v1/frontends` (admins): configured frontends, group locks, and live
/// plugins' premade frontend templates.
pub async fn list(_: Can<ToManagePlugins>, State(s): State<AppState>) -> Response {
    let stored = match load_stored(&s.store).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let mut premade = Vec::new();
    for p in s.registry.live() {
        for f in &p.manifest.frontends {
            premade.push(PremadeEntry {
                plugin: p.manifest.id.clone(),
                plugin_name: p.manifest.name.clone(),
                frontend: f.clone(),
            });
        }
    }
    premade.sort_by(|a, b| (&a.plugin, &a.frontend.id).cmp(&(&b.plugin, &b.frontend.id)));
    Json(FrontendsOverview { frontends: stored.frontends, locks: stored.locks, premade }).into_response()
}

/// `POST /api/v1/frontends` (admins): create a custom frontend.
pub async fn create(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Sent(mut fe): Sent<CustomFrontend>,
) -> Response {
    fe.slug = fe.slug.trim().to_ascii_lowercase();
    fe.name = fe.name.trim().to_owned();
    fe.media_types = cleaned_types(fe.media_types);
    fe.keep = fe.keep.filter(palantarr_api::KeepRules::any);
    if !is_valid_frontend_slug(&fe.slug) {
        return error(
            StatusCode::BAD_REQUEST,
            "slug must be 1-48 lower-case letters, digits or hyphens and not reserved",
        );
    }
    if fe.name.is_empty() {
        return error(StatusCode::BAD_REQUEST, "name is required");
    }
    if let Err(why) = validate_branding_override(fe.branding.as_ref()) {
        return error(StatusCode::BAD_REQUEST, why);
    }

    let created = change_stored(&s.store, |stored| {
        if stored.frontends.iter().any(|f| f.slug == fe.slug) {
            return Err((StatusCode::CONFLICT, format!("frontend slug {:?} already exists", fe.slug)));
        }
        stored.frontends.push(fe.clone());
        Ok(())
    });
    if let Err(r) = created.await {
        return r;
    }
    crate::telemetry::audit(&admin.id, "frontend.create", "frontend", &fe.slug, &format!("name={}", fe.name));
    (StatusCode::CREATED, Json(fe)).into_response()
}

/// `PUT /api/v1/frontends/{slug}` (admins): update an existing custom frontend.
pub async fn update(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(slug): Path<String>,
    Sent(patch): Sent<CustomFrontendUpdate>,
) -> Response {
    if let Err(why) = validate_branding_override(patch.branding.as_ref()) {
        return error(StatusCode::BAD_REQUEST, why);
    }
    let updated = change_stored(&s.store, |stored| {
        let Some(fe) = stored.frontends.iter_mut().find(|f| f.slug == slug) else {
            return Err((StatusCode::NOT_FOUND, format!("no frontend {slug}")));
        };
        patch_frontend(fe, patch).map_err(|why| (StatusCode::BAD_REQUEST, why.to_owned()))?;
        Ok(fe.clone())
    });
    let updated = match updated.await {
        Ok(fe) => fe,
        Err(r) => return r,
    };
    crate::telemetry::audit(
        &admin.id,
        "frontend.update",
        "frontend",
        &slug,
        &format!("enabled={} public={}", updated.enabled, updated.public),
    );
    Json(updated).into_response()
}

/// `types`, each named once, blanks dropped.
fn cleaned_types(types: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let named = types.into_iter().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    named.filter(|t| seen.insert(t.clone())).collect()
}

/// `patch` applied to `fe`: what it leaves out stays as it was; a blank
/// description, branding with nothing in it, or rules that keep nothing,
/// clears it.
fn patch_frontend(fe: &mut CustomFrontend, patch: CustomFrontendUpdate) -> Result<(), &'static str> {
    fn set<T>(field: &mut T, value: Option<T>) {
        if let Some(v) = value {
            *field = v;
        }
    }
    let blank = |s: Option<&str>| s.is_none_or(|s| s.trim().is_empty());
    if let Some(name) = patch.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("name must not be empty");
        }
        fe.name = trimmed.to_owned();
    }
    if let Some(desc) = patch.description {
        fe.description = (!blank(Some(&desc))).then(|| desc.trim().to_owned());
    }
    set(&mut fe.enabled, patch.enabled);
    set(&mut fe.public, patch.public);
    set(&mut fe.allowed_groups, patch.allowed_groups);
    set(&mut fe.views, patch.views);
    set(&mut fe.widgets, patch.widgets);
    set(&mut fe.allow_search, patch.allow_search);
    set(&mut fe.hide_sidebar, patch.hide_sidebar);
    set(&mut fe.large, patch.large);
    set(&mut fe.media_types, patch.media_types.map(cleaned_types));
    if let Some(keep) = patch.keep {
        fe.keep = keep.any().then_some(keep);
    }
    if let Some(b) = patch.branding {
        let empty = blank(b.app_name.as_deref()) && blank(b.logo_url.as_deref()) && blank(b.theme.as_deref());
        fe.branding = (!empty).then_some(b);
    }
    Ok(())
}

/// `DELETE /api/v1/frontends/{slug}` (admins): delete a custom frontend and any
/// group locks pointing to it.
pub async fn delete(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(slug): Path<String>,
) -> Response {
    let deleted = change_stored(&s.store, |stored| {
        let before = stored.frontends.len();
        stored.frontends.retain(|f| f.slug != slug);
        if stored.frontends.len() == before {
            return Err((StatusCode::NOT_FOUND, format!("no frontend {slug}")));
        }
        stored.locks.retain(|l| l.frontend_slug != slug);
        Ok(())
    });
    if let Err(r) = deleted.await {
        return r;
    }
    crate::telemetry::audit(&admin.id, "frontend.delete", "frontend", &slug, "deleted");
    StatusCode::NO_CONTENT.into_response()
}

/// `POST /api/v1/frontends/premade/{plugin}/{id}` (admins): one-click enable or
/// clone a plugin's premade frontend template.
pub async fn enable_premade(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path((plugin_id, premade_id)): Path<(String, String)>,
    body: Option<Sent<PremadeEnableRequest>>,
) -> Response {
    let opts = body.map(|Sent(b)| b).unwrap_or_default();
    let Some(plugin) = s.registry.find(&plugin_id) else {
        return error(StatusCode::NOT_FOUND, format!("no live plugin {plugin_id}"));
    };
    let Some(tpl) = plugin.manifest.frontends.iter().find(|f| f.id == premade_id).cloned() else {
        return error(StatusCode::NOT_FOUND, format!("{plugin_id} has no premade frontend {premade_id}"));
    };

    let cloned = opts.clone;
    let made = change_stored(&s.store, |stored| {
        if !opts.clone
            && opts.slug.is_none()
            && let Some(existing) = stored.frontends.iter().find(|f| {
                f.source_plugin.as_deref() == Some(&plugin_id) && f.source_premade_id.as_deref() == Some(&premade_id)
            })
        {
            return Ok((existing.clone(), false));
        }
        let slug = premade_slug(stored, &tpl.default_slug, opts.slug.as_deref())?;
        let fe = CustomFrontend {
            slug,
            name: opts.name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&tpl.name).to_owned(),
            description: tpl.description,
            enabled: true,
            public: false,
            allowed_groups: opts.allowed_groups.unwrap_or_default(),
            views: tpl.views,
            widgets: tpl.widgets,
            allow_search: tpl.allow_search,
            hide_sidebar: tpl.hide_sidebar,
            large: tpl.large,
            media_types: tpl.media_types,
            keep: tpl.keep,
            branding: None,
            source_plugin: Some(plugin_id.clone()),
            source_premade_id: Some(premade_id.clone()),
        };
        stored.frontends.push(fe.clone());
        Ok((fe, true))
    });
    let fe = match made.await {
        Ok((existing, false)) => return Json(existing).into_response(),
        Ok((fe, true)) => fe,
        Err(r) => return r,
    };
    crate::telemetry::audit(
        &admin.id,
        "frontend.enable_premade",
        "frontend",
        &fe.slug,
        &format!("source={plugin_id}:{premade_id} clone={cloned}"),
    );
    (StatusCode::CREATED, Json(fe)).into_response()
}

/// The slug for a premade frontend enabled: `explicit` if it's valid and
/// free, else the template's `default` or the first free `default-<n>`.
fn premade_slug(stored: &StoredFrontends, default: &str, explicit: Option<&str>) -> Result<String, Refusal> {
    let taken = |slug: &str| stored.frontends.iter().any(|f| f.slug == slug);
    if let Some(explicit) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let slug = explicit.to_ascii_lowercase();
        if !is_valid_frontend_slug(&slug) {
            return Err((StatusCode::BAD_REQUEST, "invalid frontend slug".into()));
        }
        if taken(&slug) {
            return Err((StatusCode::CONFLICT, format!("frontend slug {slug:?} already exists")));
        }
        return Ok(slug);
    }
    let mut candidate = default.to_owned();
    let mut n = 2u32;
    while taken(&candidate) {
        candidate = format!("{default}-{n}");
        n += 1;
    }
    Ok(candidate)
}

/// `PUT /api/v1/frontends/locks` (admins): sets per-group frontend lock-in rules.
pub async fn set_locks(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Sent(input): Sent<LocksUpdate>,
) -> Response {
    let kept = change_stored(&s.store, |stored| {
        let mut seen = BTreeSet::new();
        let mut cleaned = Vec::new();
        for lock in input.locks {
            let group = lock.group.trim().to_ascii_lowercase();
            let slug = lock.frontend_slug.trim().to_ascii_lowercase();
            if group.is_empty() || slug.is_empty() {
                continue;
            }
            if group == "admin" {
                return Err((StatusCode::BAD_REQUEST, "the admin group cannot be locked to a custom frontend".into()));
            }
            if !stored.frontends.iter().any(|f| f.slug == slug) {
                return Err((StatusCode::BAD_REQUEST, format!("unknown frontend slug {slug:?}")));
            }
            if seen.insert(group.clone()) {
                cleaned.push(GroupFrontendLock { group, frontend_slug: slug });
            }
        }
        stored.locks = cleaned.clone();
        Ok(cleaned)
    });
    let cleaned = match kept.await {
        Ok(cleaned) => cleaned,
        Err(r) => return r,
    };
    crate::telemetry::audit(&admin.id, "frontend.locks", "frontend", "locks", &format!("count={}", cleaned.len()));
    Json(serde_json::json!({ "locks": cleaned })).into_response()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{super::tests::a_frontend, *};

    #[test]
    fn a_patch_changes_only_what_it_names() {
        let mut fe = a_frontend(false);
        fe.description = Some("The desk".into());
        let patch = |v: serde_json::Value| -> CustomFrontendUpdate { serde_json::from_value(v).unwrap() };

        let before = fe.clone();
        assert_eq!(patch_frontend(&mut fe, patch(json!({}))), Ok(()));
        assert_eq!(fe, before, "nothing named, nothing changed");

        assert_eq!(patch_frontend(&mut fe, patch(json!({ "name": " \t" }))), Err("name must not be empty"));
        assert_eq!(fe.name, "Desk");

        patch_frontend(&mut fe, patch(json!({ "name": " Front ", "branding": { "theme": "dark" } }))).unwrap();
        assert_eq!(fe.name, "Front");
        assert_eq!(fe.description.as_deref(), Some("The desk"));
        assert_eq!(fe.branding.as_ref().and_then(|b| b.theme.as_deref()), Some("dark"));

        patch_frontend(&mut fe, patch(json!({ "description": " Desk two ", "branding": { "logo_url": " " } })))
            .unwrap();
        assert_eq!(fe.description.as_deref(), Some("Desk two"));
        assert_eq!(fe.branding, None, "branding with nothing in it clears it");

        patch_frontend(&mut fe, patch(json!({ "description": "" }))).unwrap();
        assert_eq!(fe.description, None);

        let keep = json!({ "requested": true, "tags": ["holiday"] });
        patch_frontend(&mut fe, patch(json!({ "media_types": ["tape", " tape ", ""], "keep": keep }))).unwrap();
        assert_eq!(fe.media_types, ["tape"], "each once");
        assert_eq!(fe.keep.as_ref().map(|k| k.tags.clone()), Some(vec!["holiday".to_owned()]));
        patch_frontend(&mut fe, patch(json!({ "name": "Front" }))).unwrap();
        assert!(fe.keep.is_some() && fe.media_types == ["tape"], "left as they were");
        patch_frontend(&mut fe, patch(json!({ "media_types": [], "keep": {} }))).unwrap();
        assert_eq!((fe.media_types.len(), &fe.keep), (0, &None), "rules that keep nothing clear them");
    }
}
