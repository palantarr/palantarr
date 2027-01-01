//! A title's extras, as libraries of videos keep them: in a folder named
//! for them (`Extras`, `Behind the Scenes`) below the title's own, or beside
//! it with a suffix (`-trailer`). By name alone a title may be called any of
//! those, so a video is an extra only where the title it's of is there too.

use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;

use serde::{Deserialize, Serialize};

use crate::{
    disc,
    episode::{self, EpisodeMatch},
    film, ids, is_library_folder, key, same_title,
};

/// What an extra is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraKind {
    Trailer,
    Featurette,
    BehindTheScenes,
    DeletedScene,
    Interview,
    Scene,
    Short,
    Sample,
    Other,
}

impl ExtraKind {
    const ALL: [Self; 9] = [
        Self::Trailer,
        Self::Featurette,
        Self::BehindTheScenes,
        Self::DeletedScene,
        Self::Interview,
        Self::Scene,
        Self::Short,
        Self::Sample,
        Self::Other,
    ];

    /// It, in words.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trailer => "trailer",
            Self::Featurette => "featurette",
            Self::BehindTheScenes => "behind the scenes",
            Self::DeletedScene => "deleted scene",
            Self::Interview => "interview",
            Self::Scene => "scene",
            Self::Short => "short",
            Self::Sample => "sample",
            Self::Other => "extra",
        }
    }

    /// Whether `word` is one of them ([`Self::as_str`]).
    pub fn is_one(word: &str) -> bool {
        Self::ALL.iter().any(|kind| kind.as_str() == word)
    }
}

/// An extra among a library's videos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extra {
    pub kind: ExtraKind,
    /// The videos it comes with: each copy of its title, or an episode of
    /// its series.
    pub of: Vec<String>,
}

/// What extras are called, run together and in the singular, and whether
/// that's a name no title is taken to have ([`says_nothing`]).
const NAMES: &[(&str, ExtraKind, bool)] = &[
    ("trailer", ExtraKind::Trailer, false),
    ("teaser", ExtraKind::Trailer, false),
    ("featurette", ExtraKind::Featurette, true),
    ("behindthescenes", ExtraKind::BehindTheScenes, false),
    ("deleted", ExtraKind::DeletedScene, false),
    ("deletedscene", ExtraKind::DeletedScene, false),
    ("interview", ExtraKind::Interview, false),
    ("scene", ExtraKind::Scene, false),
    ("clip", ExtraKind::Scene, false),
    ("short", ExtraKind::Short, false),
    ("sample", ExtraKind::Sample, true),
    ("extra", ExtraKind::Other, true),
    ("bonus", ExtraKind::Other, true),
    ("other", ExtraKind::Other, false),
];

fn named(name: &str) -> Option<&'static (&'static str, ExtraKind, bool)> {
    let name = key(name);
    NAMES.iter().find(|(word, ..)| name.strip_prefix(word).is_some_and(|rest| matches!(rest, "" | "s")))
}

/// The kind of extras a folder called `name` holds, if it's called so.
fn folder_of(name: &str) -> Option<ExtraKind> {
    named(name).map(|(_, kind, _)| *kind)
}

/// Whether `name`, a file's or a folder's, is extras' and says no title.
pub(crate) fn says_nothing(name: &str) -> bool {
    named(name).is_some_and(|(.., nameless)| *nameless)
}

/// Those of `files`, a library's videos (or a part of them) relative to it
/// and `/`-separated, that are extras of others of them. What may be a title
/// is one: a folder of extras has to be in the folder of a title that's
/// there, a suffix on the name of one, and an episode of season 0 is an
/// episode.
pub fn extras(files: &[String]) -> BTreeMap<String, Extra> {
    let mut library = Library::of(files);
    let found = files.iter().filter_map(|file| Some((file.clone(), library.extra(file)?)));
    found.collect()
}

