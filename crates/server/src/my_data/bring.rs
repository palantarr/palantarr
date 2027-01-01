//! An archive brought back into its user's own data here. Anyone may have
//! written it, so nothing in it is taken at its word: who it's for is who
//! sent it, what a thing is called is held to the rules its plugin's own
//! writes are, and a file is its digest's or isn't kept.
//!
//! A title is found by the ids it goes by ([`Titles`]); what's of one that
//! isn't here waits, as the user's ([`UNMATCHED`]), until it is. A document
//! here that differs is settled as one a device changed would be
//! ([`palantarr_sdk::OnConflict`]), and nothing here is deleted.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use palantarr_api::my_data::{BringLine, Brought, LeftOut, WaitingFor};
use palantarr_sdk::{
    BringDoc, BringRecords, BroughtDoc, DOC_MAX_BYTES, Manifest, MergeRequest, OnConflict, ProgressUpdate,
    RecordBrought, RecordsBrought, SyncedCopy, UserFile, UserItem, UserRecord, conflict_key, is_id,
    store_query::collection_ok,
};
use palantarr_store::{
    Store, StoreError,
    plugin_data::Scope,
    sync::Change,
    user_files::{SETTINGS_MAX_BYTES, digest_of},
};
use serde_json::Value;
use tokio::sync::mpsc;

use super::{
    archive::{Archive, Line},
    format::{
        About, CONTENTS, DOCUMENTS, DocLine, FILES, FORMAT, FileLine, LINES, PLACES, PlaceLine, RECORDS, SETTINGS,
        SettingsFile, TAGS, TITLES, TagLine, Thing, TitleLine, UNMATCHED, VERSION, Waiting,
    },
    send::without_secrets,
    take::known,
    titles::{Found, Titles},
};
use crate::{
    api::AppState,
    auth::User,
    media::{self, Deadline, PLUGIN_TIMEOUT, Who},
    places, plugin_store as ps,
    sync::KEY_MAX,
    tags::tag_named,
};

/// The most of what the archive says of itself, and of the settings in it:
/// read whole, and in memory many times as large.
const ABOUT_MAX: u64 = 16 << 20;
const SETTINGS_MAX: u64 = 2 * SETTINGS_MAX_BYTES as u64;
/// The most that waits here for one user.
const WAIT_MAX: usize = 100_000;
/// The most things not taken that are each said, and the characters of one.
pub const SAID_MAX: usize = 1000;
const SAID_LONG: usize = 300;
/// The titles whose place here is remembered.
const FOUND_MAX: usize = 10_000;
const TOO_LONG: &str = "it's larger than one may be";
/// How many records a plugin is given at once, and about their bytes.
const RECORDS_AT_ONCE: usize = 100;
const RECORDS_BYTES: usize = 512 << 10;
/// How often a document is written again when it's changed meanwhile.
const TRIES: i64 = 5;

/// What became of one thing.
#[derive(Debug, PartialEq)]
enum Became {
    Added,
    There,
    Both,
    /// Not taken, and why.
    Left(String),
    /// It has no place here yet, and why.
    Waits(String),
}

/// Storage failed, or the archive can't be read further.
type Stopped = String;

fn stored(e: impl Into<StoreError>) -> Stopped {
    let e = e.into();
    if let StoreError::NoRoom(why) = e {
        return why.to_string();
    }
    tracing::error!(error = %e, "my data: storage");
    "storage failed: see the server log".into()
}

/// What's brought back so far.
struct Bringing<'a> {
    s: &'a AppState,
    user: &'a User,
    tx: &'a mpsc::Sender<BringLine>,
    plugins: BTreeMap<String, Manifest>,
    titles: Titles,
    /// The archive's titles, by plugin and id, each as JSON: there may be
    /// many, and few are looked at.
    named: HashMap<(String, String), Vec<Box<[u8]>>>,
    found: HashMap<TitleKey, Found>,
    archive: Option<Archive>,
    /// Where the archive has each file, by its digest.
    files: HashMap<String, String>,
    /// The keys of what waits already, by plugin.
    held: HashSet<(String, String)>,
    touched: BTreeSet<String>,
    said: Brought,
    /// How many more weren't taken than are said.
    unsaid: usize,
    waiting: BTreeMap<WaitingFor, usize>,
}

/// A list of the archive's, a thing at a time.
type Reading<T> = mpsc::Receiver<Result<T, String>>;
type TitleKey = (UserItem, Vec<(String, String)>, String);

