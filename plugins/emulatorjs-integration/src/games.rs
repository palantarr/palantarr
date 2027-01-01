//! Which of an item's files is its game, and the system that plays it
//! (`systems.json`, the one table): for the screen, which asks as it
//! opens one, and for a device keeping the item, which needs the system's
//! core ([`needs`]).

use std::{collections::BTreeMap, sync::LazyLock};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use palantarr_sdk::{NeededFile, Resolved, ViewedFile, ViewedItem, ViewerFit, ViewerNeeds, runtime::PluginError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    cores,
    firmware::{Firmware, Given},
};

const PLATFORM: &str = "platform:";
/// Beside a game, naming it: taken only where there's nothing else.
const BESIDE: &str = "info";

static SYSTEMS: LazyLock<Vec<System>> =
    LazyLock::new(|| serde_json::from_str(include_str!("systems.json")).expect("the plugin's own table"));

/// One of EmulatorJS's systems.
#[derive(Debug, Deserialize, Serialize)]
pub struct System {
    /// Its name there.
    pub system: String,
    pub label: String,
    /// How well it's played, as tried here (`docs/operating.md` says more).
    #[serde(default, skip_serializing)]
    fit: ViewerFit,
    /// What plays it, unless the user chose another.
    core: String,
    /// The platforms' tags its games carry.
    platforms: Vec<String>,
    /// Those of them nobody has tried a game of: its `fit` isn't theirs.
    #[serde(default, skip_serializing)]
    untried: Vec<String>,
    /// The types only its files have.
    #[serde(default)]
    types: Vec<String>,
    /// The extensions only its files have.
    extensions: Vec<String>,
    /// The extensions its core reads.
    opens: Vec<String>,
    /// Its core comes only with threads, which only one of the viewers has.
    #[serde(default)]
    threads: bool,
    /// The console's own, which its core looks for.
    #[serde(default, skip_serializing)]
    pub firmware: Option<Firmware>,
}

/// An item's game: which of its files, by its place among them, and its system.
#[derive(Debug, Serialize)]
struct Game {
    file: usize,
    system: &'static System,
}

/// What the viewer with `threads` or the one without opens: a game tagged
/// with a platform of its systems', or a file whose type is one's alone.
pub fn accepts(threads: bool) -> Vec<String> {
    SYSTEMS.iter().filter(|s| s.threads == threads).flat_map(System::accepts).collect()
}

/// How well each of those is played.
pub fn fits(threads: bool) -> BTreeMap<String, ViewerFit> {
    let opened = SYSTEMS.iter().filter(|s| s.threads == threads);
    let fit = |s: &System, a: &str| match a.strip_prefix(PLATFORM) {
        Some(platform) if has(&s.untried, platform) => ViewerFit::default(),
        _ => s.fit.clone(),
    };
    opened.flat_map(|s| s.accepts().map(move |a| (a.clone(), fit(s, &a)))).collect()
}

impl System {
    fn accepts(&self) -> impl Iterator<Item = String> {
        self.platforms.iter().map(|p| format!("{PLATFORM}{p}")).chain(self.types.iter().cloned())
    }
}

fn extension(file: &ViewedFile) -> String {
    file.filename.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default()
}

fn has(list: &[String], one: &str) -> bool {
    list.iter().any(|x| x == one)
}

pub fn systems() -> impl Iterator<Item = &'static System> {
    SYSTEMS.iter()
}

/// The system of an item of `types`: its platform's, else a type's own.
pub fn of_types(types: &[String]) -> Option<&'static System> {
    let tagged = types.iter().filter_map(|t| t.strip_prefix(PLATFORM));
    let by_tag = tagged.filter_map(|tag| SYSTEMS.iter().find(|s| has(&s.platforms, tag))).next();
    by_tag.or_else(|| types.iter().find_map(|t| SYSTEMS.iter().find(|s| has(&s.types, &t.to_lowercase()))))
}

/// The system of a file whose type, else whose extension, only one has.
fn system_of(file: &ViewedFile) -> Option<&'static System> {
    let (kind, ext) = (file.content_type.to_lowercase(), extension(file));
    let by_type = SYSTEMS.iter().find(|s| has(&s.types, &kind));
    by_type.or_else(|| SYSTEMS.iter().find(|s| has(&s.extensions, &ext)))
}

