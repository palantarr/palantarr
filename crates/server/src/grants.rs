//! How a plugin acts for a user without being able to pretend to be one.
//!
//! Plugins reach the server on its plugin port, where the login proxy's
//! headers mean nothing. Instead, whenever the server calls a plugin for a
//! user (a calendar, a library, a search), it hands the plugin a **grant**:
//! a short-lived token naming that plugin and that user. The plugin, holding
//! its own key (from registering), may present the grant back to act for
//! that user, and only that user, and only for a while. A plugin can never
//! act for someone who isn't using it.
//!
//! A grant handed out on a call a plugin made for the user (brokered, or a
//! merged view it asked for) carries that plugin's permissions as its
//! ceiling: the plugin called acts with no more than its caller had,
//! whatever it is approved for itself.
//!
//! Grants live in memory: a restarted server forgets them, and plugins get
//! new ones on the next call.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{auth::User, users::Permission};
use palantarr_sdk::sync::Locked as _;

/// How long a grant lasts.
pub const GRANT_TTL: Duration = Duration::from_secs(10 * 60);

/// How long a short-lived single-asset viewer grant URL lasts.
pub const ASSET_GRANT_TTL: Duration = Duration::from_secs(5 * 60);

/// How long one to take a file away lasts from its last use: one cut off
/// part way is asked for the rest of with the same.
pub const TAKEN_GRANT_TTL: Duration = Duration::from_secs(60 * 60);

/// 32 random bytes, as hex: a plugin key or a grant.
pub fn token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the OS has randomness");
    hex::encode(bytes)
}

#[derive(Clone)]
struct Grant {
    plugin: String,
    user: User,
    /// The most it acts with: its caller's permissions, for a call a
    /// plugin made; none, for one the server made for the user.
    ceiling: Option<Vec<Permission>>,
    expires: Instant,
}

/// What an asset grant is spent on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Granted {
    /// The asset of that id, and its parts, in a viewer.
    View(String),
    /// The asset of that id, as a file to save.
    File(String),
    /// The asset of that id, or a part of it, for a device to keep.
    Keep { asset_id: String, part: Option<String> },
    /// All of the item's files of those roles, as one `.zip`.
    Bundle { roles: Option<String> },
}

impl Granted {
    /// How long its grant lasts, unused.
    pub fn lasts(&self) -> Duration {
        match self {
            Granted::View(_) => ASSET_GRANT_TTL,
            _ => TAKEN_GRANT_TTL,
        }
    }
}

/// A short-lived grant for one item's file (or files), already authorized,
/// for who has no session of the user's: a sandboxed viewer frame, or
/// whoever fetches from the media address ([`crate::media_address`]).
#[derive(Clone, Debug)]
pub struct AssetGrant {
    pub user: User,
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
    pub what: Granted,
}

/// How long something lent for a while is: a film's file is asked for all
/// through it, so each use lends it anew, up to a day in all.
#[derive(Clone, Copy, Debug)]
pub struct Lease {
    lasts: Duration,
    until: Instant,
    end: Instant,
}

impl Lease {
    /// The longest one is renewed for.
    const MOST: Duration = Duration::from_secs(24 * 60 * 60);

    pub fn new(now: Instant, lasts: Duration) -> Self {
        let lasts = lasts.min(Self::MOST);
        Lease { lasts, until: now + lasts, end: now + Self::MOST }
    }

    pub fn runs(&self, now: Instant) -> bool {
        self.until > now
    }

    /// Whether it runs still, and if so renewed.
    pub fn renew(&mut self, now: Instant) -> bool {
        let runs = self.runs(now);
        if runs {
            self.until = (now + self.lasts).min(self.end);
        }
        runs
    }
}

#[derive(Clone)]
struct StoredAssetGrant {
    grant: AssetGrant,
    lease: Lease,
}

/// The grants handed out, by token.
#[derive(Clone, Default)]
pub struct Grants {
    by_token: Arc<Mutex<HashMap<String, Grant>>>,
    assets_by_token: Arc<Mutex<HashMap<String, StoredAssetGrant>>>,
}

impl Grants {
    /// A grant for `plugin` to act for `user`, shown the media types they
    /// are. One already handed out for the same is reused while it has more than half its life left, so a busy user
    /// doesn't mint a grant per call.
    pub fn issue(&self, plugin: &str, user: &User) -> String {
        self.issue_within(plugin, user, None)
    }

