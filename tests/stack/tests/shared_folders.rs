//! Long random runs of a folder of the user's own files on two devices,
//! each with its own server following a third, all of them real: programs
//! save and delete, passes and following are cut off anywhere, disks are
//! unmounted, clocks are wrong, the server followed is put back from a backup
//! or started again, and the user chooses at random. After every
//! step each byte is accounted for ([`World::account`]).
//!
//! `PALANTARR_SEEDS` says how many, from `PALANTARR_SEED` on; a failure
//! names its seed.
#![allow(clippy::unwrap_used)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use palantarr_plugin_device_sync::{
    DeviceSync,
    config::Shared,
    folder::{MARKER, write_at},
    pass::Pass,
    shared::{entry::FILES, file::STAGED},
    status::{self, SharedStatus},
};
use palantarr_sdk::{
    runtime::{Expect, Host},
    testing::{Gen, Moving, TempDir, cut},
};
use palantarr_server::{
    api::AppState,
    follow::{self, Follow},
    registry::Registry,
};
use palantarr_stack_tests::Server;
use palantarr_store::{Store, plugin_data::Scope};
use serde_json::json;

const NAME: &str = "Saves";
const PLUGIN: &str = "device-sync";
const USER: &str = "default";
const NAMES: &[&str] = &["one", "One", "two", "game/three", "game/deep/four"];

type Bytes = Vec<u8>;

/// Every file's bytes under `dir`, but the plugin's own and one's
/// still being fetched.
fn under(dir: &Path, all: &mut BTreeSet<Bytes>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type().unwrap().is_dir() {
            true => under(&e.path(), all),
            false if e.file_name() == MARKER || e.file_name().to_string_lossy().starts_with(STAGED) => {}
            false => drop(all.insert(fs::read(e.path()).unwrap())),
        }
    }
}

/// The bytes of every file a document in `store` names.
async fn named(store: &Store) -> BTreeSet<Bytes> {
    let mine = Scope { plugin: PLUGIN, owner: USER };
    let mut all = BTreeSet::new();
    for doc in store.docs(mine, FILES, "", None, 1000).await.unwrap() {
        let kept: serde_json::Value = serde_json::from_str(doc.value.get()).unwrap();
        let Some(sha256) = kept["file"]["sha256"].as_str() else { continue };
        let bytes = store.user_file_part(mine, sha256, 0, u64::MAX).await.unwrap();
        all.insert(bytes.expect("a document's bytes are kept"));
    }
    all
}

struct Device {
    server: Server,
    host: Host,
    dir: TempDir,
    shared: Vec<Shared>,
    mounted: bool,
}

impl Device {
    async fn following(url: &str) -> Device {
        let store = Store::in_memory().await.unwrap();
        let state = AppState::new(Registry::new(), store, None, false).following(Follow::new(url, USER));
        let server = Server::with_state(state).await;
        let host = server.run(DeviceSync).await;
        let mine = Scope { plugin: PLUGIN, owner: USER };
        server.state.store.put_doc(mine, "user", "me", &json!({}), None).await.unwrap().unwrap();
        let dir = TempDir::new("shared-run");
        fs::create_dir(dir.path().join("in")).unwrap();
        let folder = dir.path().join("in").to_string_lossy().into_owned();
        Device { server, host, dir, shared: vec![Shared { name: NAME.into(), folder }], mounted: true }
    }

    fn pass(&self) -> Pass<'_> {
        let until = Instant::now() + Duration::from_secs(60);
        Pass { host: &self.host, user: USER, until, write: write_at, shared: &self.shared, settle: 0 }
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("in")
    }

    /// The bytes of the files a program sees.
    fn disk(&self) -> BTreeMap<String, Bytes> {
        fn walk(root: &Path, dir: &Path, all: &mut BTreeMap<String, Bytes>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let (path, name) = (e.path(), e.file_name());
                if name.to_string_lossy().starts_with(".palantarr") {
                    continue;
                }
                match path.is_dir() {
                    true => walk(root, &path, all),
                    false => {
                        let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                        all.insert(rel, fs::read(path).unwrap());
                    }
                }
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.folder(), &self.folder(), &mut all);
        all
    }

    /// Unmounts its disk, or mounts it again: the folder is there, empty.
    fn swap(&mut self) {
        let [here, away, empty] = ["in", "away", "empty"].map(|n| self.dir.path().join(n));
        if self.mounted {
            fs::rename(&here, &away).unwrap();
            fs::create_dir(&here).unwrap();
        } else {
            let _ = fs::remove_dir_all(&empty);
            fs::rename(&here, &empty).unwrap();
            fs::rename(&away, &here).unwrap();
        }
        self.mounted = !self.mounted;
    }

    async fn status(&self) -> SharedStatus {
        status::of(&self.host, &[], &self.shared).await.unwrap().shared.remove(0)
    }

    /// As if a while passed: what a cut pass left taken is free again.
    async fn turn_free(&self) {
        let _ = self.host.store().delete("state", "turn", Expect::Any).await.unwrap();
    }
}