/// Brings `archive` back as `user`'s, saying how far it is on `tx`.
pub async fn bring(
    s: &AppState,
    user: &User,
    archive: Archive,
    tx: &mpsc::Sender<BringLine>,
) -> Result<Brought, Stopped> {
    let contents: About = archive.json(CONTENTS, ABOUT_MAX).await?;
    if contents.format != FORMAT {
        return Err("it isn't an archive palantarr made of someone's data".into());
    }
    if contents.version > VERSION {
        return Err("a newer palantarr made it: update this one first".into());
    }
    let mut b = Bringing::new(s, user, tx).await?;
    let made_at = contents.made_at.min(Utc::now());
    let mut titles = archive.things::<TitleLine>(TITLES);
    while let Some(t) = titles.recv().await {
        b.name(&t?);
    }
    let mut files = archive.things::<FileLine>(FILES);
    while let Some(f) = files.recv().await {
        let f = f?;
        b.files.insert(f.file.sha256, f.path);
    }
    b.archive = Some(archive.clone());
    b.settings(archive.json(SETTINGS, SETTINGS_MAX).await?).await?;
    b.tags(archive.things(TAGS), contents.counts.tags).await?;
    b.places(archive.things(PLACES), contents.counts.places, made_at).await?;
    let total = contents.counts.documents + contents.counts.records;
    let mut done = 0;
    for plugin in archive.named(DOCUMENTS, LINES) {
        b.documents_of(&archive, &plugin, (&mut done, total)).await?;
    }
    for plugin in archive.named(RECORDS, LINES) {
        b.records_of(&archive, &plugin, (&mut done, total)).await?;
    }
    Ok(b.finish())
}

/// Looks again for a place for what waits.
pub async fn again(s: &AppState, user: &User, tx: &mpsc::Sender<BringLine>) -> Result<Brought, Stopped> {
    let mut b = Bringing::new(s, user, tx).await?;
    let all: BTreeSet<_> = b.held.iter().cloned().collect();
    let total = all.len() as u64;
    for (done, (plugin, key)) in all.into_iter().enumerate() {
        b.step("Looking for what waits".into(), done as u64, total).await;
        let scope = Scope { plugin: &plugin, owner: &user.id };
        let Some(c) = s.store.last_change(scope, UNMATCHED, &key).await.map_err(stored)? else { continue };
        let Some(waiting) = waiting(&c) else { continue };
        b.name(&waiting.title);
        // One that's refused stays: it's asked for again when asked to.
        let became = match b.place(&c.plugin, &waiting.thing).await? {
            Became::Left(why) => Became::Waits(why),
            became => became,
        };
        b.became(&c.plugin, waiting.thing, became).await?;
    }
    Ok(b.finish())
}

/// What waits for `user` here, a title at a time.
pub async fn waits(store: &Store, user: &User) -> palantarr_store::Result<Vec<WaitingFor>> {
    let mut all = BTreeMap::new();
    each_waiting(store, user, |c| {
        if let Some(w) = waiting(&c) {
            *all.entry(waiting_for(&w.thing, &w.title, w.why)).or_default() += 1;
        }
    })
    .await?;
    Ok(counted(all))
}

/// Gives `each` what waits for `user`, a few read at a time.
pub async fn each_waiting(store: &Store, user: &User, each: impl FnMut(Change)) -> palantarr_store::Result<()> {
    store.each_standing(&user.id, UNMATCHED, each).await
}

