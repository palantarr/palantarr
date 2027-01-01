//! Who's asking. There are two ways in, one per port:
//!
//! - **The UI port**: login is the deployment's job (oauth2-proxy at the
//!   ingress), and the proxy passes the signed-in user on in headers, which
//!   this reads. With `require_auth` off (local, single-user), a request
//!   without them is the one [`DEFAULT_USER`]; with it on, it's refused.
//!   They count only beside the login secret ([`LOGIN_HEADER`]), which the
//!   web app adds as it passes the request on: reaching this port alone
//!   names no one.
//! - **The plugin port**: plugins, never trusted with those headers. A
//!   plugin shows its key (from registering) and a grant (from the server,
//!   when it called the plugin for a user), and acts for that user: see
//!   [`crate::grants`].
//!
//! Either way, the user's group and permissions are looked up as they are
//! now (see [`crate::users`]).

use axum::{
    extract::FromRequestParts,
    http::{StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::{
    api::{AppState, Side, error},
    broker::Types,
    secrets::same_secret,
    users::{Permission, Standing},
};

/// The user of an unauthenticated, single-user server.
pub const DEFAULT_USER: &str = "default";
/// The fixed principal used for opt-in public anonymous frontend routes (`/api/v1/public/...`).
pub const ANONYMOUS_USER: &str = "anonymous";
/// Group name for the fixed anonymous principal (zero settings, request, or admin permissions).
pub const ANONYMOUS_GROUP: &str = "anonymous";

/// The signed-in user's email, as oauth2-proxy sends it.
pub const EMAIL_HEADER: &str = "x-auth-request-email";
/// Their username, when the provider has one. (Not `x-auth-request-user`:
/// that's often the provider's opaque subject id.)
const NAME_HEADER: &str = "x-auth-request-preferred-username";
/// Their picture, the provider's `picture` claim (the chart's oauth2-proxy
/// passes it): an https URL, or ignored.
const PICTURE_HEADER: &str = "x-auth-request-picture";
/// Longer than any picture URL a provider sends.
const PICTURE_MAX: usize = 2048;
/// The login secret, beside the user's headers: they're the login's.
pub const LOGIN_HEADER: &str = "x-palantarr-login";

pub use palantarr_sdk::{GRANT_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_NAME_HEADER, USER_PERMISSIONS_HEADER};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct User {
    /// Their email, lowercased (providers differ on case), or [`DEFAULT_USER`].
    /// What anything per-user is keyed by.
    pub id: String,
    /// For display.
    pub name: String,
    /// Whether a login proxy vouched for them.
    pub signed_in: bool,
    /// Their picture, from the login: an https URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The plugin acting for them, when the request came from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// Their group now.
    pub group: String,
    /// What their group allows.
    pub permissions: Vec<Permission>,
    /// The media types they're shown: those of the frontend they're locked
    /// to, or ask through (`frontends::types_for`). Everything answered for
    /// them, and for a plugin acting for them, is of these alone.
    #[serde(skip)]
    pub types: Types,
}

impl User {
    /// Someone, before their group is known.
    pub fn named(id: impl Into<String>, name: impl Into<String>, signed_in: bool) -> Self {
        User {
            id: id.into(),
            name: name.into(),
            signed_in,
            picture: None,
            via: None,
            group: String::new(),
            permissions: vec![],
            types: Types::All,
        }
    }

    /// Fixed read-only anonymous principal for an opt-in public frontend,
    /// shown the media `types` it does.
    /// Never inherits any `X-Auth-Request-*` header or admin/user/settings permissions.
    pub fn anonymous(types: Types) -> Self {
        User {
            id: ANONYMOUS_USER.into(),
            name: "Anonymous".into(),
            signed_in: false,
            picture: None,
            via: None,
            group: ANONYMOUS_GROUP.into(),
            permissions: vec![Permission::Browse],
            types,
        }
    }

    /// Whether they're nobody: a public frontend's visitor.
    pub fn is_anonymous(&self) -> bool {
        self.id == ANONYMOUS_USER && self.group == ANONYMOUS_GROUP && !self.signed_in
    }

    pub fn can(&self, p: Permission) -> bool {
        self.permissions.contains(&p)
    }

    /// Whether they have the permission named `name` (one a plugin names):
    /// for a plugin acting for them, only those it was approved to use
    /// (`users::scoped_to_plugin`), reading included.
    pub fn may(&self, name: &str) -> bool {
        self.permissions.iter().any(|p| p.name() == name)
    }
}

/// On the plugin port: the plugin asking, by its key, for what it does as
/// itself (its own storage) rather than for a user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCaller {
    pub plugin: String,
}

impl FromRequestParts<AppState> for PluginCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if state.side != Side::Plugin {
            return Err((StatusCode::NOT_FOUND, "").into_response());
        }
        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().strip_prefix("Bearer "));
        match key.and_then(|k| state.registry.by_key(k)) {
            Some(p) => Ok(PluginCaller { plugin: p.manifest.id.clone() }),
            None => Err(refuse("plugin key missing or unknown: register first")),
        }
    }
}

