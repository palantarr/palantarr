//! A system's own firmware, which some cores can't run without: files the
//! user has, in a folder of theirs. Only those the table (`systems.json`)
//! names are ever read, and only read. None is fetched, or looked for, and
//! neither their bytes nor where they are is logged.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use palantarr_file_ops::folder::Opened;
use palantarr_sdk::{
    AppRequest, CheckOutcome, Resolved, Setting, SettingKind,
    answering::{NotAnswering, within},
    runtime::PluginError,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{games, parts::PART_BYTES};

pub const FOLDER: &str = "system_folder";
/// The check the viewers name: whether one can open an item.
pub const CHECK: &str = "firmware";
/// How long the folder may take to say what's in it, a game waiting to
/// open; and to give a part of a file.
const LOOKED: Duration = Duration::from_millis(1500);
const READ: Duration = Duration::from_secs(10);
const SILENT: &str = "the System folder isn't answering";

pub fn setting() -> Setting {
    Setting::new(FOLDER, "System folder", SettingKind::Directory).example("/home/me/System").describe(
        "Where you keep your consoles' own firmware, by its whole path. ColecoVision, 3DO, Mega CD and PC-FX games \
         need it, and discs for the PC Engine and NES. It's only read.",
    )
}

/// What a system's core looks for.
#[derive(Debug, Deserialize)]
pub struct Firmware {
    /// Its files, by the names the core knows them by.
    pub files: Vec<String>,
    /// Nothing runs without one of them.
    #[serde(default)]
    needed: bool,
    /// Nor a game of these extensions, which its core's stand-in can't read.
    #[serde(default)]
    needed_for: Vec<String>,
    /// The extensions of the games it's for; none, every one.
    #[serde(default)]
    only: Vec<String>,
}

/// What of its system's firmware a game is given.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Given {
    /// The files that are there.
    files: Vec<String>,
    /// Why it can't run, if it can't.
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<String>,
}

impl Firmware {
    /// What a game of `label` whose file ends in `extension` is given, by
    /// the folder `settings` name; none known, that of any of its games.
    pub async fn given(&self, label: &str, extension: Option<&str>, settings: &Resolved) -> Given {
        let among = |of: &[String]| extension.is_some_and(|ext| of.iter().any(|o| o == ext));
        let applies = self.only.is_empty() || among(&self.only);
        let needed = self.needed || among(&self.needed_for);
        if !applies {
            return Given::default();
        }
        let folder = folder(settings);
        let set = folder.is_some();
        let there = match folder {
            Some(folder) => there(folder, self.files.clone()).await,
            None => Ok((vec![], None)),
        };
        let (files, why) = match there {
            Err(_) => (vec![], SILENT.to_owned()),
            Ok((files, Some(unread))) => (files, unread),
            Ok((files, None)) if set => (files, "it isn't in EmulatorJS's System folder".into()),
            Ok((files, None)) => (files, "EmulatorJS has no System folder set (Plugins, in its settings)".into()),
        };
        let missing = (needed && files.is_empty()).then(|| self.lacks(label, &why));
        Given { files, missing }
    }

    fn lacks(&self, label: &str, why: &str) -> String {
        let what = match self.files.as_slice() {
            [one] => one.clone(),
            many => format!("one of {}", many.join(", ")),
        };
        let whose = if self.only.is_empty() && self.needed_for.is_empty() {
            format!("{label} games need")
        } else {
            format!("this kind of {label} game needs")
        };
        format!("{whose} the console's own firmware ({what}), and {why}")
    }
}

fn folder(settings: &Resolved) -> Option<Opened> {
    settings.text(FOLDER).filter(|f| !f.trim().is_empty()).map(Opened::unclaimed)
}

/// The file `name` in `folder`, if it's one, and not by a link out of it; an
/// error, when it's there and can't be read.
fn file(folder: &Opened, name: &str) -> io::Result<Option<(File, u64)>> {
    let Ok(at) = folder.at(name) else { return Ok(None) };
    let opened = std::fs::metadata(&at).and_then(|m| Ok(m.is_file().then_some((File::open(&at)?, m.len()))));
    match opened {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        opened => opened.inspect_err(
            |e| palantarr_sdk::log::warn!(name = name, error = e.to_string(); "a console's firmware can't be read"),
        ),
    }
}

