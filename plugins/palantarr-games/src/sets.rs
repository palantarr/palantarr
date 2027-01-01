//! Which files are one game: a disc's sheet with what it names, the discs
//! of a set, the updates and add-ons of a game, and its copies.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use palantarr_probe::Entry;
use palantarr_titles::sheet;

use crate::names::{title_from_path, without_tags};
use crate::record::{file_kind, version};

/// A file a disc's sheet names.
pub const DATA: &str = "data";
/// A disc of several, or a playlist's.
pub const DISC: &str = "disc";
/// Another copy of the game, and what goes with that.
pub const COPY: &str = palantarr_sdk::file_kind::COPY;

/// What goes with the file of its name, though no sheet names it: a disc's
/// subchannels.
const BESIDE: [&str; 2] = ["sub", "sbi"];

/// What a folder holds beside games, by its name.
const FOLDERS: [(&str, &str); 4] = [("update", "update"), ("updates", "update"), ("dlc", "dlc"), ("dlcs", "dlc")];

/// A file, as it's put with others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// `/`-separated, from the folder they're all in.
    pub path: String,
    /// Its platform; none, it isn't a game by itself.
    pub platform: Option<String>,
    /// The game kept that has it.
    pub owner: Option<String>,
    /// The year of the game it is: its owner's, else as its path says.
    pub year: Option<i32>,
    /// The files it names, being a sheet, by their `path`s.
    pub names: Vec<String>,
    /// The game's title: what it's `called`, else as its path says, without
    /// which disc it is.
    title: String,
    /// Its title as its path says.
    raw: String,
    disc: Option<u32>,
}

impl File {
    /// The file at `path`, in `root` (a platform's folder, which names no
    /// game), a gamelist's name for it `called`, an archive's entries
    /// `inside`.
    pub fn at(path: &str, root: &str, called: Option<&str>, inside: &[Entry]) -> Self {
        let (numberless, disc) = without_disc(path);
        let raw = title_from_path(Path::new(&numberless), Path::new(root), inside);
        let title = called.map_or_else(|| raw.clone(), title_without_disc);
        Self { path: path.to_owned(), year: year_of(path), title, raw, disc, ..Default::default() }
    }

    fn ext(&self) -> String {
        self.path.rsplit_once('.').map_or_else(String::new, |(_, e)| e.to_ascii_lowercase())
    }

    fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(dir, _)| dir)
    }
}

/// A file of a game, and what it is beside its first: [`DATA`], [`DISC`],
/// [`COPY`], or as [`file_kind`] says.
pub type Member = (String, Option<&'static str>);

/// A game's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub platform: String,
    pub title: String,
    /// Each copy of it, whole: its first file what opens it. The likeliest
    /// first.
    pub editions: Vec<Vec<Member>>,
    /// What's added to it, whichever copy is kept.
    pub extras: Vec<Member>,
}

impl Set {
    /// Whether nothing its files' names say makes one of its editions, `a`
    /// or `b`, the likelier wanted.
    pub fn as_likely(&self, a: usize, b: usize) -> bool {
        let of = |n: usize| likeliness(&self.editions[n][0].0);
        of(a) == of(b)
    }

    /// Its files but the first of `kept`, one of its editions: that one's,
    /// what's added, and the other editions'.
    pub fn beside(&self, kept: usize) -> Vec<Member> {
        let others = self.editions.iter().enumerate().filter(|(i, _)| *i != kept).flat_map(|(_, files)| files);
        let copies = others.map(|(path, _)| (path.clone(), Some(COPY)));
        let own = self.editions.get(kept).into_iter().flat_map(|files| files.iter().skip(1));
        own.chain(&self.extras).cloned().chain(copies).collect()
    }

    /// Every file of its.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.editions.iter().flatten().chain(&self.extras).map(|(path, _)| path.as_str())
    }
}