/// What extra the video at `path`, relative to what holds it, is called,
/// whatever's beside it: for where all there is is of one title, as in a
/// download.
pub fn reads_as_extra(path: &str) -> Option<ExtraKind> {
    let video = Video::at(path);
    let in_theirs = extras_folder(&video.folders()).map(|(_, kind)| kind).filter(|kind| !video.is_special(*kind));
    in_theirs.or_else(|| Some(suffixed(&video.stem)?.1))
}

/// A video of a library: a file, or a disc's folder.
struct Video<'a> {
    path: &'a str,
    /// The folder it's in; its own, for a disc's.
    folder: &'a str,
    stem: String,
}

impl<'a> Video<'a> {
    fn at(path: &'a str) -> Self {
        let named = disc::named(path);
        let (folder, name) = named.rsplit_once('/').unwrap_or(("", named));
        if named != path {
            return Self { path, folder: named, stem: name.to_owned() };
        }
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Self { path, folder, stem: stem.to_owned() }
    }

    fn folders(&self) -> Vec<&'a str> {
        self.folder.split('/').filter(|f| !f.is_empty()).collect()
    }

    /// Whether it's an episode of season 0 where extras of `kind` are kept:
    /// those are kept with them, but for trailers and samples of them.
    fn is_special(&self, kind: ExtraKind) -> bool {
        !matches!(kind, ExtraKind::Trailer | ExtraKind::Sample)
            && matches!(episode::parse(&self.stem).episode_match, Some(EpisodeMatch::Standard { season: 0, .. }))
    }

    /// Whether it's called what its folder is, whatever that is.
    fn is_its_folders(&self) -> bool {
        let folder = last(self.folder);
        let stem = key(&self.stem);
        !stem.is_empty() && (stem == key(folder) || stem == key(&film::parse(folder).title))
    }

    /// Whether it's a title by its name: not called an extra, or called what
    /// its folder is.
    fn is_title(&self) -> bool {
        suffixed(&self.stem).is_none() || self.is_its_folders()
    }
}

/// A library's videos, by the folders they're in.
struct Library<'a> {
    folders: BTreeMap<&'a str, Vec<Video<'a>>>,
    /// What each folder looked at is the title of ([`Self::title_in`]).
    titles: HashMap<String, Vec<String>>,
}

impl<'a> Library<'a> {
    fn of(files: &'a [String]) -> Self {
        let mut folders: BTreeMap<&str, Vec<Video>> = BTreeMap::new();
        for file in files {
            let video = Video::at(file);
            folders.entry(video.folder).or_default().push(video);
        }
        Self { folders, titles: HashMap::new() }
    }

    fn extra(&mut self, file: &str) -> Option<Extra> {
        let video = Video::at(file);
        let folders = video.folders();
        if let Some((at, kind)) = extras_folder(&folders) {
            if video.is_special(kind) {
                return None;
            }
            return self.of_folder(&folders[..title_folder(&folders, at - 1)?], kind);
        }
        if video.is_title() {
            return None;
        }
        let (of, kind) = suffixed(&video.stem)?;
        let its = |v: &&Video| v.path != file && v.is_title() && !of.is_empty() && key(&v.stem) == key(of);
        let of_file: Vec<String> =
            self.folders.get(video.folder)?.iter().filter(its).map(|v| v.path.to_owned()).collect();
        if !of_file.is_empty() {
            return Some(Extra { kind, of: of_file });
        }
        let folder = &folders[..title_folder(&folders, folders.len().checked_sub(1)?)?];
        let titled = of.is_empty() || same_title(&film::parse(of).title, &film::parse(last(video.folder)).title);
        if titled { self.of_folder(folder, kind) } else { None }
    }

    fn of_folder(&mut self, folder: &[&str], kind: ExtraKind) -> Option<Extra> {
        let folder = folder.join("/");
        if !self.titles.contains_key(&folder) {
            let title = self.title_in(&folder);
            self.titles.insert(folder.clone(), title);
        }
        let of = self.titles[&folder].clone();
        (!of.is_empty()).then_some(Extra { kind, of })
    }

