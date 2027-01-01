//! A native manager through a long run of what people do, on its shipped
//! settings (its folders alone set), beside a real server and the real
//! quality plugin: after every step, no byte its library ever had is lost
//! ([`Ledger`]), no file is recycled but for another of its title's or
//! because a person asked, nor handed from one title to another
//! ([`holders`]), its records say what's on disk, and a second scan changes
//! nothing. A run comes from its seed; one that fails is cut to the fewest
//! steps that still fail. A real download client and media server may stand
//! beside it ([`Beside`]).

pub mod beside;
mod disk;
mod holders;
pub mod kinds;
pub mod steps;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use palantarr_manager::{
    remote,
    testing::ledger::{Ledger, Recycled, titles_files},
};
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    BrokerRequest, Candidate, CatalogueTitle, Download, Manifest, NeededCapability, OfferedCapability, PluginEvent,
    Release,
    downloads::HEALTH_JOB,
    events,
    runtime::{self, Host, Plugin, PluginError},
    service,
    sync::Locked as _,
    testing::eventually_within,
};
use palantarr_stack_tests::{
    Server,
    managers::{Feeds, release},
    requests::Ui,
};
use palantarr_store::{plugin_data::Scope, plugin_settings::SettingChange};
use serde_json::{Value, json};

use self::{
    beside::{Beside, Client},
    disk::{Broken, Folders},
    holders::Holders,
    steps::{Step, Which, steps},
};
use crate::handled;

const ADA: &str = "ada@example.com";

/// The titles the runs are of: a sequel, whose name holds the first's, and
/// a remake, whose name is the first's.
pub const TITLES: [(&str, i32); 4] = [("Kestrel", 1998), ("Kestrel 2", 2003), ("Kestrel", 2011), ("Harrier", 2005)];

/// How many grades a release of a title comes in, the worst first.
pub const GRADES: usize = 5;

/// What a file of a name holds, before what makes it itself.
pub type Header = Box<dyn Fn(&str) -> Vec<u8> + Send + Sync>;

/// What a run needs to know of a manager.
pub struct Kind<P> {
    pub plugin: fn() -> P,
    pub media_type: &'static str,
    /// What its downloads are filed under.
    pub category: &'static str,
    /// The collection its titles are kept in.
    pub collection: &'static str,
    /// The name its catalogue gives title `t` of [`TITLES`].
    pub title: fn(usize) -> String,
    /// The variant a request names, if one's needed.
    pub variant: Option<&'static str>,
    /// The name of a release of title `t`, its part `p`, in grade `g`.
    pub release: fn(usize, usize, usize) -> String,
    /// What ends the names of a release's two copies.
    pub copies: [&'static str; 2],
    /// What a person picks for a file of title `t`, where it isn't
    /// `title`: the name, and the part.
    pub picked: Option<fn(usize) -> (String, String)>,
    /// How many parts of a title a run fetches: 1, for one of none.
    pub parts: usize,
    pub extension: &'static str,
    /// Whether a year in a file's name says which title it's of: a comic's
    /// is its cover's, as likely as its series'.
    pub year_tells: bool,
    /// The folder of the library a person puts a file of title `t` in.
    pub folder: fn(usize) -> String,
    /// What a file called this holds, before what makes it itself.
    pub header: Header,
    pub beside: Beside,
}

impl<P> Kind<P> {
    fn file_name(&self, w: Which) -> String {
        format!("{}{}.{}", (self.release)(w.title, w.part, w.grade), self.copies[w.copy], self.extension)
    }

    /// Writes `w`'s file in `folder`, unless it's there.
    fn write(&self, folder: &Path, w: Which) -> PathBuf {
        let name = self.file_name(w);
        let at = folder.join(&name);
        if !at.exists() {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(&at, [(self.header)(&name), name.into_bytes()].concat()).unwrap();
        }
        at
    }
}

/// The person using the manager: what they ask of it by hand, and what
/// they hear of its downloads.
#[derive(Clone)]
struct Person {
    media_type: &'static str,
    heard: Arc<Mutex<Vec<PluginEvent>>>,
}

#[async_trait]
impl Plugin for Person {
    fn manifest(&self) -> Manifest {
        let need = |c| NeededCapability::new(c).media_type(self.media_type);
        Manifest {
            needs: vec![
                need(service::DOWNLOAD_IMPORT),
                need(service::MEDIA_REMOVE),
                need(service::DOWNLOAD_SUBMIT),
                need(service::QUEUE),
            ],
            offers: vec![OfferedCapability::new("download.submit").tag("person")],
            subscriptions: palantarr_manager::subscriptions(),
            ..Manifest::new("person", "Person", "0")
        }
    }

    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.heard.lock().unwrap().push(event);
        Ok(())
    }
}

