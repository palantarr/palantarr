//! Whose a plugin's upstream account is. A plugin reads and records how far
//! people got (`service::PROGRESS`, `service::PROGRESS_WRITE`) on the one
//! account it's set up with, so for one user's places it's asked only if
//! that account is theirs: an admin says whose it is, and until then it's
//! nobody's. So with whatever else it declares `personal`: an offer, a
//! field, a report. With no login everyone is the one user, and it's theirs.

use std::{collections::HashSet, sync::Arc};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use palantarr_sdk::{DatasetRows, Failure, Field, Item, Manifest, service};
use serde::{Deserialize, Serialize};

use crate::{
    api::{AppState, error},
    auth::{DEFAULT_USER, User},
    broker::Types,
    contributions::Contributions,
    media::{Providers, with},
    plugin_settings,
    registry::Plugin,
    sent::Sent,
    users::{Can, ToManagePlugins, store_failed},
};

/// Whether every plugin's account is `user`'s: there's no login, and
/// they're its one user (not a public frontend's visitor).
fn everyones(s: &AppState, user: &User) -> bool {
    !s.require_auth && user.id == DEFAULT_USER
}

/// The plugins whose upstream account is one user's.
pub(crate) enum Accounts {
    /// Every one: there's no login.
    All,
    Of(HashSet<String>),
}

impl Accounts {
    async fn of(s: &AppState, user: &User) -> palantarr_store::Result<Self> {
        if everyones(s, user) {
            return Ok(Accounts::All);
        }
        let whose = s.store.plugin_accounts().await?;
        Ok(Accounts::Of(whose.into_iter().filter(|(_, u)| *u == user.id).map(|(plugin, _)| plugin).collect()))
    }

    /// `user`'s; none, as the log says, while they can't be read.
    pub(crate) async fn read(s: &AppState, user: &User) -> Self {
        Self::of(s, user).await.unwrap_or_else(|e| {
            tracing::error!(error = %e, "whose the plugins' accounts are can't be read: what's personal isn't shown");
            Accounts::Of(HashSet::new())
        })
    }

    fn has(&self, plugin: &str) -> bool {
        match self {
            Accounts::All => true,
            Accounts::Of(plugins) => plugins.contains(plugin),
        }
    }

    /// Whether they're shown `field`, as `plugin` declares it.
    pub(crate) fn shows(&self, plugin: &str, field: &Field) -> bool {
        !field.personal || self.has(plugin)
    }

    /// What they aren't shown of the items `m` lists.
    pub(crate) fn withheld(&self, m: &Manifest) -> Withheld {
        let of_type = |t: &palantarr_sdk::MediaType| {
            let hidden = t.fields.iter().filter(|f| !self.shows(&m.id, f));
            hidden.map(|f| (t.id.clone(), f.id.clone())).collect::<Vec<_>>()
        };
        Withheld(m.media_types.iter().flat_map(of_type).collect())
    }

    /// `rows` of `plugin`'s dataset of `fields`, without what they aren't
    /// shown.
    pub(crate) fn rows(&self, plugin: &str, fields: &[Field], mut rows: DatasetRows) -> DatasetRows {
        for hidden in fields.iter().filter(|f| !self.shows(plugin, f)) {
            for row in &mut rows.rows {
                row.remove(&hidden.id);
            }
        }
        rows
    }

    /// `all` without the reports and the datasets' fields they aren't shown.
    pub(crate) fn contributions(&self, mut all: Contributions) -> Contributions {
        all.reports.retain(|r| !r.item.personal || self.has(&r.plugin));
        for d in &mut all.datasets {
            d.item.fields.retain(|f| self.shows(&d.plugin, f));
        }
        all
    }
}

/// The fields of a plugin's items someone isn't shown: each a media type's
/// id, and the field's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Withheld(Vec<(String, String)>);

impl Withheld {
    #[cfg(test)]
    pub(crate) fn of(fields: &[(&str, &str)]) -> Self {
        Withheld(fields.iter().map(|(t, f)| ((*t).to_owned(), (*f).to_owned())).collect())
    }

    /// Takes them out of `item`.
    pub(crate) fn strip(&self, item: &mut Item) {
        for (_, field) in self.0.iter().filter(|(t, _)| *t == item.media_type) {
            item.fields.remove(field);
        }
    }
}

/// Whether `p` answers `service` from its account.
fn personal(p: &Plugin, service: &str) -> bool {
    p.manifest.offers.iter().any(|o| o.personal && o.capability == service)
}

