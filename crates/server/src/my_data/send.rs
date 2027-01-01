//! The archive, written as it's downloaded: a document, and a part of a
//! file, held at a time. Its [`Contents`] come last, so they say what's in
//! it and what couldn't be read on the way.

use std::collections::{BTreeSet, HashMap, HashSet};

use axum::body::Bytes;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_api::my_data::LeftOut;
use palantarr_sdk::{Manifest, UserDocOf, UserFile, under_way::to_its_end};
use palantarr_store::{plugin_data::Scope, sync::Change};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc;

use super::{
    bring::{SAID_MAX, each_waiting},
    format::{
        CONTENTS, Contents, Counts, DOCUMENTS, DocLine, FILES, FILES_DIR, FORMAT, FileLine, LINES, PLACES, Person,
        README, RECORDS, SETTINGS, TABLES, TAGS, TITLES, UNMATCHED, VERSION,
    },
    parts::LeaveOut,
    tables::{self, Things},
    take::Taken,
};
use crate::{
    api::AppState,
    auth::User,
    downloads::{ZipStream, dedupe_filename, sanitize_filename},
};

/// What's read of a file at a time.
const PART: u64 = 1 << 20;
/// Documents read at a time.
const PAGE: u32 = 20;

/// A piece of the archive, or why the rest can't come.
pub type Piece = Result<Bytes, std::io::Error>;

/// Why it stopped: nobody reads it any more, or it can't be finished.
enum Stop {
    Gone,
    Failed(String),
}

impl From<palantarr_store::StoreError> for Stop {
    fn from(e: palantarr_store::StoreError) -> Self {
        tracing::error!(error = %e, "my data: storage");
        Stop::Failed("storage failed: see the server log".into())
    }
}

/// Bytes to write under a readable name once the documents are.
enum Plain {
    /// A file a document names.
    File(UserFile),
    /// A field of a document, in base64.
    Field { collection: String, key: String, field: String },
}

/// Bytes a document has of its own: the folder and name they go under.
type OfItsOwn = (String, String, Plain);

/// An entry being written: what its end says of it.
#[derive(Default)]
struct Entry {
    crc: crc32fast::Hasher,
    size: u64,
}

struct Writing {
    s: AppState,
    user: User,
    tx: mpsc::Sender<Piece>,
    zip: ZipStream,
    names: HashMap<String, usize>,
    counts: Counts,
    files: Vec<FileLine>,
    missing: Vec<LeftOut>,
    /// How many more are missing than are said.
    unsaid: usize,
    leave_out: LeaveOut,
    things: Things,
}

/// Sends `taken` down `tx` as an archive.
pub async fn send(s: AppState, user: User, taken: Taken, tx: mpsc::Sender<Piece>) {
    let mut w = Writing {
        s,
        user,
        tx: tx.clone(),
        zip: ZipStream::default(),
        names: HashMap::new(),
        counts: Counts::default(),
        files: vec![],
        missing: vec![],
        unsaid: 0,
        leave_out: taken.leave_out.clone(),
        things: Things::default(),
    };
    match to_its_end(w.all(taken)).await.unwrap_or_else(|why| Err(Stop::Failed(why))) {
        Ok(()) => {
            let _ = tx.send(Ok(w.zip.finish().into())).await;
        }
        Err(Stop::Gone) => {}
        // Part of it is sent: it can't be finished honestly, so it fails.
        Err(Stop::Failed(why)) => {
            let _ = tx.send(Err(std::io::Error::other(why))).await;
        }
    }
}