/// A number no other caller has.
fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A manager running in a runtime of its own, so that stopping it drops all
/// it was doing, as its process ending would.
struct Running {
    rt: Option<tokio::runtime::Runtime>,
    /// Its threads' name.
    name: String,
    port: u16,
}

impl Running {
    /// `plugin` running at `port` (any, for 0), registered with `server`.
    async fn start<P: Plugin>(plugin: P, server: &Server, port: u16) -> Self {
        let name = format!("manager-{}", unique());
        let mut threads = tokio::runtime::Builder::new_multi_thread();
        let rt = threads.worker_threads(2).thread_name(&name).enable_all().build().unwrap();
        let plugins = server.plugins.clone();
        let started = rt.spawn(async move {
            let bound = runtime::bind_at(port).await.unwrap();
            let url = bound.url.clone();
            bound.serve(plugin, &plugins, None).host.register().await.unwrap();
            url
        });
        let url = started.await.unwrap();
        Running { rt: Some(rt), name, port: url.rsplit(':').next().unwrap().parse().unwrap() }
    }

    /// Stops it, a file it's in the middle of finished with: its port.
    async fn stop(mut self) -> u16 {
        let rt = self.rt.take().unwrap();
        tokio::task::spawn_blocking(move || rt.shutdown_timeout(Duration::from_secs(20))).await.unwrap();
        self.port
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// `value` without when it was written: what two scans may differ in.
fn timeless(mut value: Value) -> Value {
    if let Some(fields) = value.as_object_mut() {
        fields.remove("updated_at");
    }
    value
}

/// Each `file_path` in `value`, and each `path` of its `files` (a game's
/// copies), with the size beside it.
fn files_in(value: &Value, found: &mut Vec<(String, Option<u64>)>) {
    match value {
        Value::Object(fields) => {
            let mut has = |of: &Value, path: &str| {
                if let Some(path) = of[path].as_str() {
                    found.push((path.to_owned(), of["size_bytes"].as_u64()));
                }
            };
            has(value, "file_path");
            fields.get("files").and_then(Value::as_array).into_iter().flatten().for_each(|f| has(f, "path"));
            fields.values().for_each(|v| files_in(v, found));
        }
        Value::Array(all) => all.iter().for_each(|v| files_in(v, found)),
        _ => {}
    }
}

/// How many events a client's health job says it sent: "Checked 3
/// download(s); sent 1 event(s)".
fn events_sent(said: &Value) -> usize {
    let message = said["message"].as_str().unwrap_or_default();
    let sent = message.split("sent ").nth(1).and_then(|s| s.split(' ').next()?.parse().ok());
    sent.unwrap_or_else(|| panic!("how many events: {said}"))
}

/// What a scan leaves: the files, the records and how much history says.
type State = (BTreeMap<PathBuf, String>, BTreeMap<String, Value>, usize);

/// A run under way.
struct Run<'a, P: Plugin> {
    kind: &'a Kind<P>,
    folders: Folders,
    ledger: Ledger,
    server: Server,
    ui: Ui,
    client: Host,
    person: Host,
    /// What the person has heard, and how much of it the manager has
    /// handled.
    heard: (Arc<Mutex<Vec<PluginEvent>>>, usize),
    manager: Option<Running>,
    holders: Holders,
    /// The downloads there, and the title each is said to be for.
    downloads: Vec<(PathBuf, Option<usize>)>,
}

impl<'a, P: Plugin> Run<'a, P> {
    async fn start(kind: &'a Kind<P>, seed: u64) -> Self {
        handled::hear();
        let beside = &kind.beside;
        let folders = Folders::new(beside.root.as_deref(), seed);
        let server = Server::start(None, true).await;
        let id = (kind.plugin)().manifest().id;
        let mut set = vec![
            ("libraryRoot", json!(folders.library())),
            ("downloadsRoot", json!(folders.downloads())),
            ("recycleDir", json!(folders.recycle())),
        ];
        set.extend(beside.client.iter().zip(&beside.root).map(|(c, root)| (remote::SETTING, c.mappings(root))));
        for (setting, value) in set {
            let change = SettingChange::Set { id: setting, value: value.to_string(), secret: false };
            server.state.store.change_plugin_settings(&id, &[change]).await.unwrap();
        }
        server.run(Requests).await;
        server.run(palantarr_plugin_palantarr_quality::Quality).await;
        let feeds = Feeds {
            titles: (0..TITLES.len()).map(|t| catalogued(kind, t)).collect(),
            releases: releases(kind, &folders).await,
            ..Default::default()
        };
        let client = server.run(feeds).await;
        let heard = Arc::<Mutex<Vec<PluginEvent>>>::default();
        let person = server.run(Person { media_type: kind.media_type, heard: heard.clone() }).await;
        if let Some(client) = &beside.client {
            client.begin(&server, folders.at(), &folders.downloads()).await;
        }
        if let Some(reader) = &beside.reader {
            reader.begin(&server, folders.at(), &folders.library()).await;
        }
        server.approve(&(kind.plugin)().manifest()).await;
        let manager = Running::start((kind.plugin)(), &server, 0).await;
        let ui = Ui(server.ui.clone());
        assert_eq!(ui.get("me", ADA).await.0, 200);
        let ledger = Ledger::new(&folders.library(), &folders.recycle());
        let (heard, manager) = ((heard, 0), Some(manager));
        let holders = Holders::new(&folders.library());
        let downloads = vec![];
        let mut run = Run { kind, folders, ledger, server, ui, client, person, heard, manager, holders, downloads };
        // What the client had before is told of to no one.
        run.client_settles().await;
        run
    }

