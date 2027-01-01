//! What each plugin keeps, by the version its manifest numbers it
//! (`Manifest::data_version`): one that would read what a newer version of
//! it wrote is refused, and a newer one is asked to bring what's here
//! forward (`POST /v1/data/bring-forward`), until it has.

use std::{
    collections::HashMap,
    sync::RwLock,
    time::{Duration, Instant},
};

use palantarr_sdk::{API_VERSION, BringForward, Manifest, sync::RwLocked as _, under_way::to_its_end};
use palantarr_store::Store;

use crate::{
    jobs::RUNS_AGAIN,
    registry::{Plugin, Registry},
};

/// How long a plugin has to bring its data forward: until then, or after
/// failing, it isn't asked again. One that stopped is, as soon as it's back.
const BRINGING: Duration = Duration::from_mins(10);

/// When a plugin was asked to bring its data forward.
struct Asked {
    version: u32,
    /// The key it had: started again, it's issued another.
    key: String,
    at: Instant,
    /// How often in a row it had been before, and started again since.
    before: u32,
}

/// The registry's part of it: known without asking the store.
#[derive(Default)]
pub struct DataVersions {
    /// The newest version that has written, of each plugin.
    newest: RwLock<HashMap<String, u32>>,
    /// When each was last asked to bring its data forward.
    asked: RwLock<HashMap<String, Asked>>,
}

impl DataVersions {
    /// Why `manifest`'s plugin can't run over what's kept for it, if it can't.
    pub(crate) fn refuses(&self, manifest: &Manifest) -> Option<String> {
        let newest = *self.newest.reading().get(&manifest.id)?;
        (newest > manifest.data_version).then(|| {
            format!(
                "{} {} reads its stored data as of version {}, and a newer one of it has written version {newest}: \
                 run the newer one, or forget the plugin, which deletes what it keeps",
                manifest.name, manifest.version, manifest.data_version
            )
        })
    }

    fn written(&self, id: &str, version: u32) {
        self.newest.writing().entry(id.to_owned()).and_modify(|v| *v = version.max(*v)).or_insert(version);
    }

    /// Whether to ask `p` now: not one still at it, nor one that failed a
    /// moment ago. One started again since is, [`RUNS_AGAIN`] times in a row:
    /// it may be what stops it.
    fn to_ask(&self, p: &Plugin, now: Instant) -> bool {
        let (id, version) = (&p.manifest.id, p.manifest.data_version);
        let mut asked = self.asked.writing();
        let lately = asked.get(id).filter(|a| a.version == version && now.duration_since(a.at) < BRINGING);
        if lately.is_some_and(|a| a.key == p.key || a.before >= RUNS_AGAIN) {
            return false;
        }
        let before = lately.map_or(0, |a| a.before + 1);
        asked.insert(id.clone(), Asked { version, key: p.key.clone(), at: now, before });
        true
    }

    /// How often in a row `p` had been asked before it was last; none, when
    /// it has been asked again since, started again.
    fn asked_before(&self, p: &Plugin) -> Option<u32> {
        self.asked.reading().get(&p.manifest.id).filter(|a| a.key == p.key).map(|a| a.before)
    }

    pub(crate) fn forget(&self, id: &str) {
        self.newest.writing().remove(id);
        self.asked.writing().remove(id);
    }
}

/// Reads the versions kept: on start, before any plugin registers.
pub(crate) async fn recall(store: &Store, registry: &Registry) -> palantarr_store::Result<()> {
    for d in store.data_versions().await? {
        registry.data.written(&d.plugin, d.version);
    }
    Ok(())
}

/// The plugin `id` has registered: its version is the one that writes from
/// here on, and it's asked to bring older data forward, if there's any.
pub(crate) async fn registered(store: &Store, registry: &Registry, id: &str) -> palantarr_store::Result<()> {
    let Some(p) = registry.find(id) else { return Ok(()) };
    let version = p.manifest.data_version;
    let from = store.data_written_as(id, version).await?;
    registry.data.written(id, version);
    let Some(from) = from.filter(|_| registry.data.to_ask(&p, registry.clock().now())) else {
        return Ok(());
    };
    // Why it couldn't before is no longer how it stands: it's under way.
    store.data_asked_forward(id, version).await?;
    let (store, registry, id) = (store.clone(), registry.clone(), id.to_owned());
    tokio::spawn(async move {
        let brought = to_its_end(bring(&p, &registry, from)).await.unwrap_or_else(|why| Some(Err(why)));
        let Some(brought) = brought else { return };
        match &brought {
            Ok(()) => tracing::info!(plugin = %id, from, version, "a plugin brought its stored data forward"),
            Err(e) => {
                tracing::warn!(plugin = %id, from, version, error = %e, "a plugin couldn't bring its stored data forward");
            }
        }
        if let Err(e) = store.data_brought_forward(&id, version, brought.err().as_deref()).await {
            tracing::error!(plugin = %id, error = %e, "how a plugin's stored data stands wasn't recorded");
        }
    });
    Ok(())
}

/// `to` has all that `from` kept: it's asked to bring it forward at once,
/// and `from`, run again, starts with nothing.
pub(crate) async fn taken_over(
    store: &Store,
    registry: &Registry,
    from: &str,
    to: &str,
) -> palantarr_store::Result<()> {
    registry.data.forget(from);
    registry.data.asked.writing().remove(to);
    registered(store, registry, to).await
}

/// Has `p` bring its data forward: whether it has, or why not and when it's
/// asked again. None, once it has been asked again since.
async fn bring(p: &Plugin, registry: &Registry, from: u32) -> Option<Result<(), String>> {
    let sent = ask(p, registry.http(), from).await;
    let timed_out = sent.as_ref().is_err_and(reqwest::Error::is_timeout);
    let Err(e) = crate::body::plugin_answer::<serde_json::Value>(sent).await else { return Some(Ok(())) };
    let still_runs = timed_out || registry.still_runs(p).await;
    let before = registry.data.asked_before(p)?;
    Some(Err(if still_runs {
        format!("{e}. It's asked again while it runs, every ten minutes at most.")
    } else if before < RUNS_AGAIN {
        format!("{} stopped or restarted before this finished. It's asked again as soon as it's back.", p.manifest.name)
    } else {
        format!(
            "{} stopped or restarted before this finished, {} times in a row. It's asked again in ten minutes.",
            p.manifest.name,
            before + 1
        )
    }))
}

/// Asks `p`, once it holds the key its registration is still being answered
/// with: until then it takes the server for a stranger.
async fn ask(p: &Plugin, http: &reqwest::Client, from: u32) -> reqwest::Result<reqwest::Response> {
    let url = format!("{}/{API_VERSION}/data/bring-forward", p.url);
    let mut waits = 50;
    loop {
        let asked = p.call(http, reqwest::Method::POST, &url).json(&BringForward { from }).timeout(BRINGING);
        match asked.send().await {
            Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED && waits > 0 => waits -= 1,
            answered => return answered,
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
