//! In-game saves as ordinary files: each of one user's, in a folder of
//! theirs, by a name the settings lay out. The file and the kept save are
//! brought in step both ways by the rules of [`palantarr_file_ops::steps`]:
//! changed in both, both are kept; one gone from either side is neither
//! deleted in the other nor put back. What another program makes of the
//! file is its own affair: the bytes are the core's save file.

use std::{
    fs,
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_file_ops::{
    TemplateContext, atomic_write, check_template,
    folder::{Opened, RECYCLED, is_ours},
    look::{self, Found, Look, Stamp},
    render_template, sanitize_segment,
    steps::{Sides, Step, name_is_sound, step},
};
use palantarr_sdk::{
    CONFLICT_INFIX, CheckOutcome, JobOutcome, Resolved, Setting, SettingKind, StoredDoc,
    answering::{NotAnswering, within},
    byte_size, log,
    one_user::For,
    runtime::{Expect, Host, HostError, PluginError, PluginStore},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::{FileOf, KeptDoc, SRAM, delete_from, keep_beside, kept_bytes};

pub const FOLDER: &str = "saves_folder";
pub const NAME: &str = "saves_name";
const DEFAULT_NAME: &str = "{file}.srm";
/// What the setting [`NAME`] is called.
const NAME_LABEL: &str = "Save's file name";
/// The placeholders it takes ([`path_for`]).
const NAMES: [&str; 4] = ["file", "folder", "title", "id"];
/// Says in the folder which palantarr keeps it.
pub const MARKER: &str = ".palantarr-by-emulatorjs-integration";
/// The run of saves a file's are of, where a browser's has its own.
const WRITER: &str = "file";
/// How long, in seconds, a file must have been still.
pub const SETTLE: u64 = 5;
/// How long the folder may take over one file: a slow one does.
const AT_MOST: Duration = Duration::from_secs(10);
/// How long a game being opened waits for the folder, in all.
const OPENING: Duration = Duration::from_secs(2);
/// The plugin's own collection, on this palantarr alone: a [`Filed`] a game.
const FILED: &str = "filed";

pub fn settings() -> Vec<Setting> {
    vec![
        Setting::new(FOLDER, "Saves folder", SettingKind::Directory).example("/home/me/Saves").describe(
            "Where in-game saves are also kept as files, for other programs, both ways. An existing folder, by its \
             whole path. It's for one user: the first to open a game once it's set. Empty: no files.",
        ),
        Setting::new(NAME, NAME_LABEL, SettingKind::Text).default_value(DEFAULT_NAME).describe(
            "What a game's save is called: {file} (its ROM's name, without the extension), {folder} (the \
             library's folder its ROM is in), {title}, {id}, and / between folders: {folder}/{file}.srm.",
        ),
    ]
}

/// A game, as the browser opening it says: by its key, with what its file
/// is named by.
#[derive(Clone, Debug, Default)]
pub struct Game {
    pub key: String,
    pub title: Option<String>,
    pub file: Option<String>,
    /// The library's folder its ROM is in.
    pub folder: Option<String>,
}

/// What's known of one game's file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Filed {
    /// The game's key.
    game: String,
    folder: String,
    path: String,
    /// The digest both the file and the kept save last had.
    agreed: Option<String>,
    /// The digest being put in the file, said before it is: a folder that
    /// stops answering may yet have it there, unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placing: Option<String>,
    look: Option<Look>,
}

/// Why a pass stops.
enum Stop {
    /// Its folder isn't answering.
    Silent(NotAnswering),
    Failed(PluginError),
}

impl From<NotAnswering> for Stop {
    fn from(silent: NotAnswering) -> Self {
        Stop::Silent(silent)
    }
}

impl From<PluginError> for Stop {
    fn from(e: PluginError) -> Self {
        Stop::Failed(e)
    }
}

impl From<HostError> for Stop {
    fn from(e: HostError) -> Self {
        Stop::Failed(e.into())
    }
}

/// How a pass went: how many saves are in step, and why the others aren't.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Went {
    pub in_step: usize,
    pub left: Vec<String>,
}