    fn id(&self) -> String {
        (self.kind.plugin)().manifest().id
    }

    /// Writes `w`'s file in `folder`, unless it's there.
    fn write(&self, folder: &Path, w: Which) -> PathBuf {
        self.kind.write(folder, w)
    }

    /// Where a download's files are before its client says it finished:
    /// already in the downloads folder, or for a real client to fetch.
    fn arriving(&self) -> PathBuf {
        if self.kind.beside.client.is_some() { self.folders.offered() } else { self.folders.downloads() }
    }

    /// The library's titles' files, without what's kept beside them (a
    /// comic's cover).
    fn files(&self) -> Vec<PathBuf> {
        let mut files = titles_files(&self.folders.library());
        files.retain(|f| f.extension().is_some_and(|e| e == self.kind.extension));
        files
    }

    /// The nth of the library's files, going round; none when there's none.
    fn nth_file(&self, n: usize) -> Option<PathBuf> {
        let files = self.files();
        (!files.is_empty()).then(|| files[n % files.len()].clone())
    }

    /// What the manager keeps in `collection`, by key.
    async fn docs(&self, collection: &str) -> Vec<(String, Value)> {
        let scope = Scope { plugin: &self.id(), owner: "" };
        let mut all: Vec<(String, Value)> = vec![];
        loop {
            let after = all.last().map(|(key, _)| key.as_str());
            let page = self.server.state.store.docs(scope, collection, "", after, 1_000).await.unwrap();
            let more = page.more;
            all.extend(page.into_iter().map(|d| (d.key, serde_json::from_str(d.value.get()).unwrap())));
            if !more {
                return all;
            }
        }
    }

    /// The records of the manager's titles, by id.
    async fn records(&self) -> BTreeMap<String, Value> {
        self.docs(self.kind.collection).await.into_iter().map(|(key, value)| (key, timeless(value))).collect()
    }

    async fn nth_record(&self, n: usize) -> Option<String> {
        let ids: Vec<String> = self.records().await.into_keys().collect();
        (!ids.is_empty()).then(|| ids[n % ids.len()].clone())
    }

    async fn state(&self) -> State {
        let history = self.docs("history").await.len();
        (self.ledger.now().await, self.records().await, history)
    }

    /// `client`'s answer for `capability`; none, it refused.
    async fn client_answers(&self, client: &dyn Client, capability: &str, payload: Value) -> Option<Value> {
        let asked =
            BrokerRequest::new(capability).media_type(self.kind.media_type).plugin(client.id()).payload(payload);
        self.person.call_capability(&asked).await.unwrap().answers.into_iter().next().map(|a| a.payload)
    }

    async fn client_queue(&self, client: &dyn Client) -> Vec<Value> {
        let queue = self.client_answers(client, service::QUEUE, json!({})).await.expect("its queue");
        queue["items"].as_array().cloned().unwrap_or_default()
    }