/// `text`, no longer than is said of one thing.
fn cut(text: String) -> String {
    match text.char_indices().nth(SAID_LONG) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

fn waiting(c: &Change) -> Option<Waiting> {
    serde_json::from_str(c.body.as_deref()?)
        .inspect_err(|e| tracing::warn!(key = %c.key, error = %e, "my data: what waits can't be read"))
        .ok()
}

fn waiting_for(thing: &Thing, title: &TitleLine, why: String) -> WaitingFor {
    let called = thing.title().or(Some(title.title.as_str()).filter(|t| !t.is_empty()));
    let title_ = called.or(thing.item().map(|i| i.item_id.as_str())).unwrap_or("Not of a title");
    WaitingFor { title: cut(title_.into()), media_type: title.item.media_type.clone(), why: cut(why), things: 0 }
}

fn counted(all: BTreeMap<WaitingFor, usize>) -> Vec<WaitingFor> {
    all.into_iter().map(|(w, things)| WaitingFor { things, ..w }).collect()
}

/// The key a thing waits under: the same thing waits once.
fn waiting_key(thing: &Thing) -> String {
    let item = thing.item().map(|i| format!("{}\n{}", i.plugin, i.item_id)).unwrap_or_default();
    digest_of(format!("{}\n{item}", thing.named()).as_bytes())
}

impl<'a> Bringing<'a> {
    async fn new(s: &'a AppState, user: &'a User, tx: &'a mpsc::Sender<BringLine>) -> Result<Self, Stopped> {
        let _ = tx.send(BringLine::Step { step: "Reading the libraries here".into(), done: 0, of: 1 }).await;
        let mut held = HashSet::new();
        each_waiting(&s.store, user, |c| _ = held.insert((c.plugin, c.key))).await.map_err(stored)?;
        Ok(Bringing {
            s,
            user,
            tx,
            plugins: known(s).await.map_err(stored)?,
            titles: Titles::read(s, user, HashMap::new()).await,
            named: HashMap::new(),
            found: HashMap::new(),
            archive: None,
            files: HashMap::new(),
            held,
            touched: BTreeSet::new(),
            said: Brought::default(),
            unsaid: 0,
            waiting: BTreeMap::new(),
        })
    }

    fn finish(self) -> Brought {
        // What a policy says of a title may rest on its user's documents.
        self.touched.iter().for_each(|p| self.s.media_cache.forget_decisions(p));
        let mut said = self.said;
        said.left_out.sort();
        said.left_out.dedup();
        if self.unsaid > 0 {
            let (what, why) = (format!("{} more", self.unsaid), format!("no more than {SAID_MAX} are said"));
            said.left_out.push(LeftOut { plugin: None, what, why });
        }
        Brought { waiting: counted(self.waiting), ..said }
    }

    /// Says how far it is; nobody reading doesn't stop it.
    async fn step(&self, step: String, done: u64, of: u64) {
        let _ = self.tx.send(BringLine::Step { step, done, of: of.max(done) }).await;
    }

    fn called<'n>(&'n self, plugin: &'n str) -> &'n str {
        self.plugins.get(plugin).map_or(plugin, |m| m.name.as_str())
    }

    fn name(&mut self, t: &TitleLine) {
        let text = serde_json::to_vec(t).expect("a title is plain JSON").into_boxed_slice();
        let named = self.named.entry((t.item.plugin.clone(), t.item.item_id.clone())).or_default();
        if !named.contains(&text) {
            named.push(text);
        }
    }

    fn left(&mut self, plugin: Option<&str>, what: impl Into<String>, why: impl Into<String>) {
        let one = LeftOut { plugin: plugin.map(str::to_owned), what: cut(what.into()), why: cut(why.into()) };
        if self.said.left_out.len() < SAID_MAX {
            self.said.left_out.push(one);
        } else if !self.said.left_out.contains(&one) {
            self.unsaid += 1;
        }
    }

    // --- What plugins kept and held ---

    /// Brings back what `plugin` kept, `done` of `total` before it.
    async fn documents_of(
        &mut self,
        archive: &Archive,
        plugin: &str,
        (done, total): (&mut u64, u64),
    ) -> Result<(), Stopped> {
        let mut lines = archive.lines(&format!("{DOCUMENTS}{plugin}{LINES}"));
        while let Some(line) = lines.recv().await {
            match line? {
                Line::Whole(line) => self.document_line(plugin, &line).await?,
                Line::TooLong => self.left(Some(plugin), "a document", TOO_LONG),
            }
            *done += 1;
            self.step(format!("What {} kept for you", self.called(plugin)), *done, total).await;
        }
        Ok(())
    }

    /// Brings back what `plugin` held, some records at a time.
    async fn records_of(
        &mut self,
        archive: &Archive,
        plugin: &str,
        (done, total): (&mut u64, u64),
    ) -> Result<(), Stopped> {
        let (mut lines, mut records) = (archive.lines(&format!("{RECORDS}{plugin}{LINES}")), vec![]);
        loop {
            let line = lines.recv().await.transpose()?;
            let last = line.is_none();
            match line {
                Some(Line::Whole(line)) => records.push(line),
                Some(Line::TooLong) => self.left(Some(plugin), "a record", TOO_LONG),
                None => {}
            }
            let bytes = records.iter().map(Vec::len).sum::<usize>();
            if last || records.len() == RECORDS_AT_ONCE || bytes > RECORDS_BYTES {
                *done += records.len() as u64;
                self.record_lines(plugin, std::mem::take(&mut records)).await?;
                self.step(format!("What {} held of you", self.called(plugin)), *done, total).await;
            }
            if last {
                return Ok(());
            }
        }
    }

    // --- The server's own ---

    async fn settings(&mut self, theirs: SettingsFile) -> Result<(), Stopped> {
        self.step("Your settings".into(), 0, 1).await;
        let now = Utc::now();
        let SettingsFile { settings, mut written_at } = theirs;
        written_at.retain(|key, _| settings.contains_key(key));
        written_at.values_mut().for_each(|at| *at = (*at).min(now));
        let all = settings.len() as u64;
        let merged = self.s.store.merge_settings(&self.user.id, &settings, &written_at).await;
        let taken = merged.map_err(stored)?.2 as u64;
        self.said.added += taken;
        self.said.there += all.saturating_sub(taken);
        Ok(())
    }

    async fn tags(&mut self, mut tags: Reading<TagLine>, total: u64) -> Result<(), Stopped> {
        let store = &self.s.store;
        let had = store.user_tags(&self.user.id).await.map_err(stored)?;
        let had: HashSet<_> = had.into_iter().map(|t| (t.media_type, t.scheme, t.value, t.tag)).collect();
        let mut done = 0;
        while let Some(t) = tags.recv().await {
            let t = t?;
            self.step("Your tags".into(), done, total).await;
            done += 1;
            if had.contains(&(t.media_type.clone(), t.scheme.clone(), t.value.clone(), t.tag.clone())) {
                self.said.there += 1;
                continue;
            }
            // By the title's ids, so on it whenever it comes here.
            let ids = BTreeMap::from([(t.scheme.clone(), t.value.clone())]);
            let kept = match tag_named(&t.tag).filter(|_| is_id(&t.media_type)) {
                Some(tag) => store.put_user_tag(&self.user.id, &t.media_type, &ids, tag).await.map_err(stored)?,
                None => false,
            };
            match kept {
                true => self.said.added += 1,
                false => self.left(None, "a tag", "it isn't one that can be kept"),
            }
        }
        Ok(())
    }

    async fn places(
        &mut self,
        mut places: Reading<PlaceLine>,
        total: u64,
        made_at: DateTime<Utc>,
    ) -> Result<(), Stopped> {
        let mut done = 0;
        while let Some(p) = places.recv().await {
            let mut p = p?;
            self.step("Where you got to".into(), done, total).await;
            done += 1;
            // A finished one that never said when: by the time it was taken away.
            p.reached_at = p.reached_at.or(p.finished.then_some(made_at));
            if !is_id(&p.item.plugin) {
                self.left(None, "a place", "its plugin's name isn't one");
                continue;
            }
            self.name(&p.titled());
            let (plugin, thing) = (p.item.plugin.clone(), Thing::Place(p));
            let became = self.place(&plugin, &thing).await?;
            self.became(&plugin, thing, became).await?;
        }
        Ok(())
    }

    async fn reached(&mut self, p: &PlaceLine) -> Result<Became, Stopped> {
        let Some(at) = p.reached_at else {
            return Ok(Became::Left("it doesn't say when it was reached".into()));
        };
        let to = match self.find(&p.item).await {
            Found::Here(to) => to,
            Found::No(why) => return Ok(Became::Waits(why)),
        };
        // Where in it is said by what plays it: another copy's isn't this one's.
        let cursor = p.cursor.clone().filter(|_| to.plugin == p.item.plugin);
        let update = ProgressUpdate {
            item_id: to.item_id,
            media_type: to.media_type,
            finished: p.finished,
            position: p.position,
            cursor,
            external_ids: p.external_ids.clone(),
            reached_at: None,
        };
        if let Some(problem) = update.problems() {
            return Ok(Became::Left(problem.into()));
        }
        let of = (to.plugin.as_str(), update.media_type.as_str(), update.item_id.as_str());
        let here = places::saved(self.s, self.user, of).await.map_err(stored)?;
        if here.is_some_and(|h| h.last_at >= Some(at)) {
            return Ok(Became::There);
        }
        let settled = places::settle(self.s, self.user, &to.plugin, &update, at.min(Utc::now()), Some(vec![])).await;
        match settled {
            Ok(None) => Ok(Became::Added),
            Ok(Some(_)) => Ok(Became::There),
            Err(r) => Err(format!("a place couldn't be saved ({})", r.status())),
        }
    }

    // --- Lines ---

    async fn document_line(&mut self, plugin: &str, line: &[u8]) -> Result<(), Stopped> {
        if !is_id(plugin) {
            self.left(None, "documents", "their plugin's name isn't one");
            return Ok(());
        }
        let doc: DocLine = match serde_json::from_slice(line) {
            Ok(doc) => doc,
            Err(e) => {
                self.left(Some(plugin), "a document", format!("it isn't one: {e}"));
                return Ok(());
            }
        };
        let thing = if doc.collection == UNMATCHED {
            // It waited there too.
            match serde_json::from_value::<Waiting>(doc.value) {
                Ok(w) => {
                    self.name(&w.title);
                    w.thing
                }
                Err(e) => {
                    self.left(Some(plugin), "something that waited", format!("it can't be read: {e}"));
                    return Ok(());
                }
            }
        } else {
            Thing::Document(doc)
        };
        let became = self.place(plugin, &thing).await?;
        self.became(plugin, thing, became).await
    }

    async fn record_lines(&mut self, plugin: &str, lines: Vec<Vec<u8>>) -> Result<(), Stopped> {
        if lines.is_empty() {
            return Ok(());
        }
        if !is_id(plugin) {
            self.left(None, "records", "their plugin's name isn't one");
            return Ok(());
        }
        let mut records: Vec<UserRecord> = vec![];
        for line in lines {
            match serde_json::from_slice(&line) {
                Ok(record) => records.push(record),
                Err(e) => self.left(Some(plugin), "a record", format!("it isn't one: {e}")),
            }
        }
        let became = self.records(plugin, &records).await;
        for (record, became) in records.into_iter().zip(became) {
            self.became(plugin, Thing::Record(record), became).await?;
        }
        Ok(())
    }

    /// Puts one thing where it goes here, if it has a place.
    async fn place(&mut self, plugin: &str, thing: &Thing) -> Result<Became, Stopped> {
        match thing {
            Thing::Place(p) => self.reached(p).await,
            Thing::Document(d) => self.document(plugin, d).await,
            Thing::Record(r) => {
                Ok(self.records(plugin, std::slice::from_ref(r)).await.pop().expect("an outcome a record"))
            }
        }
    }

    /// Counts what became of `thing`, and keeps it if it waits.
    async fn became(&mut self, plugin: &str, thing: Thing, became: Became) -> Result<(), Stopped> {
        let scope = Scope { plugin, owner: &self.user.id };
        let at = (plugin.to_owned(), waiting_key(&thing));
        match became {
            Became::Waits(_) if self.held.len() >= WAIT_MAX && !self.held.contains(&at) => {
                self.left(Some(plugin), said_of(&thing), "as much waits for its title here as may");
                return Ok(());
            }
            Became::Waits(why) => {
                let file = match &thing {
                    Thing::Document(d) => match self.file(plugin, &d.value).await? {
                        Ok(file) => file,
                        Err(why) => {
                            self.left(Some(plugin), said_of(&thing), why);
                            return Ok(());
                        }
                    },
                    _ => None,
                };
                let title = thing.item().and_then(|i| self.there(i)).unwrap_or_default();
                *self.waiting.entry(waiting_for(&thing, &title, why.clone())).or_default() += 1;
                let text = serde_json::to_string(&Waiting { title, why, thing, file }).map_err(stored)?;
                let kept = self.s.store.put_text(scope, UNMATCHED, &at.1, &text, Utc::now(), None).await;
                let _ = kept.map_err(stored)?;
                self.held.insert(at);
                return Ok(());
            }
            Became::Left(why) => self.left(Some(plugin), said_of(&thing), why),
            Became::Added => self.said.added += 1,
            Became::There => self.said.there += 1,
            Became::Both => self.said.both += 1,
        }
        if self.held.remove(&at) {
            let _ = self.s.store.delete_doc(scope, UNMATCHED, &at.1, None).await.map_err(stored)?;
        }
        self.touched.insert(at.0);
        Ok(())
    }

    // --- Titles ---

    /// `item` as the archive names it.
    fn there(&self, item: &UserItem) -> Option<TitleLine> {
        let named = self.named.get(&(item.plugin.clone(), item.item_id.clone()))?;
        let is_it = |t: &TitleLine| item.media_type.is_empty() || t.item.media_type == item.media_type;
        // told: each was written as one by `name`.
        named.iter().filter_map(|t| serde_json::from_slice::<TitleLine>(t).ok()).find(is_it)
    }

    async fn find(&mut self, item: &UserItem) -> Found {
        let there = self.there(item).unwrap_or_else(|| TitleLine { item: item.clone(), ..Default::default() });
        let ids = there.external_ids.clone().into_iter().collect();
        let key = (there.item.clone(), ids, there.title.clone());
        if let Some(found) = self.found.get(&key) {
            return found.clone();
        }
        let found = self.titles.find(self.s, self.user, &there).await;
        if self.found.len() >= FOUND_MAX {
            self.found.clear();
        }
        self.found.insert(key, found.clone());
        found
    }

    // --- Documents ---

    async fn document(&mut self, plugin: &str, d: &DocLine) -> Result<Became, Stopped> {
        if !collection_ok(&d.collection) || !ps::key_within(&d.key, KEY_MAX) {
            return Ok(Became::Left("its name isn't one a document may have".into()));
        }
        let Some(manifest) = self.plugins.get(plugin) else {
            return Ok(Became::Waits(format!("{plugin} isn't installed here")));
        };
        let declared = manifest.user_collection(&d.collection);
        if !declared.follows_user() {
            return Ok(Became::Left("it's for the device it was written on".into()));
        }
        let (mut key, mut value) = (d.key.clone(), d.value.clone());
        let user_data = manifest.user_data;
        let to = match &d.item {
            Some(item) => match self.find(item).await {
                Found::Here(to) => Some(to),
                Found::No(why) => return Ok(Became::Waits(why)),
            },
            None => None,
        };
        let asked = BringDoc { collection: d.collection.clone(), key, value, from: d.item.clone(), to };
        if user_data {
            match self.fitted(plugin, &asked).await {
                Ok(fitted) => BroughtDoc { key, value } = fitted,
                Err(why) => return Ok(Became::Waits(why)),
            }
            if !ps::key_within(&key, KEY_MAX) {
                return Ok(Became::Left(format!("{plugin} gave it a name no document may have")));
            }
        } else if asked.moved().is_some() {
            let why = format!("{} can't keep it for the title as it's named here", self.called(plugin));
            return Ok(Became::Waits(why));
        } else {
            BringDoc { key, value, .. } = asked;
        }
        let _ = without_secrets(&mut value, &declared.secret);
        if serde_json::to_vec(&value).map_err(stored)?.len() > DOC_MAX_BYTES {
            return Ok(Became::Left("it's larger than a document may be".into()));
        }
        if let Err(why) = self.file(plugin, &value).await? {
            return Ok(Became::Left(why));
        }
        let written_at = d.written_at.min(Utc::now());
        let to = Writing { plugin, collection: &d.collection, key, rule: declared.rule(), secret: &declared.secret };
        self.write(to, value, written_at).await
    }

    /// The document as its plugin keeps it here, for the item it is here.
    async fn fitted(&self, plugin: &str, doc: &BringDoc) -> Result<BroughtDoc, String> {
        let Some(p) = self.s.registry.find(plugin) else {
            return Err(format!("{} isn't running", self.called(plugin)));
        };
        let call = media::post(self.who(), &p, "user-data/bring-doc", doc);
        let fitted = Deadline::after(PLUGIN_TIMEOUT).within(call).await;
        fitted.map_err(|e| format!("{} didn't take it: {e}", self.called(plugin)))
    }

    fn who(&self) -> Who<'a> {
        Who { http: self.s.registry.http(), user: self.user, grants: &self.s.grants }
    }

    /// Writes a document by its collection's rule against the one here.
    async fn write(&self, to: Writing<'_>, value: Value, written_at: DateTime<Utc>) -> Result<Became, Stopped> {
        let scope = Scope { plugin: to.plugin, owner: &self.user.id };
        let store = &self.s.store;
        for _ in 0..TRIES {
            let here = store.last_change(scope, to.collection, &to.key).await.map_err(stored)?;
            let Some((had, h)) = here.as_ref().and_then(|h| Some((h.body.as_ref()?, h))) else {
                let text = serde_json::to_string(&value).map_err(stored)?;
                let kept = store.put_text(scope, to.collection, &to.key, &text, written_at, Some(0)).await;
                if kept.map_err(stored)?.is_ok() {
                    return Ok(Became::Added);
                }
                continue;
            };
            let mut plain: Value = serde_json::from_str(had).unwrap_or_default();
            let secrets = plain.clone();
            let _ = without_secrets(&mut plain, to.secret);
            if plain == value {
                return Ok(Became::There);
            }
            let (text, at) = match self.settled(&to, (had, h.written_at), &secrets, (&value, written_at)).await? {
                Settled::Over(text, at) => (text, at),
                Settled::Beside => return self.beside(&to, &value, written_at).await,
                Settled::As(became) => return Ok(became),
            };
            let kept = store.put_text(scope, to.collection, &to.key, &text, at, Some(h.version)).await;
            if kept.map_err(stored)?.is_ok() {
                return Ok(Became::Added);
            }
        }
        Err(format!("{} {} kept changing: try again", to.plugin, to.key))
    }

    /// How the archive's copy, of `written_at`, goes with the other one here,
    /// `had` of `had_at`, by its collection's rule.
    async fn settled(
        &self,
        to: &Writing<'_>,
        (had, had_at): (&str, DateTime<Utc>),
        secrets: &Value,
        (value, written_at): (&Value, DateTime<Utc>),
    ) -> Result<Settled, Stopped> {
        match to.rule {
            OnConflict::KeepBoth | OnConflict::Unknown => Ok(Settled::Beside),
            OnConflict::NewestWins if had_at >= written_at => Ok(Settled::As(Became::There)),
            OnConflict::NewestWins => Ok(Settled::Over(with_secrets(value.clone(), secrets, to.secret)?, written_at)),
            OnConflict::AskPlugin => {
                let text = serde_json::to_string(value).map_err(stored)?;
                let copies = MergeRequest {
                    key: to.key.clone(),
                    device: SyncedCopy { body: Some(text), written_at },
                    server: SyncedCopy { body: Some(had.to_owned()), written_at: had_at },
                };
                Ok(match crate::sync::merged(self.s, to.plugin, to.collection, &copies).await {
                    Ok(merged) => match merged.body.filter(|text| text != had) {
                        Some(text) => Settled::Over(text, Utc::now()),
                        // As it is here; one it would delete stays too.
                        None => Settled::As(Became::There),
                    },
                    Err(why) => Settled::As(Became::Waits(why)),
                })
            }
        }
    }

    /// Keeps the archive's copy beside the one here, as a device's is.
    async fn beside(&self, to: &Writing<'_>, value: &Value, written_at: DateTime<Utc>) -> Result<Became, Stopped> {
        let scope = Scope { plugin: to.plugin, owner: &self.user.id };
        let store = &self.s.store;
        for n in 0..TRIES {
            let key = conflict_key(&to.key, written_at + chrono::Duration::milliseconds(n));
            if !ps::key_within(&key, KEY_MAX) {
                break;
            }
            if let Some(had) = store.doc(scope, to.collection, &key).await.map_err(stored)? {
                if had.value == *value {
                    return Ok(Became::There);
                }
                continue;
            }
            let text = serde_json::to_string(value).map_err(stored)?;
            let kept = store.put_text(scope, to.collection, &key, &text, written_at, Some(0)).await;
            if kept.map_err(stored)?.is_ok() {
                return Ok(Became::Both);
            }
        }
        Ok(Became::Left("another copy of it is here, and there's no name to keep it beside it by".into()))
    }

    // --- Files ---

    /// Has the bytes of the file `value` names here, from the archive if
    /// they aren't yet; or why they can't be.
    async fn file(&mut self, plugin: &str, value: &Value) -> Result<Result<Option<UserFile>, String>, Stopped> {
        let Some(file) = UserFile::named_in(&value.to_string()) else { return Ok(Ok(None)) };
        let scope = Scope { plugin, owner: &self.user.id };
        let state = self.s.store.user_file_state(scope, &file).await.map_err(stored)?;
        if state.held && state.got == file.size {
            return Ok(Ok(Some(file)));
        }
        let there = self.archive.as_ref().zip(self.files.get(&file.sha256));
        let Some((archive, path)) = there else { return Ok(Err("its file isn't in the archive".into())) };
        let (mut parts, mut at) = (archive.parts(path, file.size.saturating_add(1)), 0);
        loop {
            // One of no bytes is a part of none.
            let part = match parts.recv().await {
                Some(Ok(part)) => part,
                Some(Err(why)) => return Ok(Err(why)),
                None if at == 0 && file.size == 0 => vec![],
                None => break,
            };
            // What a stop left of it is passed over: the same bytes, or it differs.
            let skip = usize::try_from(state.got.saturating_sub(at)).unwrap_or(usize::MAX).min(part.len());
            let (from, rest) = (at + skip as u64, part[skip..].to_vec());
            at += part.len() as u64;
            if rest.is_empty() && file.size > 0 {
                continue;
            }
            match self.s.store.add_to_user_file(scope, &file, from, rest).await.map_err(stored)? {
                Ok(state) if state.held => return Ok(Ok(Some(file))),
                Ok(_) => {}
                Err(refused) => return Ok(Err(format!("its file: {refused}"))),
            }
        }
        Ok(Err("its file in the archive is cut short".into()))
    }

    // --- Records ---

    /// Gives `plugin` the records whose title is here; an outcome each.
    async fn records(&mut self, plugin: &str, records: &[UserRecord]) -> Vec<Became> {
        let running = self.s.registry.find(plugin).filter(|p| p.manifest.user_data);
        let Some(p) = running else {
            let why = match self.plugins.get(plugin) {
                None => format!("{plugin} isn't installed here"),
                Some(m) if !m.user_data => format!("{} no longer keeps any", m.name),
                Some(m) => format!("{} isn't running", m.name),
            };
            return records.iter().map(|_| Became::Waits(why.clone())).collect();
        };
        let mut became: Vec<Option<Became>> = vec![];
        let mut asked = vec![];
        for r in records {
            let item = match &r.item {
                Some(item) => match self.find(item).await {
                    Found::Here(to) => Some(to),
                    Found::No(why) => {
                        became.push(Some(Became::Waits(why)));
                        continue;
                    }
                },
                None => None,
            };
            became.push(None);
            asked.push(UserRecord { item, ..r.clone() });
        }
        if asked.is_empty() {
            return became.into_iter().flatten().collect();
        }
        let count = asked.len();
        let call = media::post(self.who(), &p, "user-data/bring", &BringRecords { records: asked });
        let answer: Result<RecordsBrought, _> = Deadline::after(PLUGIN_TIMEOUT).within(call).await;
        let mut outcomes = match answer {
            Ok(a) if a.records.len() == count => a.records,
            Ok(_) => return waits_all(became, "its plugin didn't say what became of each"),
            Err(e) => return waits_all(became, &format!("its plugin failed: {e}")),
        }
        .into_iter();
        let outcome = |b: Option<Became>| {
            b.unwrap_or_else(|| match outcomes.next() {
                Some(RecordBrought::Added) => Became::Added,
                Some(RecordBrought::Refused { why }) => Became::Left(why),
                Some(RecordBrought::There) | None => Became::There,
            })
        };
        became.into_iter().map(outcome).collect()
    }
}

