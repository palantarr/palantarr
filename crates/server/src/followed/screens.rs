//! What the plugins of the server followed add to the app, as that server
//! last said for its user: read each pass, and kept in the device's data
//! folder, so they're listed with the server out of reach.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use palantarr_api::{CustomFrontend, FollowedUser, KeepRules};
use palantarr_sdk::{
    FillKind, Manifest, MediaTypeView, Section,
    sync::{Locked as _, RwLocked as _},
};
use serde::{Deserialize, Serialize};

use crate::{
    body::PLUGIN_ANSWER_MAX,
    contributions::{Contributions, SHELL},
    follow::Follow,
    grants::Lease,
};

/// What was last seen, in the data folder.
const SCREENS: &str = "followed-screens.json";
/// How long the first to ask waits for the server, with nothing seen yet.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The app's slots for what runs a server: its admins' there.
const RUNNING_IT: [&str; 2] = ["plugins.badge", "doctor.panel"];

/// A plugin of the server followed, as it's shown here: not where it runs,
/// nor how it's trusted there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TheirPlugin {
    #[serde(flatten)]
    pub manifest: Manifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unconfigured: Option<String>,
    /// Why it's off there, in words for that server's own page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<String>,
}

/// What the server followed last said, for its user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Seen {
    pub user: Option<FollowedUser>,
    pub permissions: Vec<String>,
    pub media_types: Vec<MediaTypeView>,
    pub plugins: Vec<TheirPlugin>,
    pub contributions: Contributions,
    /// The frontend they're locked to there, else the one this device was
    /// set up to open, as it's defined there.
    pub frontend: Option<CustomFrontend>,
    /// Whether they're locked to it.
    pub locked: bool,
}

/// Who the user is there (`GET /api/v1/me`).
#[derive(Deserialize)]
struct Me {
    #[serde(flatten)]
    user: FollowedUser,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    locked_frontend: Option<String>,
}

impl Seen {
    /// Whether `plugin` runs there.
    pub fn has(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|p| p.manifest.id == plugin)
    }

    /// Why `plugin`, run by `host`, isn't in the app here, if it's off
    /// there: who can turn it on is that server's to say, not this one's.
    pub fn off(&self, plugin: &TheirPlugin, host: &str) -> Option<String> {
        plugin.off.as_ref()?;
        let who = match self.permissions.iter().any(|p| p == "manage_plugins") {
            true => "You can turn it on, on that server's own page.",
            false => "Only an admin of that server can turn it on.",
        };
        Some(format!("Off on {host}, so what it adds isn't in the app here. {who}"))
    }

    /// Whether `plugin` has a screen shown here: its code and its calls to
    /// its backend are for those alone.
    pub fn draws(&self, plugin: &str) -> bool {
        let c = &self.contributions;
        c.views.iter().any(|v| v.plugin == plugin)
            || c.fills.iter().any(|f| f.plugin == plugin)
            || c.viewers.iter().any(|v| v.plugin == plugin)
    }
}

/// Of what the server followed says its plugins add, what a device shows:
/// not what runs that server (its page does that), nor what an app takes
/// only from plugins it trusts. That server's trust isn't this device's:
/// none of its screens run in the app, have threads, or reach a network.
fn shown(mut c: Contributions) -> Contributions {
    c.views.retain(|v| v.plugin != SHELL && v.item.section != Section::Admin && !v.item.plugins_page);
    c.fills.retain(|f| {
        let kind = f.item.content.kind();
        f.plugin != SHELL && kind != FillKind::Stylesheet && !RUNNING_IT.contains(&f.item.slot.as_str())
    });
    c.in_app.clear();
    c.threads.clear();
    c.connect.clear();
    c
}

/// A file grant minted there.
struct Grant {
    lease: Lease,
    /// Where it's spent, if that's the server's media address.
    at: Option<reqwest::Url>,
}

/// What's seen of the server followed, and the grants its viewers were
/// given through here.
#[derive(Default)]
pub(crate) struct Screens {
    /// Where it's kept, given a data folder.
    file: Option<PathBuf>,
    seen: RwLock<Option<Arc<Seen>>>,
    /// Whether the server was asked yet: the first to want it asks, and
    /// each pass after.
    asked: tokio::sync::Mutex<bool>,
    /// The file grants minted there through here, until they lapse.
    grants: Mutex<HashMap<String, Grant>>,
}