    /// The real client, where there is one, fetches all it was handed, and
    /// the manager has handled what it says of it: more may be handed to it
    /// then.
    async fn client_settles(&mut self) {
        let Some(client) = self.kind.beside.client.clone() else { return };
        for _ in 0..10 {
            // Handed a link, it takes a moment to have what's behind it.
            let quiet = AtomicU64::new(0);
            let fetched = |queue: &Vec<Value>| {
                let still = |d: &Value| matches!(d["status"].as_str(), Some("downloading" | "queued" | "stalled"));
                let busy = queue.iter().any(still);
                quiet.store(if busy { 0 } else { quiet.load(Ordering::Relaxed) + 1 }, Ordering::Relaxed);
                quiet.load(Ordering::Relaxed) > 3
            };
            let every = Duration::from_millis(250);
            let left = eventually_within(Duration::from_secs(60), every, || self.client_queue(&*client), fetched).await;
            assert!(quiet.into_inner() > 3, "never fetched: {left:#?}");
            let path = format!("jobs/{}/{HEALTH_JOB}/run", client.id());
            let (status, said) = self.ui.post(&path, ADA, json!({})).await;
            assert!(status == 200 && said["ok"] == true, "{said}");
            let sent = events_sent(&said);
            if sent == 0 {
                return;
            }
            let (heard, before) = self.heard.clone();
            let every = Duration::from_millis(5);
            let all = eventually_within(
                Duration::from_secs(60),
                every,
                || async { heard.lock().unwrap().clone() },
                |h| h.len() >= before + sent,
            )
            .await;
            assert!(all.len() >= before + sent, "{sent} sent, heard {:#?}", &all[before..]);
            self.heard.1 = all.len();
            for event in &all[before..] {
                self.handled(&event.id, &event.payload).await;
            }
        }
        panic!("the client is handed more each time it finishes");
    }

    /// Waits until the manager has handled the event `id`, `about` this.
    async fn handled(&self, id: &str, about: &Value) {
        let threads = &self.manager.as_ref().unwrap().name;
        let handled = || async { handled::taken(threads, id) };
        let every = Duration::from_millis(2);
        assert!(eventually_within(Duration::from_secs(60), every, handled, |h| *h).await, "never handled {about}");
    }

    /// The real client is handed `path`, for `title` or none in particular:
    /// it may have it already, and say so.
    async fn submitted(&self, client: &dyn Client, path: &Path, title: Option<usize>) {
        let offered = client.offer(path).await;
        let mut asked = json!({ "url": offered.download_url, "name": offered.title, "category": self.kind.category });
        if let Some(t) = title {
            asked["item_id"] = json!(catalogued(self.kind, t).id);
            asked["media_type"] = json!(self.kind.media_type);
        }
        self.client_answers(client, service::DOWNLOAD_SUBMIT, asked).await;
        let name = json!(path.file_name().unwrap().to_string_lossy());
        let has = |queue: &Vec<Value>| queue.iter().any(|d| d["title"] == name);
        let every = Duration::from_millis(100);
        let queue = eventually_within(Duration::from_secs(60), every, || self.client_queue(client), has).await;
        assert!(has(&queue), "{name} never handed over: {queue:#?}");
    }