impl Writing {
    async fn all(&mut self, mut t: Taken) -> Result<(), Stop> {
        self.entry(README, readme(&self.user).into_bytes()).await?;
        self.json(SETTINGS, &t.settings).await?;
        self.list(PLACES, &t.places).await?;
        self.list(TAGS, &t.tags).await?;
        self.list(TITLES, t.titles.values()).await?;
        (self.counts.places, self.counts.tags) = (t.places.len() as u64, t.tags.len() as u64);
        drop(std::mem::take(&mut t.tags));
        for (plugin, records) in &t.records {
            let lines: Vec<Vec<u8>> = records.iter().map(line).collect();
            self.counts.records += lines.len() as u64;
            for r in records {
                self.things.add((plugin, &r.collection), r.title.as_deref(), r.item.as_ref(), &r.value);
            }
            self.entry(&format!("{RECORDS}{plugin}{LINES}"), lines.concat()).await?;
        }
        let mut plain = vec![];
        // What waits for its title is under a plugin with nothing else here, perhaps.
        let mut plugins: BTreeSet<String> = t.held.iter().map(|h| h.plugin.clone()).collect();
        each_waiting(&self.s.store, &self.user, |w| _ = plugins.insert(w.plugin)).await?;
        for plugin in plugins {
            let docs = t.docs.remove(&plugin).unwrap_or_default();
            self.documents(&plugin, t.manifests.get(&plugin), docs, &mut plain).await?;
        }
        self.tables(&t).await?;
        let mut done = HashSet::new();
        for (plugin, folder, name, what) in plain {
            self.plain(&plugin, (&folder, &name), what, &mut done).await?;
        }
        let files = std::mem::take(&mut self.files);
        self.list(FILES, &files).await?;
        self.contents(t).await
    }

    async fn tables(&mut self, t: &Taken) -> Result<(), Stop> {
        let things = std::mem::take(&mut self.things);
        if things.cut {
            let why = "there's more than a table is made of: all of it is in documents/ and records/";
            self.miss(LeftOut { plugin: None, what: "some lines of tables/".into(), why: why.into() });
        }
        let of_things = things.tables(&t.manifests, &t.titles);
        for (name, csv) in tables::of_titles(t).into_iter().chain(of_things) {
            let path = format!("{TABLES}{}.csv", sanitize_filename(&name.replace(['/', '\\'], "-"), "table"));
            let path = dedupe_filename(path, &mut self.names);
            self.entry(&path, csv.into_bytes()).await?;
        }
        Ok(())
    }

    async fn contents(&mut self, t: Taken) -> Result<(), Stop> {
        let unasked = t.unasked.into_iter().map(|f| LeftOut {
            plugin: Some(f.plugin),
            what: "what it holds of you".into(),
            why: format!("it couldn't be asked: {}", f.error),
        });
        let mut missing: Vec<LeftOut> = unasked.collect();
        missing.append(&mut self.missing);
        if self.unsaid > 0 {
            let why = format!("no more than {SAID_MAX} are said");
            missing.push(LeftOut { plugin: None, what: format!("{} more", self.unsaid), why });
        }
        let contents = Contents {
            format: FORMAT.into(),
            version: VERSION,
            made_at: chrono::Utc::now(),
            made_by: crate::version::version(),
            user: Person { id: self.user.id.clone(), name: self.user.name.clone() },
            counts: self.counts,
            left_out: t.left_out,
            missing,
        };
        self.json(CONTENTS, &contents).await
    }

    /// Says `one` isn't in it, unless as many are said already as may be.
    fn miss(&mut self, one: LeftOut) {
        if self.missing.len() < SAID_MAX {
            self.missing.push(one);
        } else {
            self.unsaid += 1;
        }
    }

    // --- Entries ---

    async fn piece(&self, bytes: Vec<u8>) -> Result<(), Stop> {
        self.tx.send(Ok(bytes.into())).await.map_err(|_| Stop::Gone)
    }

    async fn entry(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), Stop> {
        let mut e = self.begin(name).await?;
        self.more(&mut e, bytes).await?;
        self.end(e).await
    }

    async fn begin(&mut self, name: &str) -> Result<Entry, Stop> {
        let begun = self.zip.begin(name.as_bytes().to_vec());
        self.piece(begun).await?;
        Ok(Entry::default())
    }

    async fn more(&mut self, e: &mut Entry, bytes: Vec<u8>) -> Result<(), Stop> {
        e.crc.update(&bytes);
        e.size += bytes.len() as u64;
        self.zip.wrote(bytes.len());
        self.piece(bytes).await
    }

    async fn end(&mut self, e: Entry) -> Result<(), Stop> {
        let end = self.zip.end(e.crc.finalize(), e.size);
        self.piece(end).await
    }

