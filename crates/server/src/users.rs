//! Users and their groups, and what each group may do.
//!
//! A user is recorded the first time they're seen. Admins are named by the
//! deployment (`PALANTARR_ADMINS`): a server behind a login refuses to start
//! without one (`start::admins`). A state built with none (tests) makes the
//! first user recorded admin. With no login, the one `default` user is
//! admin. Every
//! check is of a [`Permission`], never of a group's name.

use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{FromRequestParts, Path, Query, State},
    http::{HeaderMap, StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use palantarr_store::{
    Store,
    users::{ExpectedUser, GroupChange, GroupRecord, UserRecord},
};
use serde::{Deserialize, Serialize};

use crate::{
    api::{AppState, error},
    auth::{DEFAULT_USER, PluginCaller, User},
    broker::Types,
    sent::Sent,
};
use palantarr_sdk::sync::Locked as _;

/// What a user may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// The library, calendar, search, plugins' screens.
    Browse,
    /// Make and withdraw their own requests.
    Request,
    /// Keep their own settings.
    OwnSettings,
    /// Approve and decline everyone's requests.
    ApproveRequests,
    /// Plugins' settings, installs and registries.
    ManagePlugins,
    /// Users and their groups.
    ManageUsers,
    /// Run the Doctor's fixes.
    RunFixes,
    /// Take owned media files, and bundles of them, out of palantarr.
    DownloadMedia,
    /// Keep a title offline inside the app, on a device of theirs.
    KeepOffline,
}

use Permission::*;

impl Permission {
    /// Its name, as plugins see it (`approve_requests`).
    pub fn name(self) -> &'static str {
        match self {
            Browse => "browse",
            Request => "request",
            OwnSettings => "own_settings",
            ApproveRequests => "approve_requests",
            ManagePlugins => "manage_plugins",
            ManageUsers => "manage_users",
            RunFixes => "run_fixes",
            DownloadMedia => "download_media",
            KeepOffline => "keep_offline",
        }
    }
}

/// A built-in group's permissions; none for any other.
fn built_in(group: &str) -> Option<&'static [Permission]> {
    Some(match group {
        "admin" => &[
            Browse,
            Request,
            OwnSettings,
            ApproveRequests,
            ManagePlugins,
            ManageUsers,
            RunFixes,
            DownloadMedia,
            KeepOffline,
        ],
        "user" => EVERYDAY,
        "guest" => &[Browse],
        _ => return None,
    })
}

/// What the group `g` may do: a built-in one's permissions, or those an
/// admin chose (a name that's no permission gives none).
pub fn permissions_of(g: &GroupRecord) -> Vec<Permission> {
    match built_in(&g.id) {
        Some(p) => p.to_vec(),
        None => g.permissions.iter().filter_map(|n| serde_json::from_value(n.as_str().into()).ok()).collect(),
    }
}

/// What the group `group` may do; one that isn't there, nothing.
pub async fn permissions(store: &Store, group: &str) -> palantarr_store::Result<Vec<Permission>> {
    if let Some(p) = built_in(group) {
        return Ok(p.to_vec());
    }
    Ok(store.group(group).await?.map(|g| permissions_of(&g)).unwrap_or_default())
}

/// What a user may do on their own account: a plugin acting for them may
/// always use these. The rest are an admin's, and a plugin uses one only
/// when it declares it (`Manifest::acts_with`) and an admin approves it.
const EVERYDAY: &[Permission] = &[Browse, Request, OwnSettings, DownloadMedia, KeepOffline];

/// The grant an admin approves for a plugin to act with `permission`.
pub fn acts_with_grant(permission: &str) -> String {
    format!("{}{permission}", palantarr_sdk::Manifest::ACTS_WITH_APPROVAL)
}

/// Whether `approver` may approve `grant` for a plugin: a permission to act
/// with only if they hold it themselves; another plugin's capability, yes.
pub fn may_approve(approver: &crate::auth::User, grant: &str) -> bool {
    grant.strip_prefix(palantarr_sdk::Manifest::ACTS_WITH_APPROVAL).is_none_or(|permission| approver.may(permission))
}