    /// The client says `path` finished, and the manager has handled it.
    async fn finished(&mut self, path: &Path, title: Option<usize>) {
        if let Some(client) = self.kind.beside.client.clone() {
            // A file it never had: only a person put it there.
            if !path.starts_with(self.folders.offered()) {
                return;
            }
            return self.submitted(&*client, path, title).await;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let done = Download {
            id: name.clone(),
            title: name,
            status: "completed".into(),
            media_type: Some(self.kind.media_type.into()),
            item_id: title.map(|t| catalogued(self.kind, t).id),
            path: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let sent = self.client.emit_event(&done.event(events::DOWNLOAD_COMPLETED)).await.unwrap();
        self.handled(&sent.id, &sent.payload).await;
    }

    /// Runs the manager's job `id`: what it says.
    async fn job(&self, id: &str) -> Value {
        let (status, run) = self.ui.post(&format!("jobs/{}/{id}/run", self.id()), ADA, json!({})).await;
        assert_eq!(status, 200, "{id}: {run}");
        run
    }

    /// Asks the manager for `capability` as a person: a refusal is an
    /// answer.
    async fn ask(&self, capability: &str, payload: Value) {
        let asked = BrokerRequest::new(capability).media_type(self.kind.media_type).payload(payload);
        self.person.call_capability(&asked).await.unwrap();
    }

    async fn request(&self, title: usize) {
        let t = catalogued(self.kind, title);
        let mut asked =
            json!({"plugin": self.id(), "media_type": self.kind.media_type, "item_id": t.id, "title": t.title});
        if let Some(v) = self.kind.variant {
            asked["variant"] = json!(v);
        }
        let (status, made) = self.ui.post("plugins/palantarr-requests/app/requests", ADA, asked).await;
        assert!(status < 500, "{made}");
    }

    /// A person says `w`'s file is title `of`.
    async fn pick(&mut self, w: Which, of: usize) {
        let path = self.write(&self.folders.downloads(), w);
        self.holders.say(self.kind.file_name(w), of);
        let t = catalogued(self.kind, of);
        let (title, part) = match self.kind.picked {
            Some(picked) => picked(of),
            None => (t.title, String::new()),
        };
        let picked = Candidate {
            media_type: self.kind.media_type.into(),
            title,
            year: t.year,
            parts: Some(part).filter(|p| !p.is_empty()).into_iter().collect(),
            ..Default::default()
        };
        let d = Download {
            id: "picked".into(),
            title: self.kind.file_name(w),
            status: "completed".into(),
            media_type: Some(self.kind.media_type.into()),
            path: Some(path.to_string_lossy().into_owned()),
            identified: Some(picked),
            ..Default::default()
        };
        self.ask(service::DOWNLOAD_IMPORT, json!(d)).await;
        self.downloads.push((path, None));
    }

    async fn restart(&mut self) {
        let port = self.manager.take().unwrap().stop().await;
        self.manager = Some(Running::start((self.kind.plugin)(), &self.server, port).await);
    }

    async fn take(&mut self, step: Step) {
        let (downloads, arriving) = (self.folders.downloads(), self.arriving());
        match step {
            Step::Scan => drop(self.job("scan").await),
            Step::Feed => drop(self.job("rss-sync").await),
            Step::Request(title) => self.request(title).await,
            Step::Finish { file, named, folder } => {
                let title = named.then_some(file.title);
                let path = if folder {
                    let release = arriving.join(self.kind.file_name(file)).with_extension("");
                    self.write(&release, file);
                    std::fs::write(release.join(format!("sample.{}", self.kind.extension)), "s").unwrap();
                    release
                } else {
                    self.write(&arriving, file)
                };
                self.finished(&path, title).await;
                self.downloads.push((path, title));
            }
            Step::Pack { file } => {
                let pack = arriving.join(format!("{} pack {}{}", (self.kind.title)(file.title), file.grade, file.copy));
                for part in 0..self.kind.parts {
                    self.write(&pack, Which { part, ..file });
                }
                self.finished(&pack, Some(file.title)).await;
                self.downloads.push((pack, Some(file.title)));
            }
            Step::Again(n) => {
                if let Some((path, title)) = self.downloads.get(n % self.downloads.len().max(1)).cloned() {
                    self.finished(&path, title).await;
                }
            }
            Step::Appear(w) => {
                let path = self.write(&downloads, w);
                self.downloads.push((path, None));
            }
            Step::Clear(n) if !self.downloads.is_empty() => {
                let (path, _) = self.downloads.remove(n % self.downloads.len());
                self.downloads.retain(|(p, _)| *p != path);
                let path = downloads.join(path.file_name().unwrap());
                let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
            }
            Step::Pick(w) => self.pick(w, w.title).await,
            Step::Mispick(w, of) => self.pick(w, of).await,
            Step::Remove(n, delete_files) => {
                if let Some(item_id) = self.nth_record(n).await {
                    let asked =
                        json!({"media_type": self.kind.media_type, "item_id": item_id, "delete_files": delete_files});
                    self.ask(service::MEDIA_REMOVE, asked).await;
                }
            }
            Step::Monitor(n, monitored) => {
                if let Some(id) = self.nth_record(n).await {
                    let path = format!("plugins/{}/app/monitor", self.id());
                    let (status, said) = self.ui.post(&path, ADA, json!({"id": id, "monitored": monitored})).await;
                    assert_eq!(status, 200, "{said}");
                }
            }
            Step::Restart => self.restart().await,
            Step::Interrupted(w, ms) => {
                let path = self.write(&downloads, w);
                self.downloads.push((path, None));
                let job = format!("jobs/{}/scan/run", self.id());
                let ui = Ui(self.ui.0.clone());
                let scan = tokio::spawn(async move { ui.post(&job, ADA, json!({})).await });
                tokio::time::sleep(Duration::from_millis(ms as u64)).await;
                self.restart().await;
                scan.await.unwrap();
            }
            Step::Put(_) | Step::Rename(..) | Step::Delete(_) | Step::Clear(_) | Step::Failing(_) => {
                self.by_hand(step).await
            }
        }
        self.client_settles().await;
    }

    /// What a person does in the library itself.
    async fn by_hand(&mut self, step: Step) {
        let library = self.folders.library();
        match step {
            Step::Put(w) => drop(self.write(&library.join((self.kind.folder)(w.title)), w)),
            Step::Rename(n, how) => {
                let Some(file) = self.nth_file(n) else { return };
                let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
                // Another file's folder: its title's, a person says.
                let beside = how.checked_sub(3).and_then(|m| self.nth_file(n + 1 + m)).filter(|b| *b != file);
                let to = match how {
                    3.. => {
                        let Some(beside) = beside else { return };
                        self.says_as(&file, &beside);
                        beside.with_file_name(file.file_name().unwrap())
                    }
                    0 => file.with_file_name(format!("{stem} b.{}", self.kind.extension)),
                    1 => file.with_file_name(file.file_name().unwrap().to_string_lossy().to_lowercase()),
                    _ if file.parent().is_some_and(|p| p.ends_with("Sorted")) => return,
                    _ => file.parent().unwrap().join("Sorted").join(file.file_name().unwrap()),
                };
                // In its case alone, it's in its own way where that's ignored.
                if !to.exists() || how == 1 && self.holders.ignores_case {
                    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                    palantarr_manager::testing::rename(&file, &to).unwrap();
                }
            }
            Step::Delete(n) => {
                if let Some(file) = self.nth_file(n) {
                    self.ledger.delete(&file).await;
                }
            }
            _ => {}
        }
    }

    /// Holds what `step` left to losing nothing ([`Ledger`]), and to each
    /// file being its own title's still ([`Holders`]).
    async fn kept(&mut self, step: Step) -> Result<(), String> {
        let recycled = self.ledger.check().await?;
        let records = self.records().await;
        let removed = matches!(step, Step::Remove(_, true));
        let of = |gone: Recycled| {
            let fits = records.iter().filter(|(_, r)| self.rightly(r, &gone.at).is_ok()).map(|(id, _)| id.clone());
            (fits.collect(), gone)
        };
        let recycled: Vec<_> = recycled.into_iter().map(of).collect();
        self.holders.look(&records, self.ledger.library(), &recycled, removed)?;
        if step == Step::Scan { self.holders.scanned(&records) } else { Ok(()) }
    }

    /// A person puts `file` with `beside`: it's of that one's titles too.
    fn says_as(&mut self, file: &Path, beside: &Path) {
        let (Some(name), titles) = (self.named(file), self.titles_of(beside)) else { return };
        for title in titles {
            self.holders.say(name.clone(), title);
        }
        self.holders.let_go(file);
    }

    /// Scans, and holds what's kept to what's on disk, and a second scan to
    /// changing nothing.
    async fn settled(&mut self) -> Result<(), String> {
        let said = self.job("scan").await;
        if said["ok"] != true {
            return Err(format!("the scan failed: {said}"));
        }
        self.kept(Step::Scan).await?;
        let before = self.state().await;
        let details = format!("jobs/runs/{}", said["id"]);
        let (status, details) = self.ui.get(&details, ADA).await;
        assert_eq!(status, 200, "{details}");
        self.told(&before.1, &json!([said, details]))?;
        let again = self.job("scan").await;
        self.kept(Step::Scan).await?;
        let after = self.state().await;
        if before != after {
            return Err(format!("a second scan changed something ({again}):\n{before:#?}\nis now\n{after:#?}"));
        }
        match &self.kind.beside.reader {
            Some(reader) => reader.reads(&self.folders.library(), &self.files()).await,
            None => Ok(()),
        }
    }

    /// `records` say what the library has: each file of theirs is there, of
    /// its size and theirs by its name, and each file there is one's, or
    /// `said` names it. One a person deleted may still be kept: a scan
    /// doesn't say it's gone.
    fn told(&self, records: &BTreeMap<String, Value>, said: &Value) -> Result<(), String> {
        let library = self.folders.library();
        let mut kept = vec![];
        for record in records.values() {
            let mut files = vec![];
            files_in(record, &mut files);
            for (path, _) in &files {
                self.rightly(record, &library.join(path))?;
            }
            kept.extend(files);
        }
        for (path, size) in &kept {
            if self.ledger.deleted_from(&library.join(path)) {
                continue;
            }
            let on_disk = std::fs::metadata(library.join(path)).map(|m| m.len()).ok();
            if on_disk.is_none() || size.is_some_and(|s| Some(s) != on_disk) {
                return Err(format!("kept as {path} ({size:?} bytes), on disk {on_disk:?}: {records:#?}"));
            }
        }
        let kept: BTreeSet<PathBuf> =
            kept.into_iter().filter_map(|(p, _)| std::fs::canonicalize(library.join(p)).ok()).collect();
        let said = said.to_string();
        for file in self.files() {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            if !kept.contains(&std::fs::canonicalize(&file).unwrap()) && !said.contains(&name) {
                return Err(format!("no record has {}, and the scan doesn't say so: {said}", file.display()));
            }
        }
        Ok(())
    }
}

impl<P: Plugin> Run<'_, P> {
    /// The end of what `file` holds, which makes it itself: a real file's
    /// own bytes may say anything. None when it can't be read.
    fn end_of(file: &Path) -> Option<String> {
        let content = std::fs::read(file).ok()?;
        Some(String::from_utf8_lossy(&content[content.len().saturating_sub(200)..]).into_owned())
    }

    /// The titles whose files' names end `content`, each with the name.
    fn names_in(&self, content: &str) -> Vec<(usize, String)> {
        let which = |title| {
            let copies = move |part, grade| [0, 1].map(|copy| Which { title, part, grade, copy });
            (0..self.kind.parts).flat_map(move |p| (0..GRADES).flat_map(move |g| copies(p, g)))
        };
        let all = (0..TITLES.len()).flat_map(which).map(|w| (w.title, self.kind.file_name(w)));
        all.filter(|(_, name)| content.ends_with(name)).collect()
    }

    /// The name `file` was written under.
    fn named(&self, file: &Path) -> Option<String> {
        let names = self.names_in(&Self::end_of(file)?);
        names.into_iter().map(|(_, name)| name).max_by_key(String::len)
    }

    /// The titles `file` may be of: those its content names, and those a
    /// person said it is.
    fn titles_of(&self, file: &Path) -> BTreeSet<usize> {
        let names = Self::end_of(file).map(|c| self.names_in(&c)).unwrap_or_default();
        let said = names.iter().flat_map(|(_, name)| self.holders.said(name));
        names.iter().map(|(t, _)| *t).chain(said).collect()
    }

    /// `file`, `record`'s, is of the title its content says: of its name,
    /// and of its year where it says one; or of one a person said.
    fn rightly(&self, record: &Value, file: &Path) -> Result<(), String> {
        let Some(content) = Self::end_of(file) else { return Ok(()) };
        let says = |year: i32| self.kind.year_tells && content.contains(&year.to_string());
        // A game goes by its region too, and by what a person renamed it.
        let title = record["title"].as_str().and_then(|t| t.split(" (").next()).unwrap_or_default();
        let title = title.trim_end_matches(" b");
        let right = self.titles_of(file).into_iter().any(|t| {
            let year = record["year"].as_i64();
            title.eq_ignore_ascii_case(&(self.kind.title)(t))
                && (!says(TITLES[t].1) || year.is_none_or(|y| y == i64::from(TITLES[t].1)))
        });
        if right { Ok(()) } else { Err(format!("{} isn't of {record:#}", file.display())) }
    }
}

/// What the indexer has: a release of each title, of its real files where a
/// real client is to fetch them.
async fn releases<P>(kind: &Kind<P>, folders: &Folders) -> Vec<Release> {
    let mut all = vec![];
    for title in 0..TITLES.len() {
        let file = Which { title, part: 0, grade: 2 + title % 3, copy: 0 };
        all.push(match &kind.beside.client {
            Some(client) => client.offer(&kind.write(&folders.offered(), file)).await,
            None => release(&(kind.release)(file.title, file.part, file.grade)),
        });
    }
    all
}

/// Title `t`, as the catalogue has it.
fn catalogued<P>(kind: &Kind<P>, t: usize) -> CatalogueTitle {
    CatalogueTitle {
        id: format!("cat-{}", 100 + t),
        media_type: kind.media_type.into(),
        title: (kind.title)(t),
        year: Some(TITLES[t].1),
        ..Default::default()
    }
}

/// `work`, in a runtime of its own, dropped after it with all that ran in
/// it: what went wrong, a panic too.
fn caught(work: impl Future<Output = Result<(), String>>) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rt.block_on(work)));
    rt.shutdown_background();
    ran.unwrap_or_else(|panic| {
        let said = panic.downcast_ref::<String>().cloned();
        Err(said.or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_else(|| "panicked".into()))
    })
}

