//! The library's files as a scan has them, put together as the games they
//! are ([`crate::sets`]): what each sheet names, whose each file is, and
//! which copy of a game is the one kept.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use palantarr_manager::hash::stamp_of;
use palantarr_manager::{Bytes, Judge, ScanSummary};
use palantarr_sdk::{Release, ReleaseToScore, runtime::PluginError};
use palantarr_titles::sheet;

use crate::gamelist;
use crate::names::stem;
use crate::record::GameFile;
use crate::sets::{self, DATA, DISC, File, Member, Set};
use crate::{GameRecord, GamesConfig, Held, MEDIA_TYPE, PlatformConfig};

/// A file listed in the library, by its path there, and its platform.
pub(crate) type Listed<'a> = (String, Option<&'a PlatformConfig>);

/// A platform's file, read.
#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub bytes: Bytes,
    pub held: Held,
}

/// What each sheet among `files` (`/`-separated, from `root`) names, from
/// `root` too, read on a blocking thread. One that can't be read names
/// nothing.
pub(crate) async fn named(
    root: &Path,
    files: impl Iterator<Item = &str>,
) -> Result<HashMap<String, Vec<String>>, PluginError> {
    let sheets: Vec<String> = files.filter(|f| sheet::rank(f).is_some()).map(str::to_owned).collect();
    if sheets.is_empty() {
        return Ok(HashMap::new());
    }
    let root = root.to_path_buf();
    palantarr_manager::off_runtime(move || {
        let names = |rel: String| {
            let text = start_of(&root.join(&rel))
                .inspect_err(|e| tracing::warn!(file = %rel, error = %e, "sheet not read: what it names isn't known"))
                .unwrap_or_default();
            let folder = rel.rsplit_once('/').map_or(String::new(), |(dir, _)| format!("{dir}/"));
            let names = sheet::named(&rel, &text).into_iter().map(|n| format!("{folder}{n}")).collect();
            (rel, names)
        };
        sheets.into_iter().map(names).collect()
    })
    .await
}