/// `permissions`, as a plugin acting for their user may use them: the
/// everyday ones, and those it declares and an admin approved.
pub async fn scoped_to_plugin(s: &AppState, plugin: &str, permissions: Vec<Permission>) -> Vec<Permission> {
    let Some(p) = s.registry.find(plugin) else {
        return permissions.into_iter().filter(|p| EVERYDAY.contains(p)).collect();
    };
    let mut kept = Vec::new();
    for permission in permissions {
        let allowed = EVERYDAY.contains(&permission)
            || (p.manifest.acts_with.iter().any(|a| a == permission.name())
                && s.store
                    .capability_grant(plugin, &acts_with_grant(permission.name()))
                    .await
                    .is_ok_and(|g| g == Some(true)));
        if allowed {
            kept.push(permission);
        }
    }
    kept
}

/// Whether `plugin` keeps anything for the user `id`; unsure is no.
pub async fn kept_for(s: &AppState, plugin: &str, id: &str) -> bool {
    s.store.keeps_for(plugin, id).await.unwrap_or_else(|e| {
        tracing::error!(%plugin, error = %e, "a user it keeps nothing for, as far as is known");
        false
    })
}

/// The user `id` as the server last knew them, with their group, when
/// they may browse: none if they never signed in, or when that can't be
/// read, which is logged. Nobody is recorded.
pub async fn known(s: &AppState, id: &str) -> Option<User> {
    let unread =
        |e: &palantarr_store::StoreError| tracing::error!(error = %e, "who a user is can't be read: taken for nobody");
    let seen = s.store.user(id).await.inspect_err(unread).ok()?;
    let name = seen.as_ref().map_or(id, |u| &u.name).to_owned();
    let group = if s.users.is_named_admin(id) || (!s.require_auth && id == DEFAULT_USER) {
        "admin".to_owned()
    } else {
        seen?.group
    };
    let mut user = User {
        permissions: permissions(&s.store, &group).await.inspect_err(unread).ok()?,
        group,
        ..User::named(id, name, true)
    };
    let locked = crate::frontends::locked_frontend(s, &user).await.ok()?; // told: by locked_frontend
    user.types = locked.map(|fe| Types::listed(&fe.media_types)).unwrap_or_default();
    user.can(Browse).then_some(user)
}

/// The user `id`, as `plugin` acts for them on its own account (with no
/// grant, from a job): only one it keeps something for (any, acting with
/// `manage_users`), who signed in and may browse, with what it may use of
/// their permissions ([`scoped_to_plugin`]). It learns of no one else.
pub async fn acted_for(s: &AppState, plugin: &str, id: &str) -> Option<User> {
    let lists_users = scoped_to_plugin(s, plugin, vec![ManageUsers]).await == [ManageUsers];
    if !lists_users && !kept_for(s, plugin, id).await {
        return None;
    }
    let user = known(s, id).await?;
    let permissions = scoped_to_plugin(s, plugin, user.permissions.clone()).await;
    Some(User { permissions, via: Some(plugin.to_owned()), ..user })
}

/// Whom a plugin-port call is for: the user whose grant it shows
/// (`granted`, as `auth::acting_for` reads it), or, on the plugin's own
/// account, the one it names (`for_user`), as far as [`acted_for`] lets it.
#[allow(clippy::result_large_err)]
pub async fn asked_for(
    s: &AppState,
    plugin: &str,
    granted: Option<Result<User, Response>>,
    for_user: Option<&str>,
) -> Result<User, Response> {
    match (granted, for_user) {
        (Some(Ok(user)), Some(named)) if named != user.id => {
            Err(error(StatusCode::FORBIDDEN, "for_user names someone on a plugin's own account, not with a grant"))
        }
        (Some(user), _) => user,
        (None, None) => Err(error(
            StatusCode::UNAUTHORIZED,
            "no grant: a plugin acts for a user with the grant it was called with, or names one (for_user)",
        )),
        (None, Some(id)) => acted_for(s, plugin, id)
            .await
            .ok_or_else(|| error(StatusCode::FORBIDDEN, format!("{plugin} acts for no user {id}"))),
    }
}