fn run<P: Plugin>(kind: &Kind<P>, seed: u64, steps: &[Step]) -> Result<(), String> {
    caught(taken(kind, seed, steps))
}

/// `steps`, taken one by one: what went wrong, at which.
async fn taken<P: Plugin>(kind: &Kind<P>, seed: u64, steps: &[Step]) -> Result<(), String> {
    let mut run = Run::start(kind, seed).await;
    let mut failing = None;
    for (n, step) in steps.iter().enumerate() {
        let at = |why| format!("after step {} ({step:?}): {why}", n + 1);
        if let Step::Failing(fault) = step {
            failing = Some(*fault);
            continue;
        }
        let broken = failing.take().map(|fault| Broken::new(fault, &run.folders));
        // A person's own work isn't done on a failing disk.
        if broken.is_none() || !matches!(step, Step::Put(_) | Step::Rename(..) | Step::Delete(_)) {
            run.take(*step).await;
        }
        drop(broken);
        run.kept(*step).await.map_err(at)?;
        if *step == Step::Scan {
            run.settled().await.map_err(at)?;
        }
    }
    run.settled().await.map_err(|why| format!("at the end: {why}"))
}

/// Takes `kind` through `steps` as a seed's run is, whatever's asked for:
/// what a seed found, cut to the fewest steps, held from then on.
pub fn hold_found<P: Plugin>(kind: &Kind<P>, steps: &[Step]) {
    run(kind, 0, steps).unwrap_or_else(|why| panic!("{}: {why}", kind.media_type));
}