impl Screens {
    /// Kept in `dir`, starting from what was last seen.
    pub fn kept_in(dir: &Path) -> Self {
        let file = dir.join(SCREENS);
        let seen = match std::fs::read(&file) {
            Ok(text) => serde_json::from_slice::<Seen>(&text)
                .inspect_err(|e| tracing::warn!(at = %file.display(), error = %e, "the server's screens as last seen can't be read: asked again"))
                .ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!(at = %file.display(), error = %e, "the server's screens as last seen can't be read: asked again");
                None
            }
        };
        Screens { file: Some(file), seen: RwLock::new(seen.map(Arc::new)), ..Screens::default() }
    }

    /// What was last seen; with nothing yet, `f`'s server is asked, once:
    /// after that each pass does.
    pub async fn seen(&self, f: &Follow) -> Option<Arc<Seen>> {
        if let Some(seen) = self.seen.reading().clone() {
            return Some(seen);
        }
        let mut asked = self.asked.lock().await;
        if !*asked && self.seen.reading().is_none() {
            let took = tokio::time::timeout(FIRST_WAIT, self.take(f)).await;
            if let Err(e) = took.unwrap_or_else(|_| Err("no answer in time".into())) {
                tracing::warn!(server = %f.server, error = %e, "the server's screens aren't known yet: asked again each pass");
            }
            // Only once it's answered: one who left before that hasn't asked.
            *asked = true;
        }
        self.seen.reading().clone()
    }

    /// Who the user is there, by their id, as last seen.
    pub fn user(&self) -> Option<String> {
        self.seen.reading().as_ref()?.user.as_ref().map(|u| u.id.clone())
    }

    /// What the user's frontend there starts a device keeping, as last seen.
    pub fn keeps(&self) -> Option<KeepRules> {
        self.seen.reading().as_ref()?.frontend.as_ref()?.keep.clone()
    }

    /// Reads what `f`'s server offers its user now, and keeps it.
    pub async fn take(&self, f: &Follow) -> Result<(), String> {
        let (me, plugins, contributions, media_types) = tokio::try_join!(
            f.get_json::<Me>("/api/v1/me", PLUGIN_ANSWER_MAX),
            f.get_json("/api/v1/plugins", PLUGIN_ANSWER_MAX),
            f.get_json("/api/v1/contributions", PLUGIN_ANSWER_MAX),
            f.get_json("/api/v1/media-types", PLUGIN_ANSWER_MAX),
        )?;
        let locked = me.locked_frontend.is_some();
        let frontend = match me.locked_frontend.as_ref().or(f.profile.as_ref()) {
            Some(slug) => {
                let path = format!("/api/v1/frontends/{}", palantarr_sdk::http::encode_component(slug));
                f.get_json_if_let(&path, PLUGIN_ANSWER_MAX).await?
            }
            None => None,
        };
        let seen = Seen {
            user: Some(me.user),
            permissions: me.permissions,
            media_types,
            plugins,
            contributions: shown(contributions),
            frontend,
            locked,
        };
        if self.seen.reading().as_deref() == Some(&seen) {
            return Ok(());
        }
        if let Some(file) = &self.file {
            let text = serde_json::to_vec(&seen).map_err(|e| e.to_string())?;
            write(file, &text).await.map_err(|e| format!("{}: {e}", file.display()))?;
        }
        tracing::info!(server = %f.server, plugins = seen.plugins.len(), "the server's screens taken");
        *self.seen.writing() = Some(Arc::new(seen));
        Ok(())
    }

    /// Notes a file grant minted there through here, for `lasts`, spent
    /// there or `at` its media address.
    pub fn granted(&self, token: &str, at: Option<reqwest::Url>, lasts: Duration) {
        let now = Instant::now();
        let mut grants = self.grants.locked();
        grants.retain(|_, grant| grant.lease.runs(now));
        grants.insert(token.to_owned(), Grant { lease: Lease::new(now, lasts), at });
    }

    /// Where `token` is spent, if that's the server's media address.
    pub fn spent_at(&self, token: &str) -> Option<reqwest::Url> {
        self.grants.locked().get(token)?.at.clone()
    }

    /// Whether `token` is a file grant minted there through here, renewed
    /// as it is there.
    pub fn holds(&self, token: &str) -> bool {
        self.grants.locked().get_mut(token).is_some_and(|grant| grant.lease.renew(Instant::now()))
    }
}

/// `text` in `file`, whole or not at all.
async fn write(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let partial = file.with_extension("partial");
    tokio::fs::write(&partial, text).await?;
    tokio::fs::rename(&partial, file).await
}
