//! EmulationStation's layout: a system
//! folder's `gamelist.xml` names each ROM (by its path, `./` the system
//! folder) and its media, kept in `images/`, `videos/` and `manuals/`
//! beside the ROMs. Read as what names a game and where its art is; a game
//! imported is added to it, and nothing already in it is changed.

use std::path::Path;

use palantarr_manager::{Described, art};
use palantarr_sdk::{ArtworkRole, runtime::PluginError};

/// A system folder's list of its games.
pub const FILE: &str = "gamelist.xml";
/// Its art in `images/`, as EmulationStation's scrapers name it: the
/// box art (`<rom>-thumb`), then the screenshot (`<rom>-image`).
const IMAGES: [&str; 2] = ["thumb", "image"];
/// What a new gamelist holds before its games.
const EMPTY: &str = "<?xml version=\"1.0\"?>\n<gameList>\n</gameList>\n";

/// What a gamelist says of one ROM: its path (`./`-less, from the system
/// folder), its name, year, and art (from the system folder too).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    pub path: String,
    pub name: Option<String>,
    pub year: Option<i32>,
    /// Its box art, else its screenshot.
    pub art: Option<String>,
}

/// The games `xml` lists; none when it doesn't parse.
pub fn games(xml: &str) -> Vec<Game> {
    let Ok(doc) = palantarr_xml::parse(xml) else { return vec![] };
    let text = |e: &palantarr_xml::Element, name: &str| {
        e.child(name).map(|c| c.text().trim().to_owned()).filter(|t| !t.is_empty())
    };
    doc.descendants()
        .filter(|e| e.name == "game")
        .filter_map(|g| {
            let path = plain(&text(g, "path")?);
            let year = text(g, "releasedate").and_then(|d| d.get(..4)?.parse().ok()).filter(|y| *y > 1900);
            let art = text(g, "thumbnail").or_else(|| text(g, "image")).map(|a| plain(&a));
            Some(Game { path, name: text(g, "name"), year, art })
        })
        .collect()
}

/// A gamelist's path as compared: `/`-separated, without its leading `./`.
fn plain(path: &str) -> String {
    let p = path.trim().replace('\\', "/");
    p.trim_start_matches("./").to_owned()
}

/// Library file `rel`'s system folder, and its path from there; none for
/// a file not in one.
fn in_system(rel: &str) -> Option<(&str, &str)> {
    rel.split_once('/').filter(|(system, rom)| !system.is_empty() && !rom.is_empty())
}

/// The system folder of library file `rel`, if it's in one.
pub fn system_of(rel: &str) -> Option<&str> {
    in_system(rel).map(|(system, _)| system)
}

/// The games system folder `system`'s gamelist lists (under
/// `library_root`); none without one.
pub fn read(library_root: &str, system: &str) -> Vec<Game> {
    let root = palantarr_sdk::local_path(library_root);
    let Ok(list) = palantarr_file_ops::safe_join(&root, &Path::new(system).join(FILE)) else { return vec![] };
    match std::fs::read_to_string(list) {
        Ok(xml) => games(&xml),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => {
            palantarr_sdk::log::warn!(system = system, error = e; "its gamelist can't be read");
            vec![]
        }
    }
}

/// Gamelists by system folder, each read once.
#[derive(Default)]
pub struct Lists(std::collections::BTreeMap<String, Vec<Game>>);

impl Lists {
    /// The gamelist of library file `rel`'s system folder, under `library_root`.
    pub async fn of(&mut self, library_root: &str, rel: &str) -> Result<&[Game], PluginError> {
        let Some(system) = system_of(rel) else { return Ok(&[]) };
        if !self.0.contains_key(system) {
            let (root, of) = (library_root.to_owned(), system.to_owned());
            let games = palantarr_manager::off_runtime(move || read(&root, &of)).await?;
            self.0.insert(system.to_owned(), games);
        }
        Ok(self.0.get(system).map_or(&[], Vec::as_slice))
    }
}

/// What `listed` (its system's gamelist) says of library file `rel`.
pub fn entry<'a>(listed: &'a [Game], rel: &str) -> Option<&'a Game> {
    let (_, rom) = in_system(rel)?;
    listed.iter().find(|g| g.path.eq_ignore_ascii_case(rom))
}