    /// A JSON list, a thing a line, a part of it held at a time.
    async fn list<T: Serialize>(&mut self, name: &str, all: impl IntoIterator<Item = T>) -> Result<(), Stop> {
        let mut e = self.begin(name).await?;
        let mut part = b"[".to_vec();
        for (n, one) in all.into_iter().enumerate() {
            part.extend_from_slice(if n == 0 { b"\n" } else { b",\n" });
            serde_json::to_writer(&mut part, &one).map_err(|e| Stop::Failed(e.to_string()))?;
            if part.len() as u64 > PART {
                self.more(&mut e, std::mem::take(&mut part)).await?;
            }
        }
        part.extend_from_slice(b"\n]\n");
        self.more(&mut e, part).await?;
        self.end(e).await
    }

    async fn json(&mut self, name: &str, value: &impl Serialize) -> Result<(), Stop> {
        let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| Stop::Failed(e.to_string()))?;
        bytes.push(b'\n');
        self.entry(name, bytes).await
    }

    /// `plugin`'s documents, a line each; those with bytes of their own are
    /// noted in `plain`, by plugin, folder and name.
    async fn documents(
        &mut self,
        plugin: &str,
        manifest: Option<&Manifest>,
        mut of: HashMap<(String, String), UserDocOf>,
        plain: &mut Vec<(String, String, String, Plain)>,
    ) -> Result<(), Stop> {
        let mut e = self.begin(&format!("{DOCUMENTS}{plugin}{LINES}")).await?;
        let (mut since, mut files) = (0, HashSet::new());
        loop {
            let page = self.s.store.documents_of(&self.user.id, plugin, since, PAGE).await?;
            let Some(last) = page.last() else { break };
            since = last.seq;
            for c in page {
                // The server's own is elsewhere in it; one of a plugin that
                // never said which of its fields are secrets isn't in it.
                let given = manifest.is_some() && !c.collection.starts_with('@');
                if !given && c.collection != UNMATCHED || self.leave_out.document(&c) {
                    continue;
                }
                let secret = manifest.map(|m| m.user_collection(&c.collection).secret).unwrap_or_default();
                let of = of.remove(&(c.collection.clone(), c.key.clone())).unwrap_or_default();
                let Some((doc, bytes)) = self.document(c, &secret, of) else { continue };
                if let Some((folder, name, what)) = bytes
                    && self.is_here(plugin, (&folder, &name), &what, &mut files).await?
                {
                    plain.push((plugin.to_owned(), folder, name, what));
                }
                self.counts.documents += 1;
                self.more(&mut e, line(&doc)).await?;
            }
        }
        self.end(e).await
    }

    /// Whether there are bytes to write under that name, a file's once: a
    /// document may name one that isn't here, which is said.
    async fn is_here(
        &mut self,
        plugin: &str,
        name: (&str, &str),
        what: &Plain,
        files: &mut HashSet<String>,
    ) -> Result<bool, Stop> {
        let Plain::File(file) = what else { return Ok(true) };
        if files.contains(&file.sha256) {
            return Ok(false);
        }
        let scope = Scope { plugin, owner: &self.user.id };
        if !self.s.store.user_file_state(scope, file).await?.held {
            self.miss(missing(plugin, &path_of(name), "its bytes aren't here"));
            return Ok(false);
        }
        files.insert(file.sha256.clone());
        Ok(true)
    }

    /// `c` as a line, and the bytes of its own it has: their folder and name.
    fn document(&mut self, c: Change, secret: &[String], of: UserDocOf) -> Option<(DocLine, Option<OfItsOwn>)> {
        let body = c.body.unwrap_or_default();
        let mut value: Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(e) => {
                let what = format!("{} {}", c.collection, c.key);
                self.miss(LeftOut { plugin: Some(c.plugin), what, why: format!("it can't be read: {e}") });
                return None;
            }
        };
        let secrets_left_out = without_secrets(&mut value, secret);
        let file = UserFile::named_in(&body);
        let folder = of.title.clone().unwrap_or_else(|| c.plugin.clone());
        if of.plain.is_none() {
            self.things.add((&c.plugin, &c.collection), of.title.as_deref(), of.item.as_ref(), &value);
        }
        let (name, field) = of.plain.map_or((None, None), |p| (Some(p.name), p.field));
        let bytes = match (field, file) {
            (Some(field), _) => Some(Plain::Field { collection: c.collection.clone(), key: c.key.clone(), field }),
            (None, Some(file)) => Some(Plain::File(file)),
            (None, None) => None,
        };
        let bytes = bytes.map(|bytes| {
            let fallback = if let Plain::File(f) = &bytes { f.sha256.clone() } else { c.key.clone() };
            (folder, name.unwrap_or(fallback), bytes)
        });
        let doc = DocLine {
            collection: c.collection,
            key: c.key,
            written_at: c.written_at,
            title: of.title,
            item: of.item,
            secrets_left_out,
            value,
        };
        Some((doc, bytes))
    }

    // --- Files ---

    /// Writes bytes under a name of their own: a file named by documents of
    /// several plugins once.
    async fn plain(
        &mut self,
        plugin: &str,
        name: (&str, &str),
        what: Plain,
        done: &mut HashSet<String>,
    ) -> Result<(), Stop> {
        let path = path_of(name);
        let scope = Scope { plugin, owner: &self.user.id };
        match what {
            Plain::Field { collection, key, field } => {
                let doc = self.s.store.doc(scope, &collection, &key).await?;
                let bytes = doc.and_then(|d| BASE64.decode(d.value.get(&field)?.as_str()?).ok());
                match bytes {
                    Some(bytes) => {
                        self.counts.files += 1;
                        let path = dedupe_filename(path, &mut self.names);
                        self.entry(&path, bytes).await
                    }
                    None => {
                        self.miss(missing(plugin, &path, "its document doesn't hold it as its plugin says"));
                        Ok(())
                    }
                }
            }
            Plain::File(file) => {
                if done.contains(&file.sha256) {
                    return Ok(());
                }
                let Some(first) = self.s.store.user_file_part(scope, &file.sha256, 0, PART).await? else {
                    self.miss(missing(plugin, &path, "its bytes aren't here"));
                    return Ok(());
                };
                done.insert(file.sha256.clone());
                let path = dedupe_filename(path, &mut self.names);
                self.file(plugin, &file, &path, first).await?;
                self.counts.files += 1;
                self.files.push(FileLine { file, path });
                Ok(())
            }
        }
    }

    async fn file(&mut self, plugin: &str, file: &UserFile, path: &str, first: Vec<u8>) -> Result<(), Stop> {
        let (mut e, mut part) = (self.begin(path).await?, first);
        while !part.is_empty() {
            self.more(&mut e, part).await?;
            let scope = Scope { plugin, owner: &self.user.id };
            part = self.s.store.user_file_part(scope, &file.sha256, e.size, PART).await?.unwrap_or_default();
        }
        if e.size != file.size {
            return Err(Stop::Failed(format!("{path} ended after {} of its {} bytes", e.size, file.size)));
        }
        self.end(e).await
    }
}