/// Whom a plugin asks about, on its own account.
#[derive(Deserialize)]
pub struct MeOf {
    #[serde(default)]
    for_user: Option<String>,
}

/// `GET /api/v1/me` (plugin port): the user a plugin acts for, with their
/// group and permissions now: whose grant it shows, or the one it names
/// ([`asked_for`]).
pub async fn me_for_plugin(
    caller: PluginCaller,
    headers: HeaderMap,
    State(s): State<AppState>,
    user: Result<User, Response>,
    Query(q): Query<MeOf>,
) -> Response {
    let granted = crate::auth::acting_for(&headers, user);
    match asked_for(&s, &caller.plugin, granted, q.for_user.as_deref()).await {
        Ok(user) => crate::api::me(State(s), user).await,
        Err(refused) => refused,
    }
}

/// The group new users join.
pub const DEFAULT_GROUP: &str = "user";

/// How long a user's group, and what it may do, is trusted before it's
/// read again.
const FRESH: Duration = Duration::from_secs(30);

/// A user's group, and what it may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub group: String,
    pub permissions: Vec<Permission>,
}

/// Who's in which group: the store, the deployment's admins, and a short
/// cache in front of them.
#[derive(Clone, Default)]
pub struct Users {
    /// Named by the deployment, lowercased. Empty: the first user is admin.
    admins: Arc<HashSet<String>>,
    seen: Arc<Mutex<HashMap<String, (Standing, Instant)>>>,
}

impl Users {
    pub fn new(admins: impl IntoIterator<Item = String>) -> Self {
        let admins = admins.into_iter().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).collect();
        Users { admins: Arc::new(admins), seen: Default::default() }
    }

    /// Admins named by the deployment: their group can't be changed in the app.
    pub fn is_named_admin(&self, id: &str) -> bool {
        self.admins.contains(id)
    }

    pub fn named_admins(&self) -> impl Iterator<Item = &String> {
        self.admins.iter()
    }

    /// `user`'s group now, and what it may do: recording them if they're new.
    pub async fn standing_of(&self, store: &Store, user: &User) -> palantarr_store::Result<Standing> {
        let admin = || Standing { group: "admin".into(), permissions: built_in("admin").unwrap_or_default().to_vec() };
        if !user.signed_in && user.id == DEFAULT_USER {
            return Ok(admin());
        }
        if self.admins.contains(&user.id) {
            // Still recorded, so admins can see who's been here.
            self.record(store, user).await?;
            return Ok(admin());
        }
        if let Some((standing, at)) = self.seen.locked().get(&user.id)
            && at.elapsed() < FRESH
        {
            return Ok(standing.clone());
        }
        let r = self.record(store, user).await?;
        if r.how == "first" && r.group == "admin" {
            tracing::warn!(user = %r.id, "the first user to sign in is admin (no PALANTARR_ADMINS)");
        }
        let standing = Standing { permissions: permissions(store, &r.group).await?, group: r.group };
        self.seen.locked().insert(user.id.clone(), (standing.clone(), Instant::now()));
        Ok(standing)
    }

    async fn record(&self, store: &Store, user: &User) -> palantarr_store::Result<UserRecord> {
        store.see_user(&user.id, &user.name, self.admins.is_empty(), DEFAULT_GROUP).await
    }

    /// Forgets what was cached about `id`, after their group changed.
    pub fn forget(&self, id: &str) {
        self.seen.locked().remove(id);
    }

    /// Forgets what was cached about everyone, after a group changed.
    pub fn forget_all(&self) {
        self.seen.locked().clear();
    }
}

// ── Checking ─────────────────────────────────────────────────────────

/// Permissions any one of which will do, as a type: `Can<ToManageUsers>` in
/// a handler's arguments.
pub trait Needs: Send + Sync + 'static {
    const NEEDS: &'static [Permission];
}

