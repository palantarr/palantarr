//! How a plugin and the server know each other: registration, the key it
//! gets, and the headers on the calls between them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{InstallSource, SettingSource, log::Logged};

/// On every call the server makes to a plugin: the key the plugin was
/// issued when it registered ([`Registered::key`]), which only the two of
/// them know, so the plugin acts only on calls the server sent (another
/// plugin could send any user's headers). The SDK refuses a call without it
/// once registered, except `/v1/manifest` and `/healthz`.
pub const KEY_HEADER: &str = "x-palantarr-key";

/// Sent by a plugin to the server: where to reach it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Registration {
    /// The plugin's base URL as the server can reach it, e.g.
    /// `http://palantarr-plugin-demo-books.media.svc:8080`.
    pub url: String,
    /// Where each of its settings comes from now, by id: so the app can show
    /// what the plugin's own environment sets, and what's missing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, SettingSource>,
    /// How the plugin was deployed, if known (set from the environment by the
    /// Helm chart and `compose.yaml`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSource>,
    /// The key it was given, when it registers again: a live plugin's id is
    /// registered again only with its key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// What it logged as a warning or an error since it last registered,
    /// oldest first, for the app's Log page: no secrets, and the most
    /// recent 50 at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logged: Vec<Logged>,
}

/// The server's answer to a [`Registration`]: the plugin's key, which it
/// shows (as a bearer token) to use the server's plugin API. The same key
/// comes back on every heartbeat while the plugin registers from the same
/// URL; a restarted server issues a new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Registered {
    pub key: String,
    /// The version of what's stored for its settings: when it changes, the
    /// plugin fetches them (`GET /api/v1/settings/plugin`).
    #[serde(default)]
    pub settings_version: u64,
    /// What of the contract the server has, by name ([`crate::features`]):
    /// a plugin that can do without one does.
    #[serde(default)]
    pub features: Vec<String>,
}

/// The server's answer (`422`) to a [`Registration`] of a plugin that can't
/// do without something it lacks ([`crate::Manifest::requires`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegistrationRefused {
    pub error: String,
    /// What it requires that the server lacks.
    pub lacks: Vec<String>,
    /// What the server has, as [`Registered::features`]: a plugin that can
    /// do without leaves it out of its manifest, and registers again.
    pub features: Vec<String>,
}

/// Whether a call to a plugin at `path`, showing `shown` as its
/// [`KEY_HEADER`], may be answered by a plugin issued `key`: only with that
/// key (compared in a time that doesn't say how much of a guess was right),
/// except its manifest (read before there's a key), health, and the ask to
/// register (from a server that restarted, and so has no key).
pub fn sent_by_the_server(path: &str, shown: Option<&str>, key: Option<&str>) -> bool {
    matches!(path, "/v1/manifest" | "/healthz" | "/v1/registration")
        || matches!((key, shown), (Some(k), Some(s))
            if k.len() == s.len() && k.bytes().zip(s.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0)
}
/// On the server's calls to a plugin made for a user: the grant that lets
/// the plugin act for that user on the plugin API, for a while.
pub const GRANT_HEADER: &str = "x-palantarr-grant";
/// On a capability call, and on the broker calls made while answering it:
/// the plugins already answering further up (comma-separated ids), whom the
/// broker never asks again.
pub const CHAIN_HEADER: &str = "x-palantarr-chain";
/// On the same calls: who the user is (their id), for display.
pub const USER_HEADER: &str = "x-palantarr-user";
/// And their name.
pub const USER_NAME_HEADER: &str = "x-palantarr-user-name";
/// And what they may do, comma-separated (`browse`, `request`,
/// `own_settings`, `approve_requests`, `manage_plugins`, `manage_users`).
pub const USER_PERMISSIONS_HEADER: &str = "x-palantarr-user-permissions";
/// And their group id (e.g. `admin`, `user`, `guest`, or a custom group).
pub const USER_GROUP_HEADER: &str = "x-palantarr-user-group";
/// Internal loopback headers passed by the in-process Wasm host so a hosted
/// component can call the server's plugin API and read its resolved settings.
pub const HOST_URL_HEADER: &str = "x-palantarr-host-url";
pub const HOST_KEY_HEADER: &str = "x-palantarr-host-key";
pub const SETTINGS_HEADER: &str = "x-palantarr-settings-json";
/// And, on every call, what of the contract the server has, comma-separated
/// ([`Registered::features`]).
pub const FEATURES_HEADER: &str = "x-palantarr-features";
