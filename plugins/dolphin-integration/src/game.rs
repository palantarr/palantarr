//! Which of an item's files is its game, and which console's.

use std::path::Path;

use palantarr_sdk::{Item, ItemFile};
use palantarr_session_program::library;

/// The consoles Dolphin plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    GameCube,
    Wii,
}

/// What Dolphin opens, best first: a disc's image, whole then packed, then
/// a program or a channel.
const OPENS: [&str; 12] = ["iso", "gcm", "rvz", "wbfs", "ciso", "gcz", "wia", "tgc", "nfs", "dol", "elf", "wad"];

impl Console {
    pub const ALL: [Console; 2] = [Console::GameCube, Console::Wii];

    /// Its viewer's id, which a session says: an item's platform is a tag
    /// the server matches viewers by, and the plugin isn't told.
    pub fn viewer(self) -> &'static str {
        match self {
            Console::GameCube => "gamecube",
            Console::Wii => "wii",
        }
    }

    /// The console the viewer `id` is for.
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.viewer() == id)
    }

    /// Its television's size: the GameCube's is 4:3, most of the Wii's games
    /// fill 16:9.
    pub fn screen(self) -> (u32, u32) {
        match self {
            Console::GameCube => (960, 720),
            Console::Wii => (1280, 720),
        }
    }
}

fn rank(name: &str) -> Option<usize> {
    let extension = Path::new(name).extension()?.to_str()?.to_lowercase();
    OPENS.iter().position(|e| *e == extension)
}

/// The game among `item`'s files that holds one of `parts`, or any for none:
/// the one Dolphin opens best, the first of several alike (a game's first
/// disc).
pub fn file_of<'a>(item: &'a Item, parts: &'a [String]) -> Option<&'a ItemFile> {
    // An update or an addon isn't the game.
    let media = library::files_of(item, parts).filter(|f| f.kind.as_deref().is_none_or(|k| k == "pack"));
    media.filter_map(|f| Some((rank(&f.name)?, f))).min_by_key(|(rank, _)| *rank).map(|(_, f)| f)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        why: String,
        files: Vec<ItemFile>,
        #[serde(default)]
        parts: Vec<String>,
        opens: Option<String>,
    }

    #[test]
    fn each_items_game_is_the_one_expected() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/games.json")).unwrap();
        for case in cases {
            let item = Item { files: case.files, ..Default::default() };
            assert_eq!(file_of(&item, &case.parts).map(|f| f.name.clone()), case.opens, "{}", case.why);
        }
    }
}