macro_rules! needs {
    ($($name:ident => $($p:ident)|+),*) => {$(
        /// The permission of the same name, or any of those named, for [`Can`].
        pub struct $name;
        impl Needs for $name {
            const NEEDS: &'static [Permission] = &[$(Permission::$p),+];
        }
    )*};
}

needs!(
    ToBrowse => Browse,
    ToRequest => Request,
    ToKeepSettings => OwnSettings,
    ToManageUsers => ManageUsers,
    ToManagePlugins => ManagePlugins,
    ToRunFixes => RunFixes,
    ToDownloadMedia => DownloadMedia,
    ToKeepOffline => KeepOffline,
    // A viewer plays a title for who may have its files either way.
    ToPlay => DownloadMedia | KeepOffline
);

/// The user, who may do what `P` names; anyone else is refused (403).
pub struct Can<P: Needs>(pub User, pub PhantomData<P>);

impl<P: Needs> FromRequestParts<AppState> for Can<P> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let user = User::from_request_parts(parts, state).await?;
        if P::NEEDS.iter().any(|p| user.can(*p)) {
            return Ok(Can(user, PhantomData));
        }
        // Their group may, so it's the plugin acting for them that wasn't
        // approved for it.
        if let Some(plugin) = &user.via
            && let theirs = permissions(&state.store, &user.group).await.map_err(store_failed)?
            && let Some(needed) = P::NEEDS.iter().find(|p| theirs.contains(p)).map(|p| p.name())
        {
            let grant = acts_with_grant(needed);
            return Err(crate::api::refused(
                grant.clone(),
                format!("{plugin} isn't approved to act with {needed}: an admin approves {grant} on the Plugins page"),
            ));
        }
        let needed: Vec<&str> = P::NEEDS.iter().map(|p| p.name()).collect();
        Err(error(StatusCode::FORBIDDEN, format!("your group may not do this ({})", needed.join(" or "))))
    }
}

// ── The admin's API ──────────────────────────────────────────────────

#[derive(Serialize)]
pub struct UserView {
    #[serde(flatten)]
    pub user: UserRecord,
    /// Named an admin by the deployment: the group can't be changed here.
    pub locked: bool,
}

#[derive(Serialize)]
pub struct UsersView {
    pub users: Vec<UserView>,
    /// Who hasn't signed in yet, and the group they'll start in.
    pub expected: Vec<ExpectedUser>,
    pub groups: Vec<GroupView>,
}

/// A group, and what it may do now (a built-in one's too).
#[derive(Serialize)]
pub struct GroupView {
    pub id: String,
    pub label: String,
    pub builtin: bool,
    pub permissions: Vec<Permission>,
}

impl From<GroupRecord> for GroupView {
    fn from(g: GroupRecord) -> GroupView {
        GroupView { permissions: permissions_of(&g), id: g.id, label: g.label, builtin: g.builtin }
    }
}

pub(crate) fn store_failed(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "users");
    error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
}

/// Everyone seen, with their groups, who's expected, and the groups there are.
pub async fn list(_: Can<ToManageUsers>, State(s): State<AppState>) -> Response {
    let read = tokio::try_join!(s.store.users(), s.store.expected_users(), s.store.groups());
    let (users, expected, groups) = match read {
        Ok(read) => read,
        Err(e) => return store_failed(e),
    };
    let users = users
        .into_iter()
        .map(|mut u| {
            let locked = s.users.is_named_admin(&u.id);
            if locked {
                u.group = "admin".into();
            }
            UserView { user: u, locked }
        })
        .collect();
    Json(UsersView { users, expected, groups: groups.into_iter().map(GroupView::from).collect() }).into_response()
}

#[derive(Deserialize)]
pub struct GroupBody {
    pub group: String,
}

/// Refuses `giver` giving `given` when they don't hold all of it: nobody
/// gives, by a group or a place in one, what they may not do themselves.
#[allow(clippy::result_large_err)]
pub(crate) fn may_give(giver: &User, given: &[Permission]) -> Result<(), Response> {
    let beyond: Vec<&str> = given.iter().filter(|p| !giver.can(**p)).map(|p| p.name()).collect();
    if beyond.is_empty() {
        return Ok(());
    }
    Err(error(StatusCode::FORBIDDEN, format!("you may not give what you don't hold: {}", beyond.join(", "))))
}