    /// A grant for `plugin` to act for `user` with no more than `ceiling`
    /// (see [`Grants::ceiling`]); none, as [`Grants::issue`].
    pub fn issue_within(&self, plugin: &str, user: &User, ceiling: Option<&[Permission]>) -> String {
        let mut grants = self.by_token.locked();
        let now = Instant::now();
        let reusable = grants.iter().find(|(_, g)| {
            g.plugin == plugin
                && g.user.id == user.id
                && g.user.types == user.types
                && g.ceiling.as_deref() == ceiling
                && g.expires.saturating_duration_since(now) > GRANT_TTL / 2
        });
        if let Some((token, _)) = reusable {
            return token.clone();
        }
        let t = token();
        let user = User { via: None, ..user.clone() };
        let ceiling = ceiling.map(<[Permission]>::to_vec);
        grants.insert(t.clone(), Grant { plugin: plugin.to_owned(), user, ceiling, expires: now + GRANT_TTL });
        t
    }

    /// The most `grant` acts with, if it was handed out on a plugin's call.
    pub fn ceiling(&self, grant: &str) -> Option<Vec<Permission>> {
        self.by_token.locked().get(grant)?.ceiling.clone()
    }

    /// Who `plugin` may act for with `grant`: `None` if it isn't one, has
    /// expired, or was handed to another plugin.
    pub fn check(&self, plugin: &str, grant: &str) -> Option<User> {
        let grants = self.by_token.locked();
        let g = grants.get(grant)?;
        (g.plugin == plugin && g.expires > Instant::now())
            .then(|| User { via: Some(plugin.to_owned()), ..g.user.clone() })
    }

    /// Issues a short-lived token scoped to one user, item, and use.
    pub fn issue_asset(&self, grant: AssetGrant) -> String {
        let now = Instant::now();
        let t = token();
        let mut map = self.assets_by_token.locked();
        map.retain(|_, g| g.lease.runs(now));
        map.insert(t.clone(), StoredAssetGrant { lease: Lease::new(now, grant.what.lasts()), grant });
        t
    }

    /// What an asset grant's token is for, if it still runs: renewed.
    pub fn check_asset(&self, token: &str) -> Option<AssetGrant> {
        let mut map = self.assets_by_token.locked();
        let g = map.get_mut(token)?;
        g.lease.renew(Instant::now()).then(|| g.grant.clone())
    }

    /// Forgets expired grants.
    pub fn expire(&self) {
        let now = Instant::now();
        self.by_token.locked().retain(|_, g| g.expires > now);
        self.assets_by_token.locked().retain(|_, g| g.lease.runs(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ada() -> User {
        User::named("ada@example.com", "ada", true)
    }

    #[test]
    fn a_lease_runs_while_its_used_up_to_a_day() {
        let start = Instant::now();
        let mins = |n: u64| start + Duration::from_secs(n * 60);
        let mut film = Lease::new(start, ASSET_GRANT_TTL);
        assert!((0..60).all(|n| film.renew(mins(n * 4))), "asked for every 4 minutes, all through a long film");
        assert!(!film.renew(mins(59 * 4 + 5)), "left alone, it ends");
        let mut endless = Lease::new(start, ASSET_GRANT_TTL);
        assert!(!(0..=24 * 15).all(|n| endless.renew(mins(n * 4))), "however much it's used, it ends");
    }

    #[test]
    fn a_grant_is_for_one_plugin_and_one_user() {
        let g = Grants::default();
        let t = g.issue("cal", &ada());
        let acting = g.check("cal", &t).unwrap();
        assert_eq!((acting.id.as_str(), acting.via.as_deref()), ("ada@example.com", Some("cal")));
        assert!(g.check("other", &t).is_none());
        assert!(g.check("cal", "made-up").is_none());
        // Reused while fresh, distinct per user and per plugin.
        assert_eq!(g.issue("cal", &ada()), t);
        assert_ne!(g.issue("other", &ada()), t);
        let bo = User { id: "bo@example.com".into(), ..ada() };
        assert_ne!(g.issue("cal", &bo), t);
    }

    #[test]
    fn a_grant_keeps_the_media_types_its_user_is_shown() {
        let g = Grants::default();
        let whole = g.issue("cal", &ada());
        let some = User { types: crate::broker::Types::one("tape"), ..ada() };
        let narrowed = g.issue("cal", &some);
        assert_ne!(whole, narrowed, "never reused for one another");
        assert_eq!(g.check("cal", &narrowed).unwrap().types, some.types);
    }

    #[test]
    fn a_grant_on_a_plugins_call_keeps_its_callers_ceiling() {
        let g = Grants::default();
        let direct = g.issue("notes", &ada());
        let brokered = g.issue_within("notes", &ada(), Some(&[Permission::Browse]));
        assert_ne!(direct, brokered, "never reused for one another");
        assert_eq!(g.ceiling(&direct), None);
        assert_eq!(g.ceiling(&brokered), Some(vec![Permission::Browse]));
        assert_eq!(g.issue_within("notes", &ada(), Some(&[Permission::Browse])), brokered);
    }

    #[test]
    fn tokens_are_long_and_different() {
        let (a, b) = (token(), token());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }
}