/// How readily `system` opens `file`, 0 the most; none, not at all. A ZIP it
/// doesn't read itself is unpacked for it.
fn rank(system: &System, file: &ViewedFile) -> Option<u8> {
    let ext = extension(file);
    if has(&system.extensions, &ext) || has(&system.types, &file.content_type) {
        Some(0)
    } else if has(&system.opens, &ext) {
        Some(if ext == BESIDE { 2 } else { 1 })
    } else {
        (ext == "zip").then_some(3)
    }
}

/// The game among `item`'s files, by the platform it's tagged with, and only
/// without one by the file itself.
fn game(item: &ViewedItem) -> Option<Game> {
    let tags = item.types.iter().filter_map(|t| t.strip_prefix(PLATFORM));
    for system in tags.filter_map(|tag| SYSTEMS.iter().find(|s| has(&s.platforms, tag))) {
        let ranked = item.files.iter().enumerate().filter_map(|(at, f)| Some((rank(system, f)?, at)));
        if let Some((_, file)) = ranked.min() {
            return Some(Game { file, system });
        }
    }
    item.files.iter().enumerate().find_map(|(file, f)| Some(Game { file, system: system_of(f)? }))
}

/// `POST game`, an item's types and files: its game, and what of its
/// system's firmware it's given; or null.
pub async fn call(body: Option<Value>, settings: &Resolved) -> Result<Value, PluginError> {
    #[derive(Serialize)]
    struct Found {
        #[serde(flatten)]
        game: Game,
        firmware: Given,
    }

    let body = body.ok_or_else(|| PluginError::BadRequest("which item's files?".into()))?;
    let item: ViewedItem = serde_json::from_value(body).map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let Some(game) = game(&item) else { return Ok(Value::Null) };
    let (of, ext) = (game.system, extension(&item.files[game.file]));
    let firmware = match &of.firmware {
        Some(f) => f.given(&of.label, Some(&ext), settings).await,
        None => Given::default(),
    };
    serde_json::to_value(Found { game, firmware }).map_err(PluginError::upstream)
}

/// `POST whole`, a file's first bytes ([`palantarr_probe::BROKEN_HEAD`], in
/// base64) and its size, where that's known: why it can't be whole, if they
/// say so ([`palantarr_probe::broken_head`]).
pub fn whole(body: Option<Value>) -> Result<Value, PluginError> {
    #[derive(Deserialize)]
    struct Head {
        head: String,
        size_bytes: Option<u64>,
    }

    let asked: Head =
        serde_json::from_value(body.unwrap_or_default()).map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let head = STANDARD.decode(asked.head).map_err(|e| PluginError::BadRequest(format!("head: {e}")))?;
    Ok(json!({ "broken": palantarr_probe::broken_head(&head, asked.size_bytes).map(palantarr_probe::Broken::why) }))
}