/// Takes `kind` through `steps` alone, whatever's asked for, each scanned
/// after: panics with what went wrong, or when the library hasn't as many
/// files after one as it says.
pub fn hold_to<P: Plugin>(kind: &Kind<P>, steps: &[(Step, usize)]) {
    let taken = async {
        let mut run = Run::start(kind, 0).await;
        for (n, (step, files)) in steps.iter().enumerate() {
            let at = |why| format!("after step {} ({step:?}): {why}", n + 1);
            run.take(*step).await;
            run.settled().await.map_err(at)?;
            let has = run.files();
            if has.len() != *files {
                let history: Vec<Value> = run.docs("history").await.into_iter().map(|(_, value)| value).collect();
                return Err(at(format!("{files} files, not {has:#?}: {history:#?}")));
            }
        }
        Ok(())
    };
    caught(taken).unwrap_or_else(|why| panic!("{}: {why}", kind.media_type));
}

/// The fewest of `steps` that still fail as found within `limit`, and how
/// they do.
fn shortest<P: Plugin>(
    kind: &Kind<P>,
    seed: u64,
    mut steps: Vec<Step>,
    mut why: String,
    limit: Duration,
) -> (Vec<Step>, String) {
    let started = Instant::now();
    let mut chunk = steps.len().div_ceil(2);
    loop {
        let (mut at, mut cut) = (0, false);
        while at < steps.len() && started.elapsed() < limit {
            let fewer = [&steps[..at], &steps[(at + chunk).min(steps.len())..]].concat();
            paced();
            match run(kind, seed, &fewer) {
                Err(still) => (steps, why, cut) = (fewer, still, true),
                Ok(()) => at += chunk,
            }
        }
        if started.elapsed() >= limit || (chunk == 1 && !cut) {
            return (steps, why);
        }
        chunk = chunk.div_ceil(2);
    }
}