/// One save as it's kept: its document, and the copies beside it.
#[derive(Default)]
struct Stored {
    main: Option<StoredDoc<KeptDoc>>,
    copies: Vec<StoredDoc<KeptDoc>>,
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn bytes_of(doc: &KeptDoc) -> Option<Vec<u8>> {
    BASE64.decode(doc.data.as_str()?).ok()
}

fn digest_of(doc: &StoredDoc<KeptDoc>) -> Option<String> {
    bytes_of(&doc.value).map(|b| sha256(&b))
}

/// A file's name without its extension.
pub(crate) fn stem(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_owned()
}

/// Whether the files' name `settings` give can name one.
pub fn known(settings: &Resolved) -> CheckOutcome {
    let wrong = check_template(settings.text(NAME).unwrap_or(DEFAULT_NAME), &NAMES).err();
    CheckOutcome::known(&wrong.map(|e| format!("{NAME_LABEL}: {e}")).into_iter().collect::<Vec<_>>())
}

/// Where the file of `game` goes, by the layout `name`.
fn path_for(name: &str, game: &Game) -> Result<String, String> {
    let id = game.key.split_once(':').map_or(game.key.as_str(), |(_, id)| id);
    let values = [game.file.as_deref().map(stem), game.folder.clone(), game.title.clone(), Some(id.to_owned())];
    let mut context = TemplateContext::new();
    for (field, value) in NAMES.into_iter().zip(values) {
        let value = value.map(|v| sanitize_segment(&v)).filter(|v| !v.is_empty());
        if value.is_none() && name.contains(&format!("{{{field}")) {
            return Err(format!(
                "its {field} isn't known, which the file's name is made of: open it, and save in it, once"
            ));
        }
        context.set(field, value.unwrap_or_default());
    }
    let path = render_template(name, &context).map_err(|e| format!("the file's name: {e}"))?;
    let parts: Option<Vec<&str>> = path.iter().map(|p| p.to_str()).collect();
    let path = parts.map(|p| p.join("/")).filter(|p| name_is_sound(p) && !is_ours(p));
    path.ok_or_else(|| "its file's name isn't one every system can hold".into())
}

/// A pass over the saves of one user.
pub struct Files<'a> {
    host: &'a Host,
    store: PluginStore,
    folder: String,
    name: String,
    settle: u64,
    /// How much longer whoever waits for the folder does.
    left: Option<Mutex<Duration>>,
}