/// Where bytes go in the archive, by their folder and name.
fn path_of((folder, name): (&str, &str)) -> String {
    format!("{FILES_DIR}{}/{}", sanitize_filename(folder, "untitled"), sanitize_filename(name, "file"))
}

fn missing(plugin: &str, path: &str, why: &str) -> LeftOut {
    LeftOut { plugin: Some(plugin.into()), what: path.into(), why: why.into() }
}

/// Takes `secret`'s fields out of a document: those that were there.
pub fn without_secrets(value: &mut Value, secret: &[String]) -> Vec<String> {
    let Some(fields) = value.as_object_mut() else { return vec![] };
    secret.iter().filter(|f| fields.remove(*f).is_some()).cloned().collect()
}

fn line(value: &impl Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(value).expect("a line of the archive is plain JSON");
    bytes.push(b'\n');
    bytes
}

fn readme(user: &User) -> String {
    format!(
        "Everything that was {}'s on a palantarr server.\n\n\
         files/       your files, by title: open them with the programs they're for\n\
         tables/      where you got to, your tags and the like as tables: a spreadsheet opens them, and
             \
         some are laid out as other programs import them\n\
         settings.json, places.json, tags.json, titles.json\n             \
         your settings, where you got to in titles, your tags, and the titles named in the rest\n\
         documents/   what each plugin kept for you, a JSON document a line\n\
         records/     what plugins held of you: what you asked for, say\n\
         files.json   which file in files/ a document means, by its SHA-256\n\
         palantarr.json  what this is, what isn't in it, and why\n\n\
         None of it needs palantarr to be read. To have it on a server again: Your settings, Bring it back.\n",
        if user.name.trim().is_empty() { &user.id } else { &user.name },
    )
}
