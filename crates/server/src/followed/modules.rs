//! The plugins a device runs itself, taken from the server it follows
//! ([`Modules`]), so their screens work with that server out of reach. Its
//! list (`GET /api/v1/modules`) is read once a pass got through; a module
//! not here yet, or changed there, is fetched as the user signed in there,
//! held to its digest and run in this device's plugin host. No registry is
//! asked. They run beside the passes, one at a time, and what's under way
//! or failed is said ([`Modules::shown`]).
//!
//! One only offered (`OnDevices::OnRequest`) is taken when the user asks
//! ([`Modules::ask`]), and so is a later version of it.
//!
//! One for files other programs keep (`OnDevices::OnRequestForSharedFolders`)
//! isn't offered on a device that hides those; one here already says so.
//!
//! What one gains here is nothing but running: see
//! `plugin_host::PluginHost::install_followed`. One the user has here
//! already is theirs, and never replaced.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use palantarr_api::{DeviceModule, DeviceModules, KeepProgress, TakenPlugin, TakenPlugins};
use palantarr_sdk::{sync::Locked as _, under_way::UnderWay};

use crate::{
    api::AppState,
    body::{WASM_MAX, read_sized},
    follow::Follow,
    modules::{MODULES, path},
    plugin_host::FollowedModule,
};

/// How long after one failed it's tried again by itself; asking for a pass
/// tries it at once.
const AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);
/// How long a module may stop coming before it's given up.
const STALLED: Duration = Duration::from_secs(30);
/// The most the server's list may hold.
const LIST_MAX: usize = 1 << 20;
/// The most plugins taken, and the most their modules hold together.
const AT_MOST: usize = 32;
const TOGETHER: u64 = 256 << 20;

/// What's done about a module the server offers.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Nothing: it's here, as offered.
    Here,
    /// Nothing: a plugin of the user's own has its id, as this says.
    Theirs(String),
    /// Nothing yet: it failed lately.
    Later,
    /// Nothing, until the user asks: it's offered, or another version is.
    Offered,
    /// Nothing: it's for other programs' files, which this device hides.
    Unsuited,
    /// It's refused, for this.
    Refused(&'static str),
    Take,
}

/// The plugins taken from the server followed: how it goes.
#[derive(Default)]
pub(crate) struct Modules {
    /// Held while they're looked at.
    turn: Arc<tokio::sync::Mutex<()>>,
    said: Mutex<Said>,
}

#[derive(Default)]
struct Said {
    /// Whether the server answered, this run.
    asked: bool,
    /// The user asked for those that failed to be tried again.
    again: bool,
    /// Why none, or not all, can be taken.
    problem: Option<String>,
    /// Those under way, or that failed.
    taking: BTreeMap<String, Taking>,
    /// Those the user may ask for, as the server last listed them.
    offered: BTreeMap<String, DeviceModule>,
    /// Those for files this device hides, as the server last listed them:
    /// one here may be of a version that doesn't say so itself.
    unsuited: BTreeSet<String>,
}

struct Taking {
    module: DeviceModule,
    progress: KeepProgress,
    /// When it failed, unless it's to be tried again now.
    failed: Option<Instant>,
}

impl Modules {
    /// Takes what `f`'s server has that isn't here, beside what's running;
    /// nothing while that's under way, or without a plugin host.
    pub fn take(self: &Arc<Self>, s: &AppState, f: &Follow) {
        if !s.host.is_enabled() {
            return;
        }
        let Ok(turn) = self.turn.clone().try_lock_owned() else { return };
        self.trying_again();
        let (me, s, f) = (self.clone(), s.clone(), f.clone());
        tokio::spawn(async move {
            let _turn = turn;
            let under_way = UnderWay::new(|why| me.stopped(why));
            me.run(&s, &f).await;
            under_way.over();
        });
    }