/// What opening `item` takes: its system's core, in both builds (which one,
/// the browser decides), and the report on it.
pub fn needs(item: &ViewedItem) -> ViewerNeeds {
    let paths = game(item).map(|g| cores::of(&g.system.core)).unwrap_or_default();
    ViewerNeeds { files: paths.into_iter().map(|path| NeededFile { set: cores::SET.into(), path }).collect() }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::Fit;
    use serde_json::json;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        why: String,
        item: ViewedItem,
        /// The system and the file; none, nothing is opened.
        game: Option<(String, String)>,
    }

    #[test]
    fn each_items_game_is_the_one_expected() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/games.json")).unwrap();
        for case in cases {
            let got = game(&case.item).map(|g| (g.system.system.clone(), case.item.files[g.file].filename.clone()));
            assert_eq!(got, case.game, "{}", case.why);
        }
    }

    #[test]
    fn a_game_needs_its_systems_core_in_every_build_there_is() {
        let paths = |platform: &str, file: &str| -> Vec<String> {
            let files = vec![ViewedFile { filename: file.into(), ..Default::default() }];
            let item = ViewedItem { types: vec![format!("{PLATFORM}{platform}")], files };
            needs(&item).files.into_iter().map(|f| f.path).collect()
        };
        let all = ["cores/reports/snes9x.json", "cores/snes9x-legacy-wasm.data", "cores/snes9x-wasm.data"];
        assert_eq!(paths("snes", "x.sfc"), all);
        assert_eq!(paths("snes", "x.txt"), [""; 0], "nothing it opens");
        for system in SYSTEMS.iter() {
            assert!(cores::of(&system.core).len() >= 2, "{}", system.system);
        }
    }

    #[test]
    fn a_system_is_the_viewer_with_threads_only_where_its_core_has_no_other_build() {
        assert_eq!(accepts(true), ["platform:psp", "platform:dos"]);
        assert!(!accepts(false).iter().any(|a| accepts(true).contains(a)));
        for system in SYSTEMS.iter() {
            let threaded = cores::of(&system.core).iter().any(|path| path.contains("-thread-"));
            assert_eq!(threaded, system.threads, "{}", system.system);
        }
    }

    #[test]
    fn each_system_says_how_well_it_plays() {
        let fits = fits(false);
        assert_eq!(fits.len(), accepts(false).len());
        assert_eq!(fits["platform:gamegear"].is, Fit::Well);
        assert_eq!(fits["application/x-gba-rom"].is, Fit::Well);
        assert_eq!(fits["platform:n64"].is, Fit::Partly);
        assert_eq!(fits["platform:saturn"], ViewerFit::default(), "nobody has tried it");
        for platform in ["fds", "sg1000", "pcenginecd", "supergrafx", "ngpc"] {
            assert_eq!(
                fits[&format!("{PLATFORM}{platform}")],
                ViewerFit::default(),
                "nor {platform}, whose core plays others"
            );
        }
    }

    #[tokio::test]
    async fn a_game_is_told_what_only_its_kind_needs() {
        let missing = async |platform: &str, file: &str| {
            let asked = json!({ "types": [format!("{PLATFORM}{platform}")], "files": [{ "filename": file }] });
            let said = call(Some(asked), &Resolved::default()).await.unwrap();
            said["firmware"]["missing"].as_str().map(str::to_owned)
        };
        assert!(missing("nes", "x.fds").await.unwrap().contains("disksys.rom"));
        assert_eq!(missing("nes", "x.nes").await, None);
        assert!(missing("pcengine", "x.chd").await.unwrap().contains("syscard3.pce"));
        assert_eq!(missing("pcengine", "x.pce").await, None);
        assert!(missing("segacd", "x.chd").await.is_some());
        assert_eq!(missing("saturn", "x.cue").await, None, "its core has a stand-in");
        let of_chd = missing("saturn", "x.chd").await.unwrap();
        assert!(
            of_chd.contains("saturn_bios.bin") && of_chd.contains("this kind of Saturn game needs the"),
            "which can't read one: {of_chd}"
        );
    }

    #[tokio::test]
    async fn the_screen_is_told_the_file_and_its_system() {
        let asked = json!({ "types": [], "files": [{ "filename": "a.txt" }, { "filename": "x.gba" }] });
        let none = Resolved::default();
        let said = call(Some(asked), &none).await.unwrap();
        assert_eq!((&said["file"], &said["system"]["core"]), (&json!(1), &json!("mgba")));
        assert_eq!(said["firmware"], json!({ "files": [] }));
        assert!(call(Some(json!({ "files": [] })), &none).await.unwrap().is_null());
        assert!(call(None, &none).await.is_err());
    }

    #[test]
    fn a_file_whose_first_bytes_say_it_cant_be_whole_says_why() {
        let mut head = [&b"MComprHD\0\0\0\x7c\0\0\0\x05"[..], &[1; 48]].concat();
        let said = |head: &[u8], size: Option<u64>| {
            whole(Some(json!({ "head": STANDARD.encode(head), "size_bytes": size }))).unwrap()["broken"].clone()
        };
        assert_eq!(said(&head, None), Value::Null, "its size not known");
        assert!(said(&head, Some(900)).as_str().unwrap().contains("cut short"));
        head[40..48].fill(0);
        assert!(said(&head, None).as_str().unwrap().contains("isn't finished"));
        assert!(whole(Some(json!({ "head": "?" }))).is_err());
        assert!(whole(None).is_err());
    }
}
