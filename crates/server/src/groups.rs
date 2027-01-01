//! Groups an admin makes: `POST /api/v1/groups`, and `PUT` and `DELETE
//! /api/v1/groups/{id}`, for who manages users; they're listed with the
//! users ([`crate::users::list`]). The built-in ones can't be changed.
//!
//! A group's id names it everywhere (its users, frontends, plugins' own
//! rules) and is never used again, so renaming one breaks nothing, and a
//! rule left naming one that's gone is nobody's.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{post, put},
};
use palantarr_store::users::{GroupChange, GroupRecord};
use serde::Deserialize;

use crate::{
    api::{AppState, error},
    sent::Sent,
    users::{Can, DEFAULT_GROUP, GroupView, Permission, ToManageUsers, may_give, permissions_of, store_failed},
};

/// The longest label, in characters.
const LABEL_MAX: usize = 60;
/// The most of a label its id takes.
const ID_LABEL_MAX: usize = 24;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/groups", post(create)).route("/api/v1/groups/{id}", put(change).delete(remove))
}

#[derive(Deserialize)]
struct NewGroup {
    label: String,
    permissions: Vec<Permission>,
}

/// What a change leaves out stays.
#[derive(Deserialize)]
struct Changes {
    label: Option<String>,
    permissions: Option<Vec<Permission>>,
}

/// Makes a group.
async fn create(Can(admin, _): Can<ToManageUsers>, State(s): State<AppState>, Sent(b): Sent<NewGroup>) -> Response {
    let label = match clean_label(&b.label) {
        Ok(label) => label,
        Err(why) => return error(StatusCode::UNPROCESSABLE_ENTITY, why),
    };
    if let Err(refused) = may_give(&admin, &b.permissions) {
        return refused;
    }
    let made = GroupRecord { id: new_id(&label), label, builtin: false, permissions: names(&b.permissions) };
    if let Err(refused) = settled(s.store.add_group(&made).await, &made.label) {
        return refused;
    }
    crate::telemetry::audit(&admin.id, "group.create", "group", &made.id, &said(&made));
    (StatusCode::CREATED, Json(GroupView::from(made))).into_response()
}

/// Renames a group or changes what it may do, for everyone in it at once.
async fn change(
    Can(admin, _): Can<ToManageUsers>,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Sent(b): Sent<Changes>,
) -> Response {
    let was = match made_by_an_admin(&s, &id).await {
        Ok(g) => g,
        Err(refused) => return refused,
    };
    let label = match b.label.as_deref().map(clean_label).transpose() {
        Ok(label) => label.unwrap_or_else(|| was.label.clone()),
        Err(why) => return error(StatusCode::UNPROCESSABLE_ENTITY, why),
    };
    let could = permissions_of(&was);
    let may = b.permissions.unwrap_or_else(|| could.clone());
    let given: Vec<Permission> = may.iter().filter(|p| !could.contains(p)).copied().collect();
    if let Err(refused) = may_give(&admin, &given) {
        return refused;
    }
    let now = GroupRecord { label, permissions: names(&may), ..was.clone() };
    if let Err(refused) = settled(s.store.change_group(&now, &was.permissions).await, &now.label) {
        return refused;
    }
    s.users.forget_all();
    crate::telemetry::audit(&admin.id, "group.change", "group", &id, &said(&now));
    Json(GroupView::from(now)).into_response()
}

/// Removes a group nobody is in, and what named it here.
async fn remove(Can(admin, _): Can<ToManageUsers>, State(s): State<AppState>, Path(id): Path<String>) -> Response {
    let was = match made_by_an_admin(&s, &id).await {
        Ok(g) => g,
        Err(refused) => return refused,
    };
    let named: Vec<String> = s.users.named_admins().cloned().collect();
    if let Err(refused) = settled(s.store.remove_group(&id, &named, DEFAULT_GROUP).await, &was.label) {
        return refused;
    }
    s.users.forget_all();
    crate::telemetry::audit(&admin.id, "group.remove", "group", &id, &said(&was));
    match crate::frontends::forget_group(&s, &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(failed) => failed,
    }
}

/// The group `id`, refused when there's none or it's built in.
#[allow(clippy::result_large_err)]
async fn made_by_an_admin(s: &AppState, id: &str) -> Result<GroupRecord, Response> {
    match s.store.group(id).await {
        Ok(Some(g)) if g.builtin => {
            Err(error(StatusCode::CONFLICT, format!("{} is built in: it can't be changed or removed", g.label)))
        }
        Ok(Some(g)) => Ok(g),
        Ok(None) => Err(error(StatusCode::NOT_FOUND, format!("no group {id}"))),
        Err(e) => Err(store_failed(e)),
    }
}

/// What the store made of a change to the group called `label`: why it was
/// refused, answered.
#[allow(clippy::result_large_err)]
fn settled(done: palantarr_store::Result<Result<(), GroupChange>>, label: &str) -> Result<(), Response> {
    let why = match done {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(why)) => why,
        Err(e) => return Err(store_failed(e)),
    };
    Err(match why {
        GroupChange::NameTaken => error(StatusCode::CONFLICT, format!("another group is called {label}")),
        GroupChange::HasUsers(n) => {
            let users = if n == 1 { "1 user is".to_owned() } else { format!("{n} users are") };
            error(
                StatusCode::CONFLICT,
                format!("{users} in {label}, or expected to start there: move them to another group first"),
            )
        }
        GroupChange::Changed => {
            error(StatusCode::CONFLICT, format!("{label} was changed meanwhile: reload, and change it again"))
        }
        _ => error(StatusCode::NOT_FOUND, format!("{label} is gone")),
    })
}

fn clean_label(raw: &str) -> Result<String, String> {
    let label = raw.trim();
    match label.chars().count() {
        0 => Err("a group needs a name".into()),
        n if n > LABEL_MAX => Err(format!("a group's name is {LABEL_MAX} characters at most")),
        _ if label.chars().any(char::is_control) => Err("a group's name is one line of text".into()),
        _ => Ok(label.to_owned()),
    }
}

/// An id for a new group called `label`: readable, for where a setting
/// names a group, and random, so none is ever used twice.
fn new_id(label: &str) -> String {
    let mut id = String::new();
    for c in label.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.truncate(ID_LABEL_MAX);
    let id = if id.is_empty() { "group" } else { id.trim_end_matches('-') };
    format!("{id}-{}", &crate::grants::token()[..8])
}

/// `permissions` by name, each once.
fn names(permissions: &[Permission]) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for name in permissions.iter().map(|p| p.name()) {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// A group in the audit log.
fn said(g: &GroupRecord) -> String {
    format!("label={} permissions={}", g.label, g.permissions.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_readable_and_never_the_same_twice() {
        let id = new_id("Family & Friends");
        assert!(id.starts_with("family-friends-"), "{id}");
        assert_ne!(id, new_id("Family & Friends"));
        assert!(new_id("家族").starts_with("group-"));
        assert_eq!(new_id(&"a".repeat(60)).len(), ID_LABEL_MAX + 9);
        assert!(new_id("!!! Kids !!!").starts_with("kids-"));
    }
}