    /// Takes `plugin`, as the server offered it, beside what's running: it's
    /// said to be under way from now. False when it isn't offered.
    pub fn ask(self: &Arc<Self>, s: &AppState, f: &Follow, plugin: &str) -> bool {
        let Some(m) = self.said.locked().offered.get(plugin).cloned() else { return false };
        self.at(&m, "Fetching", 0);
        let (me, s, f) = (self.clone(), s.clone(), f.clone());
        tokio::spawn(async move {
            let under_way = UnderWay::new(|why| me.failed(&f, &m, why));
            let _turn = me.turn.lock().await;
            match over(0, m.size_bytes, m.size_bytes) {
                Some(why) => me.failed(&f, &m, why.to_owned()),
                None => me.one(&s, &f, &m).await,
            }
            under_way.over();
            opens_what_is_kept(&s, &f);
        });
        true
    }

    /// Once what's under way is done: one asked for too, which is said to be
    /// under way before it has its turn.
    pub async fn settled(&self) {
        loop {
            let done = self.turn.lock().await;
            if !self.said.locked().taking.values().any(|t| t.failed.is_none() && t.progress.error.is_none()) {
                return;
            }
            drop(done);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Those that failed are tried on the next pass that gets through,
    /// however lately they did.
    pub fn again(&self) {
        self.said.locked().again = true;
    }

    /// What the user asked to try again is under way, and said so, from now.
    fn trying_again(&self) {
        let mut said = self.said.locked();
        if !std::mem::take(&mut said.again) {
            return;
        }
        (said.asked, said.problem) = (false, None);
        // One the user asked for is theirs to ask for again.
        said.taking.retain(|_, t| !t.module.on_devices.on_request() || t.failed.is_none());
        for t in said.taking.values_mut() {
            (t.progress, t.failed) = (progress(&t.module, "Fetching", 0), None);
        }
    }

    /// How it goes, for the user.
    pub async fn shown(&self, s: &AppState, f: &Follow) -> TakenPlugins {
        if !s.host.is_enabled() {
            let problem = Some("this server has no plugin host to run them in".to_owned());
            return TakenPlugins { problem, ..TakenPlugins::default() };
        }
        let mut items = running(s, f).await;
        let said = self.said.locked();
        for item in items.values_mut() {
            item.files_hidden |= said.unsuited.contains(&item.plugin);
        }
        for (plugin, t) in &said.taking {
            items.entry(plugin.clone()).or_insert_with(|| not_here(&t.module)).progress = Some(t.progress.clone());
        }
        for (plugin, m) in &said.offered {
            items.entry(plugin.clone()).or_insert_with(|| not_here(m)).offered = true;
        }
        TakenPlugins { asked: said.asked, items: items.into_values().collect(), problem: said.problem.clone() }
    }

    async fn run(&self, s: &AppState, f: &Follow) {
        let Some(offered) = self.offered(f).await else { return };
        let here = s.host.followed().await;
        let mut own = BTreeMap::new();
        for m in offered.iter().filter(|m| !here.contains_key(&m.plugin)) {
            if let Some(why) = s.host.not_followed(&m.plugin).await {
                own.insert(m.plugin.clone(), why);
            }
        }
        let steps = steps(&offered, &here, &own, f.hides_others_files(), |m| self.failed_lately(m));
        self.keep_to(&steps, f.hides_others_files());
        let taking = steps.iter().any(|(_, step)| *step == Step::Take);
        for (m, step) in steps {
            match step {
                Step::Here | Step::Later | Step::Offered | Step::Unsuited => {}
                Step::Theirs(why) => tracing::debug!(plugin = %m.plugin, %why, "not taken from the server"),
                Step::Refused(why) => self.failed(f, m, why.to_owned()),
                Step::Take => self.one(s, f, m).await,
            }
        }
        if taking {
            opens_what_is_kept(s, f);
        }
    }

    /// What the server offers, said to be known; none, with why said, when
    /// it can't be.
    async fn offered(&self, f: &Follow) -> Option<Vec<DeviceModule>> {
        match f.get_json_if_let::<DeviceModules>(MODULES, LIST_MAX).await {
            Ok(Some(offered)) => {
                let silent: Vec<&str> = offered.failures.iter().map(|e| e.plugin.as_str()).collect();
                let problem = format!("not answering on {}: {}", f.host(), silent.join(", "));
                self.answered((!silent.is_empty()).then_some(problem));
                Some(offered.modules)
            }
            Ok(None) => {
                self.stopped(format!("{} doesn't let you keep things on a device", f.host()));
                None
            }
            Err(e) => {
                tracing::warn!(server = %f.server, error = %e, "which plugins the server has for a device isn't known");
                self.stopped(e);
                None
            }
        }
    }

    /// Says nothing more of a module that's here, isn't the server's to put
    /// here, or is no longer offered; and which the user may ask for.
    fn keep_to(&self, steps: &[(&DeviceModule, Step)], hidden: bool) {
        let settled = |step: &Step| matches!(step, Step::Here | Step::Theirs(_) | Step::Unsuited);
        let open = |id: &str| steps.iter().any(|(m, step)| m.plugin == id && !settled(step));
        let unsuited = steps.iter().filter(|(m, _)| hidden && m.on_devices.needs_shared_folders());
        let offered = steps.iter().filter(|(_, step)| *step == Step::Offered);
        let mut said = self.said.locked();
        said.taking.retain(|id, _| open(id));
        said.unsuited = unsuited.map(|(m, _)| m.plugin.clone()).collect();
        said.offered = offered.map(|(m, _)| (m.plugin.clone(), (*m).clone())).collect();
    }

    fn answered(&self, problem: Option<String>) {
        let mut said = self.said.locked();
        (said.asked, said.problem) = (true, problem);
    }

    /// None can be taken now, for `why`: those to be tried again neither.
    fn stopped(&self, why: String) {
        for t in self.said.locked().taking.values_mut() {
            t.progress.error.get_or_insert_with(|| why.clone());
        }
        self.answered(Some(why));
    }

    /// Whether this module, not another of the plugin's, failed lately.
    fn failed_lately(&self, m: &DeviceModule) -> bool {
        let said = self.said.locked();
        let Some(t) = said.taking.get(&m.plugin).filter(|t| t.module.sha256 == m.sha256) else { return false };
        t.failed.is_some_and(|at| at.elapsed() < AGAIN_AFTER)
    }

    /// Takes `m`, saying how it goes.
    async fn one(&self, s: &AppState, f: &Follow, m: &DeviceModule) {
        let under_way = UnderWay::new(|why| self.failed(f, m, why));
        match self.taken(s, f, m).await {
            Ok(()) => {
                under_way.over();
                tracing::info!(plugin = %m.plugin, version = %m.version, server = %f.server, "a plugin taken from the server");
                s.changed(&m.plugin);
                let mut said = self.said.locked();
                said.taking.remove(&m.plugin);
                said.offered.remove(&m.plugin);
            }
            Err(why) => under_way.failed(why),
        }
    }

    /// `m` couldn't be taken, for `why`: said where it had got to.
    fn failed(&self, f: &Follow, m: &DeviceModule, why: String) {
        tracing::warn!(plugin = %m.plugin, server = %f.server, error = %why, "a plugin couldn't be taken from the server");
        let mut said = self.said.locked();
        let new = || Taking { module: m.clone(), progress: progress(m, "Fetching", 0), failed: None };
        let t = said.taking.entry(m.plugin.clone()).or_insert_with(new);
        // Another version of it may have failed before.
        t.module = m.clone();
        (t.progress.error, t.failed) = (Some(why), Some(Instant::now()));
    }

    async fn taken(&self, s: &AppState, f: &Follow, m: &DeviceModule) -> Result<(), String> {
        self.at(m, "Fetching", 0);
        let coming = f.get_file(&path(&m.plugin)).await?;
        let bytes = read_sized(coming, m.size_bytes, STALLED, |come| self.at(m, "Fetching", come)).await?;
        self.at(m, "Starting", m.size_bytes);
        let module = FollowedModule {
            id: m.plugin.clone(),
            source: format!("{}{}", f.server, path(&m.plugin)),
            sha256: m.sha256.clone(),
            bytes,
        };
        // What's kept opens with the one here until the new one can open it too.
        let before = async |m: palantarr_sdk::Manifest| match f.offline() {
            Some(copy) => copy.before_another(s, &m).await,
            None => Ok(()),
        };
        s.host.install_followed(module, before).await.map(|_| ()).map_err(|e| e.to_string())
    }

    fn at(&self, m: &DeviceModule, step: &str, done: u64) {
        let taking = Taking { module: m.clone(), progress: progress(m, step, done), failed: None };
        self.said.locked().taking.insert(m.plugin.clone(), taking);
    }
}

/// Has what's kept looked after, now that other plugins here may open it.
fn opens_what_is_kept(s: &AppState, f: &Follow) {
    if let Some(copy) = f.offline() {
        copy.tend(s, f);
    }
}

fn progress(m: &DeviceModule, step: &str, done_bytes: u64) -> KeepProgress {
    KeepProgress { step: step.into(), done_bytes, total_bytes: Some(m.size_bytes), error: None }
}

/// The plugins taken from the server followed that run here, by id.
async fn running(s: &AppState, f: &Follow) -> BTreeMap<String, TakenPlugin> {
    let here = s.host.followed().await;
    let manifests = here.into_keys().filter_map(|id| Some((s.registry.find(&id)?.manifest.clone(), id)));
    manifests
        .map(|(m, plugin)| {
            let taken = TakenPlugin {
                plugin: plugin.clone(),
                name: m.name,
                version: m.version,
                running: true,
                progress: None,
                on_request: m.on_devices.on_request(),
                offered: false,
                files_hidden: f.hides_others_files() && m.on_devices.needs_shared_folders(),
            };
            (plugin, taken)
        })
        .collect()
}

/// `m` as it's shown while it isn't here.
fn not_here(m: &DeviceModule) -> TakenPlugin {
    TakenPlugin {
        plugin: m.plugin.clone(),
        name: m.name.clone(),
        version: m.version.clone(),
        running: false,
        progress: None,
        on_request: m.on_devices.on_request(),
        offered: false,
        files_hidden: false,
    }
}

/// What's done about each module `offered`, in the server's order: `here`
/// is the digest of each already taken, by id, `own` why an id is the
/// user's own, `hidden` whether the device hides other programs' files. All of them count towards the most taken, these too.
fn steps<'a>(
    offered: &'a [DeviceModule],
    here: &BTreeMap<String, String>,
    own: &BTreeMap<String, String>,
    hidden: bool,
    failed_lately: impl Fn(&DeviceModule) -> bool,
) -> Vec<(&'a DeviceModule, Step)> {
    let mut together = 0u64;
    let step = |(nth, m): (usize, &'a DeviceModule)| {
        together = together.saturating_add(m.size_bytes);
        let step = if here.get(&m.plugin) == Some(&m.sha256) {
            Step::Here
        } else if let Some(why) = own.get(&m.plugin) {
            Step::Theirs(why.clone())
        } else if !m.on_devices.takes_it() || hidden && m.on_devices.needs_shared_folders() {
            Step::Unsuited
        } else if m.on_devices.on_request() {
            Step::Offered
        } else if failed_lately(m) {
            Step::Later
        } else {
            over(nth, m.size_bytes, together).map_or(Step::Take, Step::Refused)
        };
        (m, step)
    };
    offered.iter().enumerate().map(step).collect()
}

/// Why the `nth` module offered, of `size`, all to it holding `together`,
/// is past what a device takes, if it is.
fn over(nth: usize, size: u64, together: u64) -> Option<&'static str> {
    if size > WASM_MAX as u64 {
        Some("too large for this device")
    } else if nth >= AT_MOST {
        Some("the server has more plugins than a device takes")
    } else if together > TOGETHER {
        Some("the server's plugins together are too large for this device")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, http::StatusCode, routing::get};
    use palantarr_sdk::{Failure, OnDevices};
    use palantarr_store::Store;