impl<'a> Files<'a> {
    /// For the folder `settings` name, if they do; the saves in `store`.
    pub fn set(host: &'a Host, store: PluginStore, settings: &Resolved, settle: u64) -> Option<Files<'a>> {
        let name = settings.text(NAME).unwrap_or(DEFAULT_NAME).to_owned();
        Some(Files { host, store, folder: settings.text(FOLDER)?.to_owned(), name, settle, left: None })
    }

    /// What `work`, which touches the folder, comes to.
    async fn touch<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> Result<T, NotAnswering> {
        let left = || self.left.as_ref().map(|l| l.lock().unwrap_or_else(PoisonError::into_inner));
        let (since, at_most) = (Instant::now(), left().map_or(AT_MOST, |l| (*l).max(Duration::from_millis(50))));
        let came = within(&palantarr_sdk::local_path(&self.folder), at_most, work).await;
        if let Some(mut left) = left() {
            *left = left.saturating_sub(since.elapsed());
        }
        came
    }

    /// Brings `only` in step, one that's perhaps not kept yet, or every
    /// save. `Err` within: the folder can't be used, and why.
    pub async fn pass(&self, only: Option<&Game>) -> Result<Result<Went, String>, PluginError> {
        match self.passed(only).await {
            Ok(went) => Ok(went),
            Err(Stop::Silent(silent)) => Ok(Err(format!("{silent}: {MEANWHILE}"))),
            Err(Stop::Failed(e)) => Err(e),
        }
    }

    async fn passed(&self, only: Option<&Game>) -> Result<Result<Went, String>, Stop> {
        let filed = self.host.store().list_all::<Filed>(FILED, "", None).await?;
        let filed: Vec<Filed> = filed.into_iter().map(|d| d.value).filter(|f| f.folder == self.folder).collect();
        let used = filed.iter().any(|f| f.agreed.is_some());
        let (folder, id) = (self.folder.clone(), self.host.own_id().await?);
        let opened = match self.touch(move || opened(&folder, used, &id)).await? {
            Ok(opened) => opened,
            Err(why) => return Ok(Err(why)),
        };
        let mut went = Went::default();
        for (game, stored) in self.saves(only).await? {
            let said = |why: String| format!("{}: {why}", game.title.as_deref().unwrap_or(&game.key));
            match self.one(&opened, &game, stored, &filed).await? {
                Ok(()) => went.in_step += 1,
                Err(why) => went.left.push(said(why)),
            }
        }
        Ok(Ok(went))
    }

    /// The saves kept, each with its copies.
    async fn saves(&self, only: Option<&Game>) -> Result<Vec<(Game, Stored)>, PluginError> {
        let mut all = std::collections::BTreeMap::<String, Stored>::new();
        if let Some(game) = only {
            all.insert(game.key.clone(), Stored::default());
        }
        for doc in self.store.list_all::<KeptDoc>(SRAM.collection, only.map_or("", |g| &g.key), None).await? {
            let (key, copy) = doc.key.split_once(CONFLICT_INFIX).map_or((doc.key.as_str(), false), |(k, _)| (k, true));
            if only.is_some_and(|g| g.key != key) {
                continue;
            }
            let of = all.entry(key.to_owned()).or_default();
            if copy { of.copies.push(doc) } else { of.main = Some(doc) }
        }
        let named = |(key, stored): (String, Stored)| {
            let doc = stored.main.as_ref().or(stored.copies.first()).map(|d| &d.value);
            let game = only.cloned().unwrap_or_else(|| Game {
                key,
                title: doc.and_then(|d| d.title.clone()),
                file: doc.and_then(|d| d.rom().map(str::to_owned)),
                folder: doc.and_then(|d| d.folder.clone()),
            });
            (game, stored)
        };
        Ok(all.into_iter().map(named).collect())
    }

    /// Brings one save in step with its file; why it isn't.
    async fn one(
        &self,
        opened: &Opened,
        game: &Game,
        mut stored: Stored,
        filed: &[Filed],
    ) -> Result<Result<(), String>, Stop> {
        let path = match path_for(&self.name, game) {
            Ok(path) => path,
            Err(why) => return Ok(Err(why)),
        };
        let same = |f: &&Filed| f.path.to_lowercase() == path.to_lowercase();
        if filed.iter().filter(same).any(|f| f.game != game.key) {
            return Ok(Err(format!("another game's save is {path}: add {{id}} to the Save's file name")));
        }
        let mut now = filed.iter().find(|f| f.game == game.key && f.path == path).cloned().unwrap_or_else(|| Filed {
            game: game.key.clone(),
            folder: self.folder.clone(),
            path: path.clone(),
            ..Filed::default()
        });
        let was = now.clone();
        self.drop_twins(&mut stored).await?;
        let done = self.act(opened, game, &mut now, &stored).await;
        if now != was {
            self.note(&now).await?;
        }
        done
    }

    /// Keeps what's known of a game's file.
    async fn note(&self, filed: &Filed) -> Result<(), PluginError> {
        let key = sha256(format!("{}\n{}\n{}", self.folder, filed.game, filed.path).as_bytes());
        let _ = self.host.store().put(FILED, &key, filed, Expect::Any).await?;
        Ok(())
    }

    /// Deletes the copies that are the same as the save: it reached here
    /// both as a file and as itself.
    async fn drop_twins(&self, stored: &mut Stored) -> Result<(), PluginError> {
        let Some(main) = stored.main.as_ref().and_then(digest_of) else { return Ok(()) };
        for copy in stored.copies.extract_if(.., |c| digest_of(c).as_ref() == Some(&main)) {
            delete_from(&self.store, &SRAM, &copy.key).await?;
        }
        Ok(())
    }

    async fn act(
        &self,
        opened: &Opened,
        game: &Game,
        filed: &mut Filed,
        stored: &Stored,
    ) -> Result<Result<(), String>, Stop> {
        const TWICE: &str = "it changed here and in its file: choose one under Saves, in the game";
        let path = filed.path.clone();
        let (at, name, settle, mut look) = (opened.clone(), path.clone(), self.settle, filed.look.clone());
        let (found, look) = self.touch(move || (look::at(&at, &name, &mut look, settle), look)).await?;
        filed.look = look;
        let disk = match found {
            Found::Gone => None,
            Found::Is(file) => Some(file.sha256),
            // The next pass finds it still.
            Found::Moving => return Ok(Ok(())),
            Found::Not(why) => return Ok(Err(why)),
        };
        // Put there by a pass that never heard.
        if filed.placing.take().is_some_and(|p| Some(&p) == disk.as_ref()) {
            filed.agreed.clone_from(&disk);
        }
        let main = stored.main.as_ref();
        let sides = Sides { disk: disk.clone(), agreed: filed.agreed.clone(), stored: main.and_then(digest_of) };
        let copied = disk.is_some() && stored.copies.iter().any(|c| digest_of(c) == disk);
        match step(&sides) {
            Step::Agree => filed.agreed = disk,
            Step::Place { over: Some(_) } | Step::KeepBoth if copied => {
                filed.agreed = disk;
                return Ok(Err(TWICE.into()));
            }
            Step::Place { over } => {
                let Some(bytes) = main.and_then(|m| bytes_of(&m.value)) else { return Ok(Ok(())) };
                filed.placing.clone_from(&sides.stored);
                self.note(filed).await?;
                let (at, folder) = (opened.clone(), self.folder.clone());
                let stamp = match self.touch(move || placed(&at, &folder, &path, &bytes, over.as_deref())).await? {
                    Ok(stamp) => stamp,
                    Err(why) => return Ok(Err(why)),
                };
                (filed.placing, filed.agreed) = (None, sides.stored);
                filed.look = stamp.zip(filed.agreed.as_deref()).map(|(stamp, digest)| Look::placed(stamp, digest));
            }
            both @ (Step::Store { .. } | Step::KeepBoth) => {
                let (at, of, is) = (opened.clone(), game.clone(), disk.clone());
                let doc = match self.touch(move || read(&at, &path, &of, is.as_deref())).await? {
                    Ok(Some(doc)) => doc,
                    Ok(None) => return Ok(Ok(())),
                    Err(why) => return Ok(Err(why)),
                };
                if both == Step::KeepBoth {
                    if keep_beside(&self.store, &SRAM, &game.key, &doc).await?.is_some() {
                        filed.agreed = disk;
                    }
                    return Ok(Err(TWICE.into()));
                }
                let expect = main.map_or(Expect::Absent, |m| Expect::Version(m.version));
                // Written by another meanwhile: the next pass sees both.
                if self.store.put(SRAM.collection, &game.key, &doc, expect).await?.is_ok() {
                    filed.agreed = disk;
                }
            }
            // One gone from either side is left as it is; these two are
            // never asked for here.
            Step::Nothing | Step::Ask(_) | Step::RemoveHere { .. } | Step::RemoveStored { .. } => {}
        }
        Ok(Ok(()))
    }
}

/// What becomes of a save while its folder is away.
const MEANWHILE: &str = "what's saved meanwhile is kept, and goes there once it's back";

/// The user's `folder`, for the palantarr `id`, whose saves are in it
/// already where it's `used`; or why it can't be.
fn opened(folder: &str, used: bool, id: &str) -> Result<Opened, String> {
    if used && !Opened::is_claimed(folder, MARKER) {
        if !palantarr_sdk::local_path(folder).is_dir() {
            return Err(format!("{folder} can't be reached: {MEANWHILE}"));
        }
        return Err(format!(
            "the saves were in {folder}, and it's empty now, or another: bring it back; or empty the Saves folder \
             setting, save, and set it again to have every save written there"
        ));
    }
    Opened::claim(folder, MARKER, id).map_err(|why| format!("{folder}: {why}"))
}

/// The file at `path` as a save of `game`, if it's still the bytes `is`.
fn read(opened: &Opened, path: &str, game: &Game, is: Option<&str>) -> Result<Option<KeptDoc>, String> {
    let bytes = fs::read(opened.at(path)?).map_err(|e| format!("its file can't be read: {e}"))?;
    if Some(sha256(&bytes).as_str()) != is {
        return Ok(None);
    }
    let doc = KeptDoc {
        data: Value::String(BASE64.encode(bytes)),
        title: game.title.clone(),
        file: game.file.clone().map(FileOf::Rom),
        folder: game.folder.clone(),
        writer: Some(WRITER.into()),
    };
    if kept_bytes(&doc) > SRAM.cap {
        return Err(format!("its file is larger than a save is kept ({})", byte_size(SRAM.cap as u64)));
    }
    Ok(Some(doc))
}

/// Puts `bytes` at `path`; the file there, of the bytes `over`, goes to the
/// recycle folder first. How it looks there; not while `folder`, which
/// `opened` is, isn't the one it was.
fn placed(
    opened: &Opened,
    folder: &str,
    path: &str,
    bytes: &[u8],
    over: Option<&str>,
) -> Result<Option<Stamp>, String> {
    if !Opened::is_claimed(folder, MARKER) {
        return Err("its folder went as it was looked at: tried again shortly".into());
    }
    let staged = format!("{RECYCLED}/save-{}", sha256(bytes));
    let to = opened.at(&staged)?;
    let unwritten = |e: String| format!("its file can't be written: {e}");
    to.parent().map_or(Ok(()), fs::create_dir_all).map_err(|e| unwritten(e.to_string()))?;
    atomic_write(&to, bytes, true).map_err(|e| unwritten(e.to_string()))?;
    if let Some(over) = over {
        let is_it = |p: &Path| match look::read(p) {
            Ok(now) if now.sha256 == over => Ok(()),
            Ok(_) => Err("a program wrote to its file just now: looked at again shortly".to_owned()),
            Err(e) => Err(format!("its file can't be read: {e}")),
        };
        opened.recycle(path, is_it)?;
    }
    opened.put(&staged, path, false).map_err(unwritten)?;
    Ok(opened.at(path).ok().and_then(|p| Stamp::at(&p).ok()))
}

/// A game being opened by `me`, before its save in `store`, theirs, is
/// read: what its file has comes first. The first user to open one takes the folder; another's saves have
/// no files. A failure is logged, and said by the job: the game opens, and
/// no later than [`OPENING`] for a folder that doesn't answer.
pub async fn opening(host: &Host, store: PluginStore, me: &For, settings: &Resolved, game: &Game) {
    let Some(mut files) = Files::set(host, store, settings, 0) else { return };
    files.left = Some(Mutex::new(OPENING));
    let went = async {
        if host.take_for(me).await?.is_err() {
            return Ok(());
        }
        match files.pass(Some(game)).await? {
            Ok(went) => went.left.iter().for_each(|why| log::warn!(why = why; "a save and its file aren't in step")),
            Err(why) => log::warn!(why = why; "the saves folder can't be used"),
        }
        Ok::<(), PluginError>(())
    };
    if let Err(e) = went.await {
        log::warn!(error = e; "a save and its file weren't brought in step");
    }
}

/// The job: every save of the folder's user. With no folder set, what was
/// known of the last is forgotten, and whose it was.
pub async fn job(host: &Host, settings: &Resolved, settle: u64) -> Result<JobOutcome, PluginError> {
    let whose = host.whom_for().await?;
    let store = whose.as_ref().map(|w| host.store_of(&w.id)).unwrap_or_else(|| host.store());
    let Some(files) = Files::set(host, store, settings, settle) else {
        for doc in host.store().list_all::<Value>(FILED, "", None).await? {
            let _ = host.store().delete(FILED, &doc.key, Expect::Any).await?;
        }
        if whose.is_some() {
            host.leave_for().await?;
        }
        return Ok(JobOutcome::ok("no saves folder set"));
    };
    let Some(whose) = whose else {
        return Ok(JobOutcome::ok("waiting for a game to be opened: the folder is for whoever opens the first"));
    };
    Ok(match files.pass(None).await? {
        Err(why) => JobOutcome::failed(why),
        Ok(Went { in_step, left }) if left.is_empty() => {
            JobOutcome::ok(format!("{in_step} saves of {} in step with their files", whose.name))
        }
        Ok(Went { in_step, left }) => JobOutcome::failed(format!("{in_step} saves in step; not {}", left.join("; "))),
    })
}