/// The server followed: at one address, whatever store it has.
struct There {
    at: Moving,
    store: Store,
    dirs: Vec<TempDir>,
    backup: Option<TempDir>,
}

impl There {
    async fn start() -> There {
        let dir = TempDir::new("shared-there");
        let store = Store::open(dir.path()).await.unwrap();
        let mut there = There { at: Moving::start().await, store, dirs: vec![dir], backup: None };
        there.serve().await;
        there
    }

    async fn serve(&mut self) {
        let state = AppState::new(Registry::new(), self.store.clone(), None, false);
        self.at.to(&Server::with_state(state).await.ui);
    }

    async fn back_up(&mut self) {
        let dir = TempDir::new("shared-backup");
        assert_eq!(self.store.backup_to(&dir.path().join("backup.db")).await.unwrap(), 0);
        self.backup = Some(dir);
    }

    /// Puts the last backup back, if there's one; else starts it again.
    async fn put_back(&mut self) {
        if let Some(backup) = &self.backup {
            let dir = TempDir::new("shared-there");
            Store::stage_restore(dir.path(), &backup.path().join("backup.db")).unwrap();
            self.dirs.push(dir);
        }
        self.store = Store::open(self.dirs.last().unwrap().path()).await.unwrap();
        self.serve().await;
    }
}

struct World {
    server: There,
    devices: Vec<Device>,
    /// What a program made of each content, by writing over it, or by
    /// deleting it and writing another in its place: many save so.
    became: BTreeMap<Bytes, BTreeSet<Bytes>>,
    /// What programs deleted, by device and name.
    deleted: BTreeMap<(usize, String), BTreeSet<Bytes>>,
    /// Every content a document ever named.
    seen: BTreeSet<Bytes>,
    steps: Vec<String>,
}

impl World {
    async fn new() -> World {
        let server = There::start().await;
        let devices = vec![Device::following(server.at.url()).await, Device::following(server.at.url()).await];
        World {
            server,
            devices,
            became: BTreeMap::new(),
            deleted: BTreeMap::new(),
            seen: BTreeSet::new(),
            steps: vec![],
        }
    }

    async fn stored(&self) -> BTreeSet<Bytes> {
        let mut all = named(&self.server.store).await;
        for d in &self.devices {
            all.extend(named(&d.server.state.store).await);
        }
        all
    }

    /// Whatever was ever stored is still somewhere, or a program made
    /// something of it that is; and what was on a disk `before` a step no
    /// program did is somewhere, itself.
    async fn account(&mut self, before: &BTreeSet<Bytes>, seed: u64) {
        let stored = self.stored().await;
        let mut all = stored.clone();
        for d in &self.devices {
            under(d.dir.path(), &mut all);
        }
        self.seen.extend(stored);
        let said = |c: &Bytes| String::from_utf8_lossy(&c[..c.len().min(30)]).into_owned();
        for content in &self.seen {
            let (mut next, mut done) = (vec![content], BTreeSet::new());
            let mut kept = false;
            while let Some(c) = next.pop().filter(|_| !kept) {
                kept = all.contains(c);
                if done.insert(c) {
                    next.extend(self.became.get(c).into_iter().flatten());
                }
            }
            assert!(kept, "{} is nowhere (seed {seed}): {:#?}", said(content), self.steps);
        }
        let taken: Vec<_> = before.difference(&all).map(said).collect();
        assert!(taken.is_empty(), "{taken:?} taken from a disk (seed {seed}): {:#?}", self.steps);
    }

    /// What's on every disk now, wherever.
    fn disks(&self) -> BTreeSet<Bytes> {
        let mut all = BTreeSet::new();
        self.devices.iter().for_each(|d| under(d.dir.path(), &mut all));
        all
    }