/// Those of `names` that are in `folder`, and why one there can't be read.
async fn there(folder: Opened, names: Vec<String>) -> Result<(Vec<String>, Option<String>), NotAnswering> {
    let root = folder.root().to_path_buf();
    let looked = move || {
        let (mut files, mut unread) = (vec![], None);
        for name in names {
            match file(&folder, &name) {
                Ok(Some(_)) => files.push(name),
                Ok(None) => {}
                Err(e) => unread = Some(format!("{name}, in EmulatorJS's System folder, can't be read: {}", e.kind())),
            }
        }
        (files, unread)
    };
    within(&root, LOOKED, looked).await
}

/// Whether the viewers can open an item of `types`; asked of none, how the
/// folder is.
pub async fn check(types: &[String], settings: &Resolved) -> CheckOutcome {
    if !types.is_empty() {
        let of = games::of_types(types).and_then(|s| Some((s, s.firmware.as_ref()?)));
        let missing = match of {
            Some((system, firmware)) => firmware.given(&system.label, None, settings).await.missing,
            None => None,
        };
        return match missing {
            Some(missing) => CheckOutcome::failed(missing),
            None => CheckOutcome::ok("Ready"),
        };
    }
    let Some(folder) = folder(settings) else {
        return CheckOutcome::ok("No System folder is set: games that need their console's own firmware don't open");
    };
    let root = folder.root().to_path_buf();
    let looked = within(&root, LOOKED, move || {
        let has = |f: &Firmware| f.files.iter().any(|name| matches!(file(&folder, name), Ok(Some(_))));
        let having = games::systems().filter(|s| s.firmware.as_ref().is_some_and(has));
        folder.root().is_dir().then(|| having.map(|s| s.label.as_str()).collect::<Vec<_>>())
    });
    let labels = match looked.await {
        Err(_) => return CheckOutcome::failed("The System folder isn't answering"),
        Ok(None) => return CheckOutcome::failed("The System folder isn't there, or can't be opened"),
        Ok(Some(labels)) => labels,
    };
    match labels.is_empty() {
        true => CheckOutcome::ok("The System folder has no firmware by a name a core looks for"),
        false => CheckOutcome::ok(format!("Firmware for: {}", labels.join(", "))),
    }
}

/// `GET firmware/{system}/{name}?from=`: a part of one of the files the
/// table names for `system`, and its size.
pub async fn call(path: &str, req: &AppRequest, settings: &Resolved) -> Result<Value, PluginError> {
    let unknown = || PluginError::BadRequest("no core looks for that".into());
    let (system, name) = path.split_once('/').ok_or_else(unknown)?;
    let known = games::systems().filter(|s| s.system == system).find_map(|s| s.firmware.as_ref());
    if req.method != "GET" || !known.is_some_and(|f| f.files.iter().any(|f| f == name)) {
        return Err(unknown());
    }
    let from = match req.query.get("from") {
        None => 0,
        Some(n) => n.parse::<u64>().map_err(|_| PluginError::BadRequest("from is a number".into()))?,
    };
    let gone = || PluginError::BadRequest(format!("{name} isn't in the System folder any more"));
    let folder = folder(settings).ok_or_else(gone)?;
    let (root, of) = (folder.root().to_path_buf(), name.to_owned());
    let read = within(&root, READ, move || {
        let Some((mut file, size)) = file(&folder, &of)? else { return Ok(None) };
        let mut part = Vec::new();
        file.seek(SeekFrom::Start(from))?;
        file.take(PART_BYTES).read_to_end(&mut part)?;
        Ok::<_, io::Error>(Some((part, size)))
    });
    let read = read.await.map_err(|_| PluginError::Upstream(format!("{name} can't be read: {SILENT}")))?;
    let read = read.map_err(|e| PluginError::Upstream(format!("{name} can't be read: {}", e.kind())))?;
    let (part, size) = read.ok_or_else(gone)?;
    Ok(json!({ "data": BASE64.encode(part), "size": size }))
}