/// The games `files` are, in their paths' order.
pub fn of(files: &[File]) -> Vec<Set> {
    let parents = claims(files);
    let mut under: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, parent) in parents.iter().enumerate() {
        if let Some(p) = parent {
            under.entry(*p).or_default().push(i);
        }
    }
    let (mut games, mut extras) = (vec![], vec![]);
    for i in (0..files.len()).filter(|i| parents[*i].is_none()) {
        let mut whole = Whole { main: i, platform: String::new(), members: vec![(files[i].path.clone(), None)] };
        gather(files, &under, i, &mut whole.members);
        let of = |(path, _): &Member| files.iter().find(|f| f.path == *path)?.platform.clone();
        let Some(platform) = whole.members.iter().find_map(of) else { continue };
        whole.platform = platform;
        match added(&files[i], files) {
            Some(kind) => extras.push((whole, kind)),
            None => games.push(whole),
        }
    }
    let mut sets = sets_of(files, joined(files, editions(files, games)));
    for (whole, kind) in extras {
        match base(files, &sets, &whole) {
            Some(at) => {
                let first = (files[whole.main].path.clone(), Some(kind));
                sets[at].extras.extend(std::iter::once(first).chain(whole.members.into_iter().skip(1)));
            }
            None => sets.push(alone(files, whole)),
        }
    }
    sets.sort_by(|a, b| a.editions[0][0].0.cmp(&b.editions[0][0].0));
    sets
}

/// A file no other names, and all it does.
struct Whole {
    main: usize,
    platform: String,
    members: Vec<Member>,
}

/// One copy of a game: its discs, by number.
struct Edition {
    discs: BTreeMap<u32, Whole>,
}

/// Copies, the game kept that has a file of one, and the year they're of.
type Owned = (Option<String>, Option<i32>, Vec<Edition>);

impl Edition {
    fn first(&self) -> Option<&Whole> {
        self.discs.values().next()
    }

    fn members(self) -> Vec<Member> {
        let mut all = vec![];
        for (n, whole) in self.discs.into_values().enumerate() {
            let mut members = whole.members;
            members[0].1 = (n > 0).then_some(DISC);
            all.append(&mut members);
        }
        all
    }
}

/// Which of `files` each belongs to: the sheet naming it, a playlist first;
/// the file of its own name, for what names none that's there.
fn claims(files: &[File]) -> Vec<Option<usize>> {
    let at: HashMap<String, usize> = files.iter().enumerate().map(|(i, f)| (f.path.to_lowercase(), i)).collect();
    let mut parents: Vec<Option<usize>> = vec![None; files.len()];
    let mut sheets: Vec<usize> = (0..files.len()).filter(|i| sheet::rank(&files[*i].path).is_some()).collect();
    sheets.sort_by_key(|i| (sheet::rank(&files[*i].path), &files[*i].path));
    let top = |parents: &[Option<usize>], mut i: usize| {
        while let Some(p) = parents[i] {
            i = p;
        }
        i
    };
    let mut broken = vec![];
    for s in sheets {
        let named: Vec<usize> = files[s].names.iter().filter_map(|n| at.get(&n.to_lowercase()).copied()).collect();
        let Some(first) = named.first() else {
            broken.push(s);
            continue;
        };
        let free: Vec<usize> =
            named.iter().copied().filter(|f| parents[*f].is_none() && top(&parents, s) != *f).collect();
        // Another way to open a disc that has its sheet.
        if parents[*first].is_some() && parents[s].is_none() && top(&parents, *first) != s {
            parents[s] = Some(top(&parents, *first));
        }
        for f in free {
            parents[f] = Some(s);
        }
    }
    let beside = (0..files.len()).filter(|i| BESIDE.contains(&files[*i].ext().as_str()));
    for i in broken.into_iter().chain(beside).collect::<Vec<_>>() {
        let stem = |f: &File| f.path.rsplit_once('.').map(|(stem, _)| stem.to_lowercase());
        let its = |j: &usize| {
            let j = &files[*j];
            stem(j) == stem(&files[i]) && !BESIDE.contains(&j.ext().as_str()) && j.platform.is_some()
        };
        if parents[i].is_none()
            && let Some(j) = (0..files.len()).filter(|j| *j != i).find(its)
            && top(&parents, j) != i
        {
            parents[i] = Some(top(&parents, j));
        }
    }
    parents
}

/// Adds to `members` what's `under` the file `i`, and under those.
fn gather(files: &[File], under: &BTreeMap<usize, Vec<usize>>, i: usize, members: &mut Vec<Member>) {
    let kind = if sheet::rank(&files[i].path) == Some(0) { DISC } else { DATA };
    let mut its = under.get(&i).cloned().unwrap_or_default();
    // As its sheet lists them; what only goes with it, last.
    let listed = |j: &usize| files[i].names.iter().position(|n| n.eq_ignore_ascii_case(&files[*j].path));
    its.sort_by_key(|j| (listed(j).unwrap_or(usize::MAX), *j));
    for j in its {
        members.push((files[j].path.clone(), Some(if listed(&j).is_some() { kind } else { DATA })));
        gather(files, under, j, members);
    }
}