/// Refuses `admin` putting user `id` in `group`: one the deployment names an
/// admin stays that, and see [`may_give`].
#[allow(clippy::result_large_err)]
async fn may_place(s: &AppState, admin: &User, id: &str, group: &str) -> Result<(), Response> {
    if s.users.is_named_admin(id) {
        return Err(error(StatusCode::CONFLICT, format!("{id} is an admin by the deployment (PALANTARR_ADMINS)")));
    }
    may_give(admin, &permissions(&s.store, group).await.map_err(store_failed)?)
}

/// Puts a user in a group, one that may do no more than who puts them there.
pub async fn set_group(
    Can(admin, _): Can<ToManageUsers>,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Sent(b): Sent<GroupBody>,
) -> Response {
    let id = id.to_lowercase();
    if let Err(refused) = may_place(&s, &admin, &id, &b.group).await {
        return refused;
    }
    match s.store.set_group(&id, &b.group).await {
        Ok(Ok(u)) => {
            s.users.forget(&id);
            crate::telemetry::audit(&admin.id, "user.set_group", "user", &id, &format!("group={}", b.group));
            Json(UserView { user: u, locked: false }).into_response()
        }
        Ok(Err(GroupChange::NoSuchUser)) => error(StatusCode::NOT_FOUND, format!("no user {id}")),
        Ok(Err(GroupChange::NoSuchGroup)) => error(StatusCode::UNPROCESSABLE_ENTITY, format!("no group {}", b.group)),
        Ok(Err(_)) => error(StatusCode::CONFLICT, "that would leave no admin"),
        Err(e) => store_failed(e),
    }
}

/// `PUT /api/v1/users/{id}/expected`: `id`, who hasn't signed in, starts in
/// this group when they do (one that may do no more than who says so). It
/// lets nobody in, and tells nobody: the login does the one, an admin the
/// other.
pub async fn expect(
    Can(admin, _): Can<ToManageUsers>,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Sent(b): Sent<GroupBody>,
) -> Response {
    /// Longer than any address.
    const ID_MAX: usize = 254;
    let id = id.trim().to_lowercase();
    if id.is_empty() || id.len() > ID_MAX || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "not an address someone signs in with");
    }
    if let Err(refused) = may_place(&s, &admin, &id, &b.group).await {
        return refused;
    }
    match s.store.expect_user(&id, &b.group, &admin.id).await {
        Ok(Ok(u)) => {
            crate::telemetry::audit(&admin.id, "user.expect", "user", &id, &format!("group={}", b.group));
            Json(u).into_response()
        }
        Ok(Err(GroupChange::SeenAlready)) => {
            error(StatusCode::CONFLICT, format!("{id} has signed in already: change their group under Users"))
        }
        Ok(Err(_)) => error(StatusCode::UNPROCESSABLE_ENTITY, format!("no group {}", b.group)),
        Err(e) => store_failed(e),
    }
}

/// `DELETE /api/v1/users/{id}/expected`: they'd start as anyone does.
pub async fn unexpect(
    Can(admin, _): Can<ToManageUsers>,
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let id = id.to_lowercase();
    match s.store.unexpect_user(&id).await {
        Ok(true) => {
            crate::telemetry::audit(&admin.id, "user.unexpect", "user", &id, "forgotten");
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, format!("{id} isn't expected")),
        Err(e) => store_failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::User;

    #[test]
    fn an_approver_hands_on_only_what_they_hold() {
        let mut keeper = User::named("k", "Keeper", true);
        keeper.permissions = vec![Browse, ManagePlugins];
        assert!(may_approve(&keeper, &acts_with_grant("manage_plugins")));
        assert!(!may_approve(&keeper, &acts_with_grant("manage_users")), "a permission they don't have");
        assert!(may_approve(&keeper, "metadata.search"), "another plugin's capability");
    }
}