    /// The videos that make `folder` a title's own: those in it called what
    /// it is, an episode of it, or the one there is where its name has a
    /// year or a catalogue's id. None where it may hold several titles.
    fn title_in(&self, folder: &str) -> Vec<String> {
        let name = last(folder);
        if is_library_folder(name) {
            return vec![];
        }
        let titles: Vec<&Video> = self.folders.get(folder).into_iter().flatten().filter(|v| v.is_title()).collect();
        let title = film::parse(name).title;
        let copy = |v: &&&Video| v.is_its_folders() || same_title(&film::parse(&v.stem).title, &title);
        let copies: Vec<String> = titles.iter().filter(copy).map(|v| v.path.to_owned()).collect();
        if !copies.is_empty() {
            return copies;
        }
        if let Some(episode) = titles.iter().find(|v| is_episode_of(&v.stem, name)).or(self.in_season(folder).as_ref())
        {
            return vec![episode.path.to_owned()];
        }
        match titles[..] {
            [one] if film::parse(name).year.is_some() || !ids::extract(name).0.is_empty() => vec![one.path.to_owned()],
            _ => vec![],
        }
    }

    /// The first video in a season's folder in `folder`.
    fn in_season(&self, folder: &str) -> Option<&Video<'a>> {
        let below = format!("{folder}/");
        let below = self
            .folders
            .range::<str, _>((Bound::Included(below.as_str()), Bound::Unbounded))
            .take_while(|(f, _)| f.starts_with(&below));
        let seasons = below.filter(|(f, _)| {
            let within = &f[folder.len() + 1..];
            !within.contains('/') && episode::season_folder(within).is_some()
        });
        seasons.flat_map(|(_, videos)| videos).find(|v| v.is_title())
    }
}

/// The last part of `path`.
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether a video called `stem` is an episode of the series the folder
/// `series` is of, or of the one it's in.
fn is_episode_of(stem: &str, series: &str) -> bool {
    let of = episode::parse(stem);
    matches!(of.episode_match, Some(EpisodeMatch::Standard { .. } | EpisodeMatch::Daily { .. }))
        && (of.series_title.is_empty() || same_title(&of.series_title, &episode::parse_series_folder(series).title))
}

/// The innermost of `folders` that's called what extras are, and their
/// kind: never the first, which has no title above it.
fn extras_folder(folders: &[&str]) -> Option<(usize, ExtraKind)> {
    let called = folders.iter().enumerate().skip(1).rev();
    called.into_iter().find_map(|(at, name)| Some((at, folder_of(name)?)))
}

/// How many of `folders` lead to the title's own, that at `at` or the one
/// above its seasons and extras.
fn title_folder(folders: &[&str], at: usize) -> Option<usize> {
    let above =
        |at: &usize| *at > 0 && (folder_of(folders[*at]).is_some() || episode::season_folder(folders[*at]).is_some());
    std::iter::successors(Some(at), |at| above(at).then(|| at - 1)).last().map(|at| at + 1)
}

/// What a video called `stem` is an extra of, by a suffix, and its kind:
/// after a dash, or, for a trailer and a sample, any separator, or alone. A
/// sample may be said first, before a dash. A number may follow the word.
fn suffixed(stem: &str) -> Option<(&str, ExtraKind)> {
    let unnumbered = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    let loose = |kind: &ExtraKind| matches!(kind, ExtraKind::Trailer | ExtraKind::Sample);
    let dashed = unnumbered.rsplit_once('-').and_then(|(of, word)| Some((of.trim_end(), folder_of(word)?)));
    dashed
        .or_else(|| {
            let (of, word) = unnumbered.rsplit_once(['.', '_', ' ']).unwrap_or(("", unnumbered));
            Some((of, folder_of(word).filter(loose)?))
        })
        .or_else(|| {
            let (word, of) = stem.split_once('-')?;
            Some((of.trim_start(), folder_of(word).filter(|kind| *kind == ExtraKind::Sample)?))
        })
}
