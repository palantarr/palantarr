//! What a game's names say: a release's or a file's title and year, its
//! platform's folder, the ROMs an archive holds.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use palantarr_sdk::runtime::PluginError;
use palantarr_titles::platform::{self, FOLDER_ONLY, PLATFORMS};

use crate::{GameRecord, GamesConfig, PlatformConfig};

/// What a game's release may come as besides its platform's own files.
const PACKED: &[&str] = &["rar", "pkg"];

/// Whether extension `ext` (lower case, no dot) is one a game's file has,
/// wherever it is.
fn a_games(ext: &str) -> bool {
    PACKED.contains(&ext) || (!FOLDER_ONLY.contains(&ext) && PLATFORMS.iter().any(|p| p.keeps(ext)))
}

/// Whether a release or download `name` is the game `about` says: by any
/// of its names, in whichever region, and its year where both give one.
pub(crate) fn names_game(name: &str, about: &palantarr_manager::Described) -> bool {
    let (got, got_year) = release_game_title(name);
    !matches!((about.year, got_year), (Some(a), Some(b)) if a != b) && about.names().any(|title| same_game(title, &got))
}

/// Whether `path` is a game's file, by its extension.
pub(crate) fn is_game_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| a_games(&e.to_ascii_lowercase()))
}

/// The id of the platform whose ROM the file at `path` is by its header
/// ([`platform::headed`]): one whose extension says so only in its
/// platform's folder. Reads the file.
pub(crate) fn headed(path: &Path) -> std::io::Result<Option<&'static str>> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !platform::has_header(&ext) {
        return Ok(None);
    }
    let mut start = vec![];
    std::fs::File::open(path)?.take(platform::HEADER as u64).read_to_end(&mut start)?;
    Ok(platform::headed(&ext, &start))
}

/// Files by what their headers say.
#[derive(Default)]
pub(crate) struct Headed {
    /// Those that are ROMs, each with its platform's id.
    pub roms: HashMap<PathBuf, &'static str>,
    /// Those that can't be read, and why: any may be a game's.
    pub unread: Vec<String>,
}

/// What the headers of `files` say ([`headed`]), read on a blocking thread.
pub(crate) async fn all_headed(files: &[PathBuf]) -> Result<Headed, PluginError> {
    let files = files.to_vec();
    palantarr_manager::off_runtime(move || {
        let mut all = Headed::default();
        for file in files {
            match headed(&file) {
                Ok(Some(on)) => drop(all.roms.insert(file, on)),
                Ok(None) => {}
                Err(e) => all.unread.push(format!("{}: {e}", file.display())),
            }
        }
        all
    })
    .await
}

/// The game a release names, and its year where it gives one: scene names
/// (`Hades.II.v0.92131-GOG`) and No-Intro ones (`Legend of Zelda, The - A
/// Link to the Past (USA).sfc`) alike. What follows the title (a version,
/// store, language or repack tag) isn't part of it.
pub(crate) fn release_game_title(name: &str) -> (String, Option<i32>) {
    let mut s = name.trim();
    if let Some((stem, ext)) = s.rsplit_once('.')
        && let ext = ext.to_ascii_lowercase()
        && (a_games(&ext) || FOLDER_ONLY.contains(&ext.as_str()))
    {
        s = stem;
    }
    // A scene group: `-GROUP` at the end, not a spaced ` - ` subtitle.
    let mut s = without_tags(s);
    if let Some((head, group)) = s.rsplit_once('-')
        && !head.ends_with(' ')
        && !group.is_empty()
        && !group.contains([' ', '.'])
    {
        s = head.to_owned();
    }
    let s = article_first(s.replace(['.', '_'], " "));

    let mut words = vec![];
    let mut year = None;
    for word in s.split_whitespace() {
        let lower = word.to_ascii_lowercase();
        let is_year =
            !words.is_empty() && word.len() == 4 && word.parse::<i32>().is_ok_and(|y| (1970..2100).contains(&y));
        let is_tag = lower.strip_prefix('v').is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
            || lower.starts_with("build")
            || lower.starts_with("multi")
            || ["update", "repack", "proper", "gog", "steam", "iso"].contains(&lower.as_str());
        if is_year {
            year = word.parse().ok();
            break;
        }
        if is_tag {
            break;
        }
        words.push(word);
    }
    (words.join(" "), year)
}