/// What `file` adds to a game, if it's none itself: as its name or its
/// folder's says, or being a later version of one of `files`.
fn added(file: &File, files: &[File]) -> Option<&'static str> {
    let of_another = |v: u64| {
        let of = |f: &&File| f.platform == file.platform && f.path != file.path && words(&f.raw) == words(&file.raw);
        v > 0
            && files.iter().filter(of).any(|f| version(&f.path).is_none_or(|v| v == 0) && file_kind(&f.path).is_none())
    };
    said_added(&file.path).or_else(|| version(&file.path).filter(|v| of_another(*v)).map(|_| "update"))
}

/// [`added`], by the name and folder of the file at `path` alone.
pub(crate) fn said_added(path: &str) -> Option<&'static str> {
    let folder = folder_of(path).rsplit('/').next().unwrap_or_default();
    let by_folder = || FOLDERS.iter().find(|(name, _)| folder.eq_ignore_ascii_case(name)).map(|(_, kind)| *kind);
    file_kind(path).or_else(by_folder)
}

/// What the file at `path` adds to a game whose file is `to`, if it's none
/// itself.
pub fn adds(path: &str, to: &str) -> Option<&'static str> {
    let later = || version(path).is_some_and(|v| v > version(to).unwrap_or(0));
    said_added(path).or_else(|| later().then_some("update")).filter(|_| said_added(to).is_none())
}

/// What a file adds, and to which games.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adds {
    pub kind: &'static str,
    /// By their places among those asked about.
    pub to: Vec<usize>,
    /// Whether its title is all of theirs: one that only starts with it may
    /// be another game's (a sequel's).
    pub whole: bool,
}

/// What the file at `path` adds to those of `games` (each its title and its
/// file) it's for: those whose title starts its own, the longest, then those
/// sharing the most of its tags. None when it's no game's of these.
pub fn adds_to(path: &str, games: &[(&str, &str)]) -> Option<Adds> {
    let raw = |path: &str| File::at(path, "", None, &[]).raw;
    let (own, its_tags) = (words(&raw(path)), tags(path));
    let mut best: Option<((usize, usize), Adds)> = None;
    for (i, (title, file)) in games.iter().enumerate() {
        let Some(kind) = adds(path, file) else { continue };
        let Some(len) = starts(&own, &[words(&raw(file)), words(title)]) else { continue };
        let theirs = tags(&format!("{title} {file}"));
        let rank = (len, its_tags.iter().filter(|t| theirs.contains(t)).count());
        match &mut best {
            Some((had, adds)) if *had == rank => adds.to.push(i),
            Some((had, _)) if *had > rank => {}
            _ => best = Some((rank, Adds { kind, to: vec![i], whole: len == own.len() })),
        }
    }
    best.map(|(_, adds)| adds)
}

/// How many words the longest of `titles` that starts `own` has.
fn starts(own: &[String], titles: &[Vec<String>; 2]) -> Option<usize> {
    titles.iter().filter(|w| !w.is_empty() && own.starts_with(w)).map(Vec::len).max()
}

/// Each copy of each of `games`: those of one name but for their numbers
/// one copy's discs, those of one number copies.
fn editions(files: &[File], games: Vec<Whole>) -> Vec<Edition> {
    let mut named: BTreeMap<_, BTreeMap<u32, Vec<Whole>>> = BTreeMap::new();
    for whole in games {
        let f = &files[whole.main];
        let key = (whole.platform.clone(), f.raw.to_lowercase(), f.title.to_lowercase(), f.ext());
        named.entry(key).or_default().entry(f.disc.unwrap_or(1)).or_default().push(whole);
    }
    let mut out = vec![];
    for discs in named.into_values() {
        let mut copies: Vec<Edition> = vec![];
        for (n, wholes) in discs {
            for (i, whole) in wholes.into_iter().enumerate() {
                if copies.len() <= i {
                    copies.push(Edition { discs: BTreeMap::new() });
                }
                copies[i].discs.insert(n, whole);
            }
        }
        out.append(&mut copies);
    }
    out
}