/// How long a run lasts, and the seed it starts from: the same few each
/// time, or for `PALANTARR_LONG_RUN_SECS` seconds from now's; or the one
/// `PALANTARR_LONG_RUN_SEED` names.
fn asked() -> (Vec<u64>, Option<Duration>) {
    let number = |name: &str| std::env::var(name).ok().map(|v| v.parse::<u64>().expect(name));
    if let Some(seed) = number("PALANTARR_LONG_RUN_SEED") {
        return (vec![seed], None);
    }
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() * 1_000_000;
    match number("PALANTARR_LONG_RUN_SECS") {
        Some(secs) => ((now..now + 1_000_000).collect(), Some(Duration::from_secs(secs))),
        None => ((1..=ORDINARY).collect(), Some(Duration::from_secs(25))),
    }
}

/// How many seeds an ordinary run takes.
const ORDINARY: u64 = 25;

/// At most one run each this long, whichever kind's, when there's no end of
/// them (new seeds, or a failure being cut short): each opens some thirty
/// connections, and a closed one's port stays taken for two minutes, so
/// that's a quarter of the ports Windows has to give.
const PACE: Duration = Duration::from_secs(1);

/// Waits for its turn: [`PACE`] after the one before.
fn paced() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    // Held as it waits: the next waits for this one's turn, and its own.
    let mut last = LAST.locked();
    if let Some(last) = *last {
        std::thread::sleep(PACE.saturating_sub(last.elapsed()));
    }
    *last = Some(Instant::now());
}

/// Runs `kind` from each seed asked for, until time's up; the first that
/// fails, panics with its seed and the fewest steps that show it.
pub fn hold<P: Plugin>(kind: &Kind<P>) {
    let (seeds, limit) = asked();
    let started = Instant::now();
    let endless = seeds.len() as u64 > ORDINARY;
    let mut done = 0;
    for seed in seeds {
        if endless {
            paced();
        }
        // Small seeds differ in few bits: spread.
        let steps = steps(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1, kind.parts);
        if let Err(why) = run(kind, seed, &steps) {
            let (steps, why) = shortest(kind, seed, steps, why, Duration::from_secs(60));
            let steps: Vec<String> = steps.iter().map(|s| format!("  {s:?}")).collect();
            // One that hangs on timing may need running a few times.
            panic!("PALANTARR_LONG_RUN_SEED={seed}, {}, cut to:\n{}\n{why}", kind.media_type, steps.join("\n"));
        }
        done += 1;
        if limit.is_some_and(|l| started.elapsed() >= l) {
            break;
        }
    }
    println!("{}: {done} runs in {:?}", kind.media_type, started.elapsed());
}