    use super::*;
    use crate::registry::Registry;

    fn module(plugin: &str, size_bytes: u64) -> DeviceModule {
        DeviceModule {
            plugin: plugin.into(),
            name: plugin.into(),
            version: "1.0.0".into(),
            sha256: format!("sha-of-{plugin}"),
            size_bytes,
            on_devices: OnDevices::Always,
        }
    }

    fn by_id(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(id, v)| ((*id).to_owned(), (*v).to_owned())).collect()
    }

    /// What's done about `offered`, with nothing here and none failed.
    fn anew(offered: &[DeviceModule]) -> Vec<Step> {
        steps(offered, &BTreeMap::new(), &BTreeMap::new(), false, |_| false).into_iter().map(|(_, step)| step).collect()
    }

    #[test]
    fn a_module_is_taken_unless_its_here_the_users_own_or_failed_lately() {
        let offered = ["same", "changed", "mine", "failed", "new"].map(|id| module(id, 10));
        let here = by_id(&[("same", "sha-of-same"), ("changed", "sha-of-an-earlier-one"), ("gone", "sha-of-gone")]);
        let own = by_id(&[("mine", "it's yours")]);
        let done = steps(&offered, &here, &own, false, |m| m.plugin == "failed");
        let done: Vec<_> = done.into_iter().map(|(m, step)| (m.plugin.as_str(), step)).collect();
        let expected = [
            ("same", Step::Here),
            ("changed", Step::Take),
            ("mine", Step::Theirs("it's yours".into())),
            ("failed", Step::Later),
            ("new", Step::Take),
        ];
        assert_eq!(done, expected);
    }

    #[test]
    fn one_for_shared_folders_is_offered_only_where_they_are() {
        let used = |id, on_devices| DeviceModule { on_devices, ..module(id, 1) };
        let offered = [
            used("asked", OnDevices::OnRequest),
            used("needs", OnDevices::OnRequestForSharedFolders),
            used("newer", OnDevices::Unknown),
        ];
        let on = |hidden| {
            let done = steps(&offered, &BTreeMap::new(), &BTreeMap::new(), hidden, |_| false);
            done.into_iter().map(|(_, step)| step).collect::<Vec<_>>()
        };
        assert_eq!(on(false), [Step::Offered, Step::Offered, Step::Unsuited]);
        assert_eq!(on(true), [Step::Offered, Step::Unsuited, Step::Unsuited]);
    }

    #[test]
    fn a_module_may_be_as_large_as_any_and_no_larger() {
        let max = WASM_MAX as u64;
        let done = anew(&[module("most", max), module("over", max + 1), module("after", 1)]);
        assert_eq!(done, [Step::Take, Step::Refused("too large for this device"), Step::Take]);
    }

    #[test]
    fn so_many_are_taken_and_no_more_those_here_counted() {
        let offered: Vec<_> = (0..=AT_MOST).map(|n| module(&format!("p{n}"), 1)).collect();
        let here = by_id(&[("p0", "sha-of-p0")]);
        let done = steps(&offered, &here, &BTreeMap::new(), false, |_| false);
        assert_eq!(done[AT_MOST - 1].1, Step::Take);
        assert_eq!(done[AT_MOST].1, Step::Refused("the server has more plugins than a device takes"));
    }

    #[test]
    fn they_hold_so_much_together_whatever_sizes_the_server_says() {
        let max = WASM_MAX as u64;
        let full: Vec<_> = (0..TOGETHER / max).map(|n| module(&format!("p{n}"), max)).collect();
        assert!(anew(&full).iter().all(|step| *step == Step::Take), "to the byte");
        let past = Step::Refused("the server's plugins together are too large for this device");
        assert_eq!(anew(&[full, vec![module("last", 1)]].concat()).last(), Some(&past));
        // One that says it's endless doesn't make room for those after it.
        assert_eq!(anew(&[module("endless", u64::MAX), module("next", 2)]).last(), Some(&past));
    }

    /// A device following a server that answers with `app`.
    async fn following(app: Router) -> (AppState, Follow, Modules) {
        let store = Store::in_memory().await.unwrap();
        let s = AppState::new(Registry::new(), store, None, false);
        let f = Follow::new(&palantarr_sdk::testing::serve(app).await, crate::auth::DEFAULT_USER);
        (s, f, Modules::default())
    }

    /// Why `plugin` couldn't be taken, if that's said.
    fn why(modules: &Modules, plugin: &str) -> Option<String> {
        modules.said.locked().taking.get(plugin)?.progress.error.clone()
    }

    #[tokio::test]
    async fn one_that_cant_be_had_says_why_and_waits() {
        let app = Router::new().route("/api/v1/modules/short", get(|| async { vec![b'x'; 8] }));
        let (s, f, modules) = following(app).await;
        let short = module("short", 10);
        modules.one(&s, &f, &short).await;
        assert_eq!(why(&modules, "short").unwrap(), "it ended after 8 of its 10 bytes");
        assert_eq!(modules.said.locked().taking["short"].progress.done_bytes, 8, "how far it got stays said");
        assert!(modules.failed_lately(&short));
        assert!(!modules.failed_lately(&DeviceModule { sha256: "another".into(), ..short }), "a new version is tried");

        modules.one(&s, &f, &module("absent", 10)).await;
        assert!(why(&modules, "absent").unwrap().contains("404"));
    }

    #[tokio::test]
    async fn one_asked_for_and_stopped_part_way_says_so() {
        use palantarr_sdk::{testing::cut_off, under_way::CUT_OFF};
        let app = Router::new().route("/api/v1/modules/slow", get(std::future::pending::<()>));
        let (s, f, modules) = following(app).await;
        let (modules, slow) = (Arc::new(modules), module("slow", 10));
        modules.said.locked().offered.insert("slow".into(), slow.clone());
        let theirs = modules.clone();
        cut_off(async move { assert!(theirs.ask(&s, &f, "slow")) }).await;
        assert_eq!(why(&modules, "slow").as_deref(), Some(CUT_OFF));
        assert!(modules.failed_lately(&slow), "tried again after its wait");
    }

    /// Asked for, it's under way at once, though its turn comes later.
    #[tokio::test]
    async fn one_just_asked_for_is_waited_for() {
        let app = Router::new().route("/api/v1/modules/short", get(|| async { vec![b'x'; 8] }));
        let (s, f, modules) = following(app).await;
        let (modules, short) = (Arc::new(modules), module("short", 10));
        modules.said.locked().offered.insert("short".into(), short);
        assert!(modules.ask(&s, &f, "short"));
        modules.settled().await;
        assert!(why(&modules, "short").is_some(), "it has ended");
    }

    #[tokio::test]
    async fn one_that_came_whole_is_handed_to_the_plugin_host() {
        let app = Router::new().route("/api/v1/modules/whole", get(|| async { vec![b'x'; 8] }));
        let (s, f, modules) = following(app).await;
        // This server has no plugin host running: it's refused there.
        modules.one(&s, &f, &module("whole", 8)).await;
        assert_eq!(modules.said.locked().taking["whole"].progress.step, "Starting");
        assert!(why(&modules, "whole").is_some());
    }

    #[tokio::test]
    async fn what_the_server_no_longer_offers_is_no_longer_said() {
        let list = || async {
            let failures = vec![Failure::new("quiet", "no answer")];
            Json(DeviceModules { modules: vec![module("huge", u64::MAX)], failures })
        };
        let (s, f, modules) = following(Router::new().route(MODULES, get(list))).await;
        modules.failed(&f, &module("withdrawn", 1), "it broke".into());
        modules.run(&s, &f).await;
        assert_eq!(why(&modules, "withdrawn"), None);
        let said = modules.said.locked();
        assert!(said.asked);
        assert!(said.problem.as_ref().is_some_and(|p| p.ends_with(": quiet")), "{:?}", said.problem);
    }

    #[tokio::test]
    async fn a_server_that_wont_say_stops_those_to_be_tried_again() {
        for (status, said) in [(StatusCode::FORBIDDEN, "doesn't let you"), (StatusCode::BAD_GATEWAY, "502")] {
            let (s, f, modules) = following(Router::new().route(MODULES, get(move || async move { status }))).await;
            modules.failed(&f, &module("one", 1), "it broke".into());
            modules.again();
            modules.trying_again();
            assert_eq!(why(&modules, "one"), None, "under way again");
            modules.run(&s, &f).await;
            assert!(why(&modules, "one").unwrap().contains(said), "{:?}", why(&modules, "one"));
            assert!(modules.said.locked().problem.as_ref().unwrap().contains(said));
        }
    }
}