/// The text the sheet at `path` starts with, all of any that's one.
fn start_of(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut text = vec![];
    std::fs::File::open(path)?.take(sheet::SHEET_MAX as u64).read_to_end(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The games the files `listed` in `cfg`'s library are ([`sets::of`]), by
/// their gamelists' names (`lists`), what was `read` of them and the games
/// `kept`.
pub(crate) async fn sets_in(
    cfg: &GamesConfig,
    listed: &[Listed<'_>],
    read: &HashMap<String, Read>,
    kept: &[GameRecord],
    lists: &mut gamelist::Lists,
) -> Result<Vec<Set>, PluginError> {
    let names = named(Path::new(&cfg.library_root), listed.iter().map(|(rel, _)| rel.as_str())).await?;
    // One's own file before another's copy.
    let copies = kept.iter().rev().flat_map(|g| g.files.iter().map(move |f| (f.path.as_str(), g)));
    let own = kept.iter().rev().filter_map(|g| Some((g.file_path.as_deref()?, g)));
    let owners: HashMap<&str, &GameRecord> = copies.chain(own).collect();
    let mut files = Vec::with_capacity(listed.len());
    for (rel, platform) in listed {
        let called = match platform {
            Some(_) => gamelist::entry(lists.of(&cfg.library_root, rel).await?, rel).and_then(|g| g.name.clone()),
            None => None,
        };
        let inside = read.get(rel).and_then(|r| r.held.archive.as_deref()).unwrap_or_default();
        let root = rel.split_once('/').map_or("", |(first, _)| first);
        let mut file = File::at(rel, root, called.as_deref(), inside);
        file.platform = platform.map(|p| p.id.clone());
        if let Some(owner) = owners.get(rel.as_str()) {
            (file.owner, file.year) = (Some(owner.id.clone()), owner.about.year.or(file.year));
        }
        file.names = names.get(rel).cloned().unwrap_or_default();
        files.push(file);
    }
    Ok(sets::of(&files))
}

/// The file whose bytes a copy of a game (`edition`) is known by: its
/// first; of a disc with a sheet, whose text may be any other's, the
/// largest, those of a `size` known.
pub(crate) fn known_by(edition: &[Member], size: impl Fn(&str) -> Option<u64>) -> &str {
    let first = edition[0].0.as_str();
    let of_data = |(path, _): &'_ (String, _)| sheet::rank(path).is_none();
    let data = edition.iter().skip(1).filter(|m| of_data(m) && sheet::rank(first).is_some());
    let sized = data.filter_map(|(path, _)| Some((size(path)?, path.as_str())));
    sized.min_by_key(|(size, path)| (std::cmp::Reverse(*size), *path)).map_or(first, |(_, path)| path)
}

/// What a copy of a game is known by ([`known_by`]), as it was `read`; none
/// when it wasn't.
pub(crate) fn read_of<'a>(edition: &[Member], read: &'a HashMap<String, Read>) -> Option<&'a Read> {
    let size = |path: &str| read.get(path)?.bytes.stamp.map(|(size, _)| size);
    read.get(known_by(edition, size))
}

/// Which copy of each of `sets` is its game's file: the one a person
/// picked; else the one the profile of the game `kept` scores the most, of
/// equals the likeliest ([`Set::editions`]'s order), the one held where no
/// other's likelier. While the quality
/// plugin can't say, the one held: a failure of the scan.
pub(crate) async fn choose(sets: &[Set], kept: &[GameRecord], summary: &mut ScanSummary) -> Vec<usize> {
    let mut chosen = vec![0; sets.len()];
    // The copy that's its game's file, of each set that has one.
    let mut held: BTreeMap<usize, usize> = BTreeMap::new();
    let mut asked: BTreeMap<Option<&str>, Vec<(usize, usize)>> = BTreeMap::new();
    for (i, set) in sets.iter().enumerate().filter(|(_, s)| s.editions.len() > 1) {
        let at = |g: &GameRecord| {
            let file = g.file_path.as_deref()?;
            set.editions.iter().position(|e| e.iter().any(|(path, _)| path == file))
        };
        let holder = kept.iter().find_map(|g| Some((g, at(g)?)));
        chosen[i] = holder.map_or(0, |(_, held)| held);
        held.extend(holder.map(|(_, at)| (i, at)));
        if !holder.is_some_and(|(g, _)| g.grabs.picked) {
            let profile = holder.map(|(g, _)| g.quality_profile.as_str()).filter(|p| !p.is_empty());
            asked.entry(profile).or_default().extend((0..set.editions.len()).map(|e| (i, e)));
        }
    }
    let judge = Judge::new(MEDIA_TYPE);
    for (profile, copies) in asked {
        let release = |(set, copy): &(usize, usize)| ReleaseToScore {
            release: Release {
                title: stem(Path::new(&sets[*set].editions[*copy][0].0)).to_owned(),
                ..Default::default()
            },
            ..Default::default()
        };
        let scores = match judge.score(profile, None, None, copies.iter().map(release).collect()).await {
            Ok(answer) => answer.scores,
            Err(e) => {
                summary.failures.push(format!("choosing among the copies of {} game(s): {e}", sets_of(&copies)));
                continue;
            }
        };
        let scored: BTreeMap<_, _> = copies.iter().zip(&scores).map(|(c, s)| (*c, (s.accepted, s.score))).collect();
        let mut best: BTreeMap<usize, ((bool, i32), usize)> = BTreeMap::new();
        for ((set, copy), s) in copies.into_iter().zip(&scores) {
            let score = (s.accepted, s.score);
            if best.get(&set).is_none_or(|(most, _)| score > *most) {
                best.insert(set, (score, copy));
            }
        }
        for (set, (most, copy)) in best {
            let held = held.get(&set).filter(|h| scored.get(&(set, **h)) == Some(&most));
            chosen[set] = held.filter(|h| sets[set].as_likely(**h, copy)).map_or(copy, |h| *h);
        }
    }
    chosen
}

/// How many sets `copies` are of.
fn sets_of(copies: &[(usize, usize)]) -> usize {
    copies.iter().map(|(set, _)| set).collect::<std::collections::BTreeSet<_>>().len()
}

/// `members` (from the library at `root`) as a game's record keeps them,
/// each with its size as it was `read`, else as it's there now.
pub(crate) async fn files_of(root: &Path, members: Vec<Member>, read: &HashMap<String, Read>) -> Vec<GameFile> {
    let mut files = Vec::with_capacity(members.len());
    for (path, kind) in members {
        let stamp = match read.get(&path) {
            Some(r) => r.bytes.stamp,
            None => stamp_of(&root.join(&path)).await,
        };
        files.push(GameFile { path, kind: kind.unwrap_or(DATA).to_owned(), size_bytes: stamp.map(|(size, _)| size) });
    }
    files
}

/// Whether a file of `kind` is one its game's own can't do without.
pub(crate) fn is_part(kind: &str) -> bool {
    [DATA, DISC].contains(&kind)
}