/// Those of `ready` asked for `service` on `user`'s behalf (none, a plugin
/// asking as itself): one answering it from its account is only for the
/// user that is. While whose they are can't be read, none of those: a
/// failure each.
pub(crate) async fn asked_for(
    s: &AppState,
    service: &str,
    user: Option<&User>,
    ready: Vec<Arc<Plugin>>,
) -> (Vec<Arc<Plugin>>, Vec<Failure>) {
    if !ready.iter().any(|p| personal(p, service)) {
        return (ready, vec![]);
    }
    let accounts = match user {
        Some(user) => Accounts::of(s, user).await,
        None => Ok(Accounts::Of(HashSet::new())),
    };
    let (theirs, others): (Vec<_>, Vec<_>) = ready
        .into_iter()
        .partition(|p| !personal(p, service) || accounts.as_ref().is_ok_and(|a| a.has(&p.manifest.id)));
    let failures = accounts.err().map(|e| unreadable(&e, &others)).unwrap_or_default();
    (theirs, failures)
}

/// Whose `plugins`' accounts are can't be read: none is asked, each a
/// failure.
fn unreadable(e: &palantarr_store::StoreError, plugins: &[Arc<Plugin>]) -> Vec<Failure> {
    tracing::error!(error = %e, "whose the plugins' accounts are can't be read: none asked");
    let why = "whose its account is can't be read: see the server log";
    plugins.iter().map(|p| Failure::new(p.manifest.id.clone(), why)).collect()
}

/// The plugins serving `service` for `types` ([`with`]) whose account is
/// `user`'s. While whose they are can't be read, none: a failure says so.
pub(crate) async fn of(s: &AppState, service: &str, types: &Types, user: &User) -> Providers {
    let mut found = with(s, service, types, user).await;
    match Accounts::of(s, user).await {
        Ok(theirs) => {
            found.ready.retain(|p| theirs.has(&p.manifest.id));
            found.missing.retain(|f| theirs.has(&f.plugin));
            found
        }
        Err(e) => Providers { missing: unreadable(&e, &found.ready), ready: vec![] },
    }
}

/// Whose a plugin's account is, as an admin sees it.
#[derive(Serialize)]
pub struct AccountView {
    /// The user's id; none, it's nobody's.
    pub user: Option<String>,
    /// There's no login: it's the one user's, whoever's said.
    pub everyones: bool,
}

/// Whether it matters whose the account of `m`'s plugin is: it reads or
/// records places there, or declares anything else personal.
fn matters(m: &Manifest) -> bool {
    let places = [service::PROGRESS, service::PROGRESS_WRITE];
    let mut fields = m.media_types.iter().flat_map(|t| &t.fields).chain(m.datasets.iter().flat_map(|d| &d.fields));
    m.offers.iter().any(|o| o.personal || places.contains(&o.capability.as_str()))
        || fields.any(|f| f.personal)
        || m.reports.iter().any(|r| r.personal)
}

/// Whose `p`'s account is; none where it doesn't matter.
pub(crate) async fn view(s: &AppState, p: &Plugin) -> palantarr_store::Result<Option<AccountView>> {
    if !matters(&p.manifest) {
        return Ok(None);
    }
    let user = s.store.plugin_accounts().await?.remove(&p.manifest.id);
    Ok(Some(AccountView { user, everyones: !s.require_auth }))
}

#[derive(Deserialize)]
pub struct Whose {
    /// As they sign in; null, it's nobody's.
    #[serde(deserialize_with = "crate::sent::or_null")]
    pub user: Option<String>,
}

/// `PUT /api/v1/plugins/{plugin}/account` (admins): says whose the plugin's
/// upstream account is, someone who has signed in or is expected. Answers
/// its settings, as they're then.
pub async fn put(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(plugin): Path<String>,
    Sent(whose): Sent<Whose>,
) -> Response {
    let Some(p) = s.registry.find(&plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    if !matters(&p.manifest) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{plugin} shows nothing of its account's own"));
    }
    let user = whose.user.map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty());
    if let Some(user) = &user {
        match known(&s, user).await {
            Ok(true) => {}
            Ok(false) => {
                let why = format!("no user {user}: give the address they sign in with, once they have or are invited");
                return error(StatusCode::UNPROCESSABLE_ENTITY, why);
            }
            Err(e) => return store_failed(e),
        }
    }
    if let Err(e) = s.store.set_plugin_account(&plugin, user.as_deref()).await {
        return store_failed(e);
    }
    let said = format!("user={}", user.as_deref().unwrap_or("nobody"));
    crate::telemetry::audit(&admin.id, "plugin.account", "plugin", &plugin, &said);
    plugin_settings::view(&s, &plugin).await
}

/// Whether `user` has signed in, or is expected to.
async fn known(s: &AppState, user: &str) -> palantarr_store::Result<bool> {
    Ok(s.store.user(user).await?.is_some() || s.store.expected_users().await?.iter().any(|u| u.id == user))
}