fn refuse(message: &'static str) -> Response {
    (StatusCode::UNAUTHORIZED, message).into_response()
}

impl FromRequestParts<AppState> for User {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        // Known already: the frontends' scope asks before the route does.
        if let Some(known) = parts.extensions.get::<User>() {
            return Ok(known.clone());
        }
        let mut user = who(parts, state).map_err(refuse)?;
        if user.is_anonymous() {
            user.permissions = vec![Permission::Browse];
            return Ok(user);
        }
        let standing = state.users.standing_of(&state.store, &user).await.map_err(|e| {
            tracing::error!(error = %e, "users");
            error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
        })?;
        Standing { group: user.group, permissions: user.permissions } = standing;
        // A plugin acting for them: not all an admin may do (see
        // `users::scoped_to_plugin`), nor more than the plugin that called it.
        if state.side == Side::Plugin
            && let Some(plugin) = user.via.clone()
        {
            user.permissions = crate::users::scoped_to_plugin(state, &plugin, user.permissions).await;
            let grant = parts.headers.get(GRANT_HEADER).and_then(|v| v.to_str().ok()).map(str::trim);
            if let Some(ceiling) = grant.and_then(|g| state.grants.ceiling(g)) {
                user.permissions.retain(|p| ceiling.contains(p));
            }
        }
        if state.side == Side::Ui {
            user.types = crate::frontends::types_for(state, &user, &parts.headers).await?;
        }
        parts.extensions.insert(user.clone());
        Ok(user)
    }
}

/// On the plugin port, whom a plugin acts for: `None` without a grant (it
/// acts for itself), the `User` extractor's answer with one (its refusal,
/// if the grant doesn't hold).
pub fn acting_for(headers: &axum::http::HeaderMap, user: Result<User, Response>) -> Option<Result<User, Response>> {
    let granted = headers.get(GRANT_HEADER).and_then(|v| v.to_str().ok()).is_some_and(|v| !v.trim().is_empty());
    granted.then_some(user)
}

/// Who's asking, before their group: the login proxy's user (the app's
/// port) or a plugin's grant (the plugins' port).
fn who(parts: &Parts, state: &AppState) -> Result<User, &'static str> {
    let header =
        |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty());
    match state.side {
        Side::Plugin => {
            let key = header(header::AUTHORIZATION.as_str()).and_then(|v| v.strip_prefix("Bearer "));
            let Some(plugin) = key.and_then(|k| state.registry.by_key(k)) else {
                return Err("plugin key missing or unknown: register first");
            };
            let Some(grant) = header(GRANT_HEADER) else {
                return Err("no grant: a plugin acts for a user only with the grant it was called with");
            };
            state.grants.check(&plugin.manifest.id, grant).ok_or("grant unknown, expired or not yours")
        }
        // Without login nothing vouches for the headers: any page a visitor's
        // browser opens could send them. Everyone is the one default user.
        Side::Ui if !state.require_auth => Ok(User::named(DEFAULT_USER, DEFAULT_USER, false)),
        // Behind a login, only its secret vouches for them: with none set
        // (startup refuses that), nothing does.
        Side::Ui => {
            let Some(secret) = state.login_secret.as_ref() else {
                return Err("not signed in: no login secret is set, so nothing vouches for the user");
            };
            if !header(LOGIN_HEADER).is_some_and(|s| same_secret(s, secret)) {
                return Err("not signed in: no login secret beside the user (only the login passes one on)");
            }
            match header(EMAIL_HEADER) {
                Some(email) => {
                    let name = header(NAME_HEADER).unwrap_or_else(|| email.split('@').next().unwrap_or(email));
                    let picture = header(PICTURE_HEADER).and_then(picture_url);
                    Ok(User { picture, ..User::named(email.to_lowercase(), name, true) })
                }
                None => Err("not signed in"),
            }
        }
    }
}

/// A picture URL the UI may show: https, with a host, and no longer than
/// [`PICTURE_MAX`]. Anything else (plain http, a script or data URL) is
/// dropped, not refused: a picture is never worth a sign-in.
fn picture_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok().filter(|_| value.len() <= PICTURE_MAX)?;
    (url.scheme() == "https" && url.host_str().is_some_and(|h| !h.is_empty())).then(|| url.to_string())
}