/// `editions`, one without its first disc put with the copy that lacks
/// what it has: of its title, sharing the most of its tags (a disc may be
/// tagged with a revision of its own).
fn joined(files: &[File], editions: Vec<Edition>) -> Vec<Edition> {
    let starts = |e: &Edition| e.discs.contains_key(&1);
    let (mut whole, rest): (Vec<_>, Vec<_>) = editions.into_iter().partition(starts);
    for part in rest {
        let file = part.first().map(|w| (&files[w.main], w.platform.clone()));
        let fits = |e: &Edition| {
            let ((file, platform), first) = (file.as_ref()?, e.first()?);
            let theirs = &files[first.main];
            let its = first.platform == *platform
                && words(&theirs.raw) == words(&file.raw)
                && !part.discs.keys().any(|n| e.discs.contains_key(n))
                && theirs.disc.is_some();
            let tags = tags(&theirs.raw);
            its.then(|| crate::sets::tags(&file.raw).iter().filter(|t| tags.contains(t)).count())
        };
        let shared: Vec<(usize, usize)> = whole.iter().enumerate().filter_map(|(i, e)| Some((fits(e)?, i))).collect();
        let most = shared.iter().map(|(n, _)| *n).max();
        let best: Vec<usize> = shared.iter().filter(|(n, _)| Some(*n) == most).map(|(_, i)| *i).collect();
        match best.as_slice() {
            [one] => whole[*one].discs.extend(part.discs),
            _ => whole.push(part),
        }
    }
    whole
}

/// Which of `sets` a copy of their title, `owner`'s and of `year`, is of:
/// its owner's; else, where not both are owned, one of its year, or one
/// where either says none.
fn one_of(sets: &[Owned], owner: Option<&str>, year: Option<i32>) -> Option<usize> {
    let free = |o: &Option<String>| owner.is_none() || o.is_none();
    let own = sets.iter().position(|(o, ..)| owner.is_some() && o.as_deref() == owner);
    let dated = || sets.iter().position(|(o, y, _)| free(o) && year.is_some() && *y == year);
    let undated = || sets.iter().position(|(o, y, _)| free(o) && (year.is_none() || y.is_none()));
    own.or_else(dated).or_else(undated)
}

/// `editions` by the game they're of: those of one title on one platform,
/// unless they're the files of games kept apart, or of different years.
fn sets_of(files: &[File], editions: Vec<Edition>) -> Vec<Set> {
    let mut games: BTreeMap<(String, String), Vec<Owned>> = BTreeMap::new();
    for edition in editions {
        let Some(first) = edition.first() else { continue };
        let key = (first.platform.clone(), files[first.main].title.to_lowercase());
        let paths = edition.discs.values().flat_map(|w| &w.members).map(|(path, _)| path);
        let mut owners = paths.filter_map(|p| files.iter().find(|f| f.path == *p)?.owner.clone());
        let year = files[first.main].year;
        games.entry(key).or_default().push((owners.next(), year, vec![edition]));
    }
    let mut sets = vec![];
    for ((platform, _), editions) in games {
        let mut by_owner: Vec<Owned> = vec![];
        // Those a game has first: what nobody has goes with them.
        let (owned, free): (Vec<_>, Vec<_>) = editions.into_iter().partition(|(owner, ..)| owner.is_some());
        for (owner, year, editions) in owned.into_iter().chain(free) {
            match one_of(&by_owner, owner.as_deref(), year) {
                Some(i) => {
                    let (whose, of, copies) = &mut by_owner[i];
                    (*whose, *of) = (whose.take().or(owner), of.or(year));
                    copies.extend(editions);
                }
                None => by_owner.push((owner, year, editions)),
            }
        }
        for (.., mut editions) in by_owner {
            editions.sort_by_key(|e| {
                let path = &files[e.first()?.main].path;
                Some((likeliness(path), path))
            });
            let title = editions[0].first().map(|w| files[w.main].title.clone()).unwrap_or_default();
            let editions = editions.into_iter().map(Edition::members).collect();
            sets.push(Set { platform: platform.clone(), title, editions, extras: vec![] });
        }
    }
    sets
}

/// The one of `sets` that `extra` adds to: of its platform, the one whose
/// title starts its own, the longest, in its folder before another; else
/// the only game of the folder it's in.
fn base(files: &[File], sets: &[Set], extra: &Whole) -> Option<usize> {
    let file = &files[extra.main];
    let own = words(&file.raw);
    let near = |set: &Set| {
        let theirs = folder_of(&set.editions[0][0].0);
        !theirs.is_empty() && (file.folder() == theirs || file.folder().starts_with(&format!("{theirs}/")))
    };
    let on = || sets.iter().enumerate().filter(|(_, s)| s.platform == extra.platform);
    let titled = |set: &Set| {
        let raw = files.iter().find(|f| f.path == set.editions[0][0].0).map(|f| words(&f.raw)).unwrap_or_default();
        starts(&own, &[raw, words(&set.title)])
    };
    let by_title = on().filter_map(|(i, s)| Some(((titled(s)?, near(s), Reverse(i)), i))).max().map(|(_, i)| i);
    by_title.or_else(|| {
        // Not a platform's folder, which holds any.
        let mut beside = on().filter(|(_, s)| near(s) && folder_of(&s.editions[0][0].0).contains('/'));
        beside.next().filter(|_| beside.next().is_none()).map(|(i, _)| i)
    })
}