    /// A program saves something, or deletes a file.
    fn program(&mut self, on: usize, n: usize, g: &mut Gen) {
        let device = &self.devices[on];
        let name = g.pick(NAMES);
        let at = device.folder().join(name);
        if !device.mounted || at.is_dir() {
            return;
        }
        if g.below(5) == 0 {
            self.steps.push(format!("{n}: {on} deletes {name}"));
            if let Ok(was) = fs::read(&at) {
                fs::remove_file(at).unwrap();
                self.deleted.entry((on, name.to_lowercase())).or_default().insert(was);
            }
            return;
        }
        // A few contents recur, and some are of several parts.
        let content = match g.below(8) {
            0 | 1 => format!("same {}", g.below(3)).into_bytes(),
            2 => [format!("large {n} ").into_bytes(), vec![b'x'; 2_500_000]].concat(),
            _ => format!("change {n}").into_bytes(),
        };
        self.steps
            .push(format!("{n}: {on} saves {name}: {}", String::from_utf8_lossy(&content[..content.len().min(20)])));
        let deleted = self.deleted.get(&(on, name.to_lowercase())).into_iter().flatten().cloned();
        for was in fs::read(&at).ok().into_iter().chain(deleted) {
            self.became.entry(was).or_default().insert(content.clone());
        }
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, content).unwrap();
        // By a clock that's anywhere.
        if g.below(3) == 0 {
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(g.next() % 4_000_000_000);
            fs::File::options().write(true).open(&at).unwrap().set_modified(time).unwrap();
        }
    }

    /// The user chooses for something that waits; whether anything did.
    async fn choose(&mut self, on: usize, g: &mut Gen) -> bool {
        let device = &self.devices[on];
        let status = device.status().await;
        let offers: Vec<_> = status.waiting.iter().filter(|f| !f.offers.is_empty()).collect();
        let Some(file) = offers.get(g.below(offers.len().max(1))) else { return false };
        let keep = &file.offers[g.below(file.offers.len())].keep;
        let done = device.pass().choose(NAME, &file.path, keep).await;
        self.steps.push(format!("   {on} keeps {keep} of {}: {done:?}", file.path));
        true
    }

    async fn step(&mut self, n: usize, g: &mut Gen) {
        let on = g.below(2);
        let polls = if g.below(3) == 0 { g.below(120) } else { usize::MAX };
        match g.below(14) {
            0..=3 => self.program(on, n, g),
            4..=6 => {
                let done = cut(self.devices[on].pass().run(&[]), polls).await;
                self.steps.push(format!("{n}: {on} looks: {:?}", done.map(|d| d.map(|l| l.shared))));
                self.devices[on].turn_free().await;
            }
            7..=9 => {
                let done = cut(follow::pass(&self.devices[on].server.state), polls).await;
                self.steps.push(format!("{n}: {on} follows: {:?}", done.map(|d| d.error)));
            }
            10 => drop(self.choose(on, g).await),
            11 => {
                self.server.back_up().await;
                self.steps.push(format!("{n}: the server is backed up"));
            }
            12 => {
                self.server.put_back().await;
                self.steps.push(format!("{n}: the server is put back, if backed up"));
            }
            _ => {
                self.devices[on].swap();
                self.steps.push(format!("{n}: {on} is mounted: {}", self.devices[on].mounted));
            }
        }
    }

    /// Everything brought in step and everything asked answered, until
    /// nothing is.
    async fn settle(&mut self, g: &mut Gen, seed: u64) {
        for on in 0..2 {
            if !self.devices[on].mounted {
                self.devices[on].swap();
            }
        }
        for round in 0.. {
            assert!(round < 60, "never settles (seed {seed}): {:#?}", self.steps);
            let before = self.disks();
            // What one stores reaches the other on its next turn but one.
            for on in [0, 1, 0, 1, 0, 1] {
                let device = &self.devices[on];
                for _ in 0..3 {
                    // Its first files may have gone where no disk was mounted.
                    if !device.pass().run(&[]).await.unwrap().shared.is_empty() {
                        device.pass().restart(NAME).await.unwrap();
                        let last = device.pass().run(&[]).await.unwrap();
                        assert!(last.shared.is_empty(), "{:?} (seed {seed})", last.shared);
                    }
                }
                let report = follow::pass(&device.server.state).await;
                assert_eq!(report.error, None, "seed {seed}");
            }
            self.account(&before, seed).await;
            if !(self.choose(0, g).await | self.choose(1, g).await) {
                break;
            }
            self.account(&before, seed).await;
        }
    }
}

async fn run(seed: u64) {
    let mut g = Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let mut w = World::new().await;
    for n in 0..60 {
        let disks = w.disks();
        let before = w.steps.len();
        w.step(n, &mut g).await;
        let by_program = w.steps[before..].iter().any(|s| s.contains(" saves ") || s.contains(" deletes "));
        w.account(&if by_program { BTreeSet::new() } else { disks }, seed).await;
    }
    w.settle(&mut g, seed).await;
    // The same on both, but for names one of the disks can't tell apart.
    let (one, two) = (w.devices[0].status().await, w.devices[1].status().await);
    let waits: BTreeSet<&String> = one.waiting.iter().chain(&two.waiting).map(|f| &f.path).collect();
    assert!(one.waiting.iter().chain(&two.waiting).all(|f| f.why.contains("apart")), "{one:?} {two:?} (seed {seed})");
    let disk = |on: usize| {
        let mut disk = w.devices[on].disk();
        disk.retain(|path, _| !waits.contains(path));
        disk
    };
    assert!(disk(0) == disk(1), "{:?} {:?} (seed {seed}): {:#?}", disk(0).keys(), disk(1).keys(), w.steps);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_byte_is_accounted_for_after_every_step() {
    let seeds = std::env::var("PALANTARR_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12u64);
    let from = std::env::var("PALANTARR_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64);
    for seed in from..from + seeds {
        run(seed).await;
    }
}