/// `name` without its bracketed tags: regions, languages, dump flags.
pub(crate) fn without_tags(name: &str) -> String {
    let mut plain = String::with_capacity(name.len());
    let mut depth = 0usize;
    for c in name.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    plain.trim().to_owned()
}

/// `title` with the leading article No-Intro moves ("Legend of Zelda, The
/// - ...") back first.
fn article_first(title: String) -> String {
    let moved = ["The", "A", "An"].iter().find_map(|a| {
        let (head, tail) = title.split_once(&format!(", {a}"))?;
        (tail.is_empty() || tail.starts_with(' ')).then(|| format!("{a} {head}{tail}"))
    });
    moved.unwrap_or(title)
}

/// Whether `ours`, a title as it's kept (its region in it, or not), is the
/// game `title` names, in whichever region.
pub(crate) fn same_game(ours: &str, title: &str) -> bool {
    let plain = |t: &str| article_first(without_tags(t));
    palantarr_titles::same_title(ours, title) || palantarr_titles::same_title(&plain(ours), &plain(title))
}

/// The one of `kept` whose title is all of `name` (a file's), its region
/// too.
pub(crate) fn wholly_named<'a>(kept: &'a [GameRecord], name: &str) -> Option<&'a GameRecord> {
    let stem = stem(Path::new(name));
    let tagged = stem != without_tags(stem);
    kept.iter().find(|g| tagged && g.about.title.trim().eq_ignore_ascii_case(stem))
}

/// A platform's name as an id (`Game Boy Advance`: `game-boy-advance`).
pub(crate) fn normalize_platform_id(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let slug: String = lower.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    slug.trim_matches('-').to_owned()
}

pub(crate) fn match_platform_for_rel<'a>(cfg: &'a GamesConfig, rel: &Path) -> Option<&'a PlatformConfig> {
    let first_seg = rel.components().next()?.as_os_str().to_str()?;
    let platform = cfg.own.platform_for_folder(first_seg)?;
    let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // A text file, whatever the platform.
    if stem(rel).eq_ignore_ascii_case("readme") {
        return None;
    }
    let allowed = platform.extension_list();
    if !allowed.is_empty() && !allowed.iter().any(|a| a == &ext) {
        return None;
    }
    Some(platform)
}

pub(crate) fn file_stem_title(path: &Path, _ext: &str) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Game")
        .to_owned()
}

/// The title a game's file names: its own name's, or when that says
/// nothing, the first ROM's inside it (an archive's) or the nearest folder's
/// below its platform's `root`; failing those, its name as it is.
pub(crate) fn title_from_path(path: &Path, root: &Path, inside: &[palantarr_probe::Entry]) -> String {
    use palantarr_manager::{Named, path};
    let named = |title: &str| Named { title: title.to_owned(), ..Default::default() };
    let above = [roms_inside(inside, is_game_file), path::above(path, &[root.to_path_buf()])].concat();
    path::titled(named(stem(path)), &above, |name| Some(named(name)))
        .map_or_else(|| file_stem_title(path, ""), |(n, _)| n.title)
}

/// The ROMs among an archive's entries `inside`, as `is_rom` says, by
/// their names without extension: names of what it holds, each `up` 0.
pub(crate) fn roms_inside(
    inside: &[palantarr_probe::Entry],
    is_rom: impl Fn(&Path) -> bool,
) -> Vec<palantarr_manager::path::Above> {
    let roms = inside.iter().map(|e| Path::new(&e.name)).filter(|p| is_rom(p));
    roms.map(|p| palantarr_manager::path::Above { name: stem(p).to_owned(), up: 0 }).collect()
}

/// `path`'s file name without its extension, trimmed.
pub(crate) fn stem(path: &Path) -> &str {
    path.file_stem().and_then(|s| s.to_str()).map(str::trim).unwrap_or_default()
}