/// The art of the game at library file `rel`: what `listed` (its system's
/// gamelist) names, when it's there, else its own in its system's
/// `images/`. Relative to the library.
pub fn art_of(library_root: &str, rel: &str, listed: &[Game]) -> Option<String> {
    let (system, rom) = in_system(rel)?;
    let root = palantarr_sdk::local_path(library_root);
    let named = entry(listed, rel).and_then(|g| g.art.as_deref()).map(|a| format!("{system}/{a}"));
    if let Some(a) = named.filter(|a| palantarr_file_ops::safe_join(&root, Path::new(a)).is_ok_and(|p| p.is_file())) {
        return Some(a);
    }
    let names = image_names(rom);
    art::in_folder(library_root, &images_of(system), &names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// System folder `system`'s images, relative to the library.
fn images_of(system: &str) -> String {
    format!("{system}/images")
}

/// What ROM `rom`'s art is named there, the first first.
fn image_names(rom: &str) -> Vec<String> {
    let name = rom.rsplit('/').next().unwrap_or(rom);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    IMAGES.iter().map(|n| format!("{stem}-{n}")).collect()
}

/// The box art to fetch for the game at library file `rel`, and the folder
/// it goes in ([`art::fetch`]); none for one out of any system's folder.
pub fn box_art(rel: &str) -> Option<(String, art::Wanted)> {
    let (system, rom) = in_system(rel)?;
    let there = image_names(rom);
    let name = there.first()?.clone();
    Some((images_of(system), art::Wanted { role: ArtworkRole::Cover, name, there }))
}

/// `xml` (none: a new gamelist) with ROM `rom` (from its system folder)
/// added as `about` says, its art `art` (from the system folder); none
/// when it lists that ROM already, or isn't a gamelist to add to.
pub fn added(xml: Option<&str>, rom: &str, about: &Described, art: Option<&str>) -> Option<String> {
    let xml = xml.unwrap_or(EMPTY);
    if games(xml).iter().any(|g| g.path.eq_ignore_ascii_case(rom)) || palantarr_xml::parse(xml).is_err() {
        return None;
    }
    let end = xml.rfind("</gameList>")?;
    let element = |name: &str, value: Option<String>| {
        value.map(|v| format!("\t\t<{name}>{}</{name}>\n", palantarr_xml::escape(&v))).unwrap_or_default()
    };
    let game = [
        element("path", Some(format!("./{rom}"))),
        element("name", Some(about.title.clone())),
        element("desc", about.overview.clone()),
        element("releasedate", about.year.map(|y| format!("{y:04}0101T000000"))),
        element("genre", Some(about.genres.join(", ")).filter(|g| !g.is_empty())),
        element("image", art.map(|a| format!("./{a}"))),
    ]
    .concat();
    Some(format!("{}\t<game>\n{game}\t</game>\n{}", &xml[..end], &xml[end..]))
}

/// Adds the game at library file `rel` to its system folder's gamelist,
/// as `about` says, with its art there: whether it was added (not when the
/// gamelist lists it already, can't be read as one, or the file isn't in
/// a system folder).
pub fn add(library_root: &str, rel: &str, about: &Described) -> Result<bool, PluginError> {
    let Some((system, rom)) = in_system(rel) else { return Ok(false) };
    let root = palantarr_sdk::local_path(library_root);
    let list = palantarr_file_ops::safe_join(&root, &Path::new(system).join(FILE))
        .map_err(|e| PluginError::BadRequest(e.to_string()))?;
    let had = match std::fs::read_to_string(&list) {
        Ok(xml) => Some(xml),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(PluginError::Upstream(format!("{}: {e}", list.display()))),
    };
    let listed = had.as_deref().map(games).unwrap_or_default();
    let art = art_of(library_root, rel, &listed).and_then(|a| a.strip_prefix(&format!("{system}/")).map(str::to_owned));
    let Some(xml) = added(had.as_deref(), rom, about, art.as_deref()) else { return Ok(false) };
    palantarr_file_ops::atomic_write(&list, xml.as_bytes(), true).map_err(|e| PluginError::Upstream(e.to_string()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_added_keeps_everything_there_and_is_added_once() {
        let theirs = "<?xml version=\"1.0\"?>\n<gameList>\n\t<game>\n\t\t<path>./Other.sfc</path>\n\t\t<name>Theirs &amp; Ours</name>\n\t\t<rating>0.8</rating>\n\t</game>\n</gameList>\n";
        let about = Described {
            title: "Chrono Trigger".into(),
            year: Some(1995),
            overview: Some("Time & again".into()),
            genres: vec!["RPG".into()],
            ..Default::default()
        };
        let xml = added(Some(theirs), "Chrono Trigger (1995)/Chrono Trigger.sfc", &about, Some("images/ct-thumb.png"))
            .expect("added");
        assert!(xml.starts_with(&theirs[..theirs.rfind("</gameList>").unwrap()]), "theirs as it was:\n{xml}");
        let listed = games(&xml);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name.as_deref(), Some("Theirs & Ours"));
        assert_eq!(
            listed[1],
            Game {
                path: "Chrono Trigger (1995)/Chrono Trigger.sfc".into(),
                name: Some("Chrono Trigger".into()),
                year: Some(1995),
                art: Some("images/ct-thumb.png".into()),
            }
        );
        assert!(xml.contains("<desc>Time &amp; again</desc>"), "{xml}");
        assert_eq!(added(Some(&xml), "Chrono Trigger (1995)/Chrono Trigger.sfc", &about, None), None, "once");
        assert_eq!(added(Some("<gameList><game>"), "x.sfc", &about, None), None, "not one to add to");
        let new = added(None, "x.sfc", &about, None).expect("a new gamelist");
        assert_eq!(games(&new)[0].path, "x.sfc");
    }
}