/// `whole` as a game of its own: nothing here is what it adds to.
fn alone(files: &[File], whole: Whole) -> Set {
    let title = files[whole.main].title.clone();
    Set { platform: whole.platform, title, editions: vec![whole.members], extras: vec![] }
}

/// How a copy comes among others, the first the likeliest wanted: neither
/// changed by hand nor unfinished, its latest revision.
fn likeliness(path: &str) -> (bool, bool, Reverse<u32>) {
    let tags = tags(path);
    let any = |is: &dyn Fn(&str) -> bool| tags.iter().any(|t| is(t));
    let changed = |t: &str| ["t-", "t+", "h", "hack", "b", "p", "f", "o", "a"].iter().any(|k| marked(t, k));
    let unfinished = |t: &str| {
        let word = t.split(' ').next().unwrap_or(t);
        ["beta", "proto", "prototype", "demo", "sample", "kiosk", "unl", "pirate"].contains(&word)
    };
    let revision = tags.iter().filter_map(|t| revision(t)).max().unwrap_or(0);
    (any(&changed), any(&unfinished), Reverse(revision))
}

/// Whether tag `t` is the dump mark `mark`: it, or it and a number; a
/// translation's (`t-`, `t+`) whatever follows.
fn marked(t: &str, mark: &str) -> bool {
    let Some(rest) = t.strip_prefix(mark) else { return false };
    mark.starts_with("t") || (mark == "hack") || rest.bytes().all(|b| b.is_ascii_digit())
}

/// The revision a tag says (`rev 2`, `rev b`, `v1.1`).
fn revision(tag: &str) -> Option<u32> {
    if let Some(rest) = tag.strip_prefix("rev") {
        let rest = rest.trim_start();
        let letter = rest.bytes().next().filter(|b| rest.len() == 1 && b.is_ascii_lowercase());
        return letter.map(|b| u32::from(b - b'a') + 1).or_else(|| rest.parse().ok());
    }
    let (major, minor) = tag.strip_prefix('v')?.split_once('.')?;
    Some(major.parse::<u32>().ok()?.saturating_mul(100).saturating_add(minor.get(..1)?.parse().ok()?))
}

/// What's in each `(…)` and `[…]` of `name`, a list's each its own, lower
/// case.
fn tags(name: &str) -> Vec<String> {
    let inside = name.split(['(', '[']).skip(1).filter_map(|t| t.split([')', ']']).next());
    inside.flat_map(|t| t.split(',')).map(|t| t.trim().to_lowercase()).collect()
}

/// The words of `title`, without its tags, lower case.
fn words(title: &str) -> Vec<String> {
    let plain = without_tags(title).to_lowercase();
    plain.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The year the file at `path` is of, as its name says, else the nearest
/// folder that does.
pub(crate) fn year_of(path: &str) -> Option<i32> {
    path.rsplit('/').find_map(|name| crate::identify::named(name).year)
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// `path` with no name in it saying which disc it is, and which that is:
/// as its own name says, else the nearest folder's.
fn without_disc(path: &str) -> (String, Option<u32>) {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut disc = None;
    let mut plain = |name: &str| match sheet::disc(name) {
        Some((title, n)) => {
            disc = disc.or(Some(n));
            // One that says only that names nothing.
            if title.is_empty() { name.to_owned() } else { title }
        }
        None => name.to_owned(),
    };
    let stem = plain(stem);
    let mut folders: Vec<String> = folder.rsplit('/').map(&mut plain).collect();
    folders.reverse();
    let file = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
    let whole = folders.into_iter().filter(|f| !f.is_empty()).chain([file]).collect::<Vec<_>>().join("/");
    (whole, disc)
}

/// `title` without which disc it is of several.
pub fn title_without_disc(title: &str) -> String {
    sheet::disc(title).map(|(t, _)| t).filter(|t| !t.is_empty()).unwrap_or_else(|| title.to_owned())
}