/// How two copies of a document go together.
enum Settled {
    /// This over the one here, as written then.
    Over(String, DateTime<Utc>),
    Beside,
    As(Became),
}

/// A document to write, and how it's settled with one here.
struct Writing<'a> {
    plugin: &'a str,
    collection: &'a str,
    key: String,
    rule: OnConflict,
    secret: &'a [String],
}

fn waits_all(became: Vec<Option<Became>>, why: &str) -> Vec<Became> {
    became.into_iter().map(|b| b.unwrap_or_else(|| Became::Waits(why.to_owned()))).collect()
}

/// `value` with the secrets the document here has: the archive has none.
fn with_secrets(mut value: Value, here: &Value, secret: &[String]) -> Result<String, Stopped> {
    if let Some(fields) = value.as_object_mut() {
        fields.extend(secret.iter().filter_map(|f| Some((f.clone(), here.get(f)?.clone()))));
    }
    serde_json::to_string(&value).map_err(stored)
}

/// What a thing not taken is called.
fn said_of(thing: &Thing) -> String {
    let what = match thing {
        Thing::Document(d) => &d.collection,
        Thing::Record(r) => &r.collection,
        Thing::Place(_) => "where you got to",
    };
    thing.title().map_or_else(|| what.to_owned(), |t| format!("{t} ({what})"))
}
