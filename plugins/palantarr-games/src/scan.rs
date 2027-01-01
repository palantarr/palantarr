//! Scanning the library: each platform's file hashed, matched against the
//! DATs and kept, a new one identified (or held for a person); then the
//! downloads imported. And answering `identify`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use chrono::Utc;
use palantarr_manager::file_tags::{self, FileRecord};
use palantarr_manager::{
    Described, Downloads, Identifies, Judge, OfBytes, Reader, Says, Scan, ScanSummary, Scanning, Scans,
};
use palantarr_sdk::runtime::PluginError;
use palantarr_titles::quality::parse_quality;
use serde_json::Value;

use crate::brought;
use crate::names::{
    Headed, all_headed, is_game_file, match_platform_for_rel, names_game, release_game_title, wholly_named,
};
use crate::record::{GameFile, one_holding};
use crate::sets::{self, Set};
use crate::tagged::{PLATFORM, platform_at};
use crate::together::{Listed, Read, choose, files_of, is_part, read_of, sets_in};
use crate::{
    GameRecord, Games, GamesConfig, Held, ID, MEDIA_TYPE, PlatformConfig, dat_index, game_id, gamelist, held_as,
    identify,
};

/// Folders of a library that hold no games, though firmware's files have
/// a game's extensions.
const NOT_GAMES: &[&str] = &["bios", "firmware"];

impl Scans for Games {
    const SCANNING: Scanning = Scanning { files: "file(s)", matched: Some("DAT match(es)"), titles: "game(s)" };

    /// A platform's file, by its folder's platform; a game's in no
    /// platform's folder, which its tags may still say, by nothing.
    fn filed(cfg: &GamesConfig, rel: &Path) -> Option<Vec<String>> {
        match match_platform_for_rel(cfg, rel) {
            Some(p) => Some(vec![format!("{PLATFORM}:{}", p.id)]),
            None => (games_of(cfg)(rel) && !holds_no_games(rel)).then(Vec::new),
        }
    }

    /// Keeps a record of each game under `lib_root`: its platform's files,
    /// hashed (CRC-32 and SHA-1), put together ([`crate::sets`]) and matched
    /// against the DAT files in `cfg.dat_dir`. A new one is identified
    /// ([`identify`]) from what was read of its file, and waits for a person
    /// when that isn't sure ([`palantarr_manager::scan_files`]).
    async fn scan_root(
        &self,
        cfg: &GamesConfig,
        lib_root: &Path,
        asking: &mut palantarr_manager::Asking,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let dat_index = dat_index(cfg).await;
        summary.failures.extend_from_slice(dat_index.unreadable());
        // Read once, and kept current as the scan writes.
        let mut kept = self.games.list().await?;
        let mut lists = gamelist::Lists::default();
        let tags = file_tags::library_tags().await?;
        let (listed, read) = read_files(cfg, lib_root, &kept, &tags, summary).await;
        let sets = sets_in(cfg, &listed, &read, &kept, &mut lists).await?;
        summary.skipped.extend(PassedOver::of(cfg, &listed, &sets).said(cfg, lib_root));

        let copies = sets.iter().flat_map(|s| &s.editions);
        let bytes = copies.filter_map(|e| Some((e[0].0.as_str(), &read_of(e, &read)?.bytes)));
        cfg.own.reading.follow(&self.games, &self.history, &mut kept, lib_root, bytes).await?;

        let chosen = choose(&sets, &kept, summary).await;
        let found: Vec<Found<'_>> =
            sets.iter().zip(chosen).filter_map(|(set, copy)| Found::of(set, copy, cfg, lib_root, &read)).collect();
        let named = Box::pin(self.identified(cfg, &dat_index, &found, &mut kept, asking, summary)).await?;
        let mut library = Library { cfg, root: lib_root, dats: &dat_index, read: &read, lists, now: kept.clone() };
        let (mut done, mut copies) = (vec![], vec![]);
        for (found, scan) in found.into_iter().zip(named) {
            let new = match scan {
                Scan::Held => {
                    summary.held += 1;
                    continue;
                }
                Scan::New(c) => c,
                Scan::Kept => None,
            };
            match Box::pin(library.game(&found, new, summary)).await? {
                Game::Kept(rec, gone) => done.push((rec.id.clone(), gone)),
                Game::CopyOf(id, files) => copies.push((id, files)),
            }
        }
        Box::pin(self.keep_all(kept, library.now, done, copies, summary)).await
    }

    /// Imports the game files in `cfg.downloads_root` named for a wanted or
    /// downloading game, and what adds to one that's here.
    async fn import_downloads(&self, cfg: &GamesConfig, summary: &mut ScanSummary) -> Result<(), PluginError> {
        let is_game = games_of(cfg);
        let wanted = move |path: &Path| is_game(path) || brought::may_open(path);
        let downloads = Downloads::under(&cfg.downloads_root, wanted, &mut summary.failures).await;
        let openers = brought::openers(Path::new(&cfg.downloads_root), downloads.files()).await?;
        let Headed { roms: headed, unread } = all_headed(downloads.files()).await?;
        summary.failures.extend(unread);
        let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let kept = self.games.list().await?;
        // One by its name alone goes with its game, or waits for it.
        let adds = |path: &Path| {
            let alone =
                openers.contains(path) && sets::said_added(&path.to_string_lossy().replace('\\', "/")).is_some();
            alone || self.added_to(cfg, &kept, path).is_some()
        };
        let additions: Vec<PathBuf> = downloads.files().iter().filter(|f| adds(f)).cloned().collect();
        let downloads = downloads.only(|path| openers.contains(path) && !additions.contains(&path.to_path_buf()));
        let names = |path: &Path| {
            let name = name(path);
            let item = palantarr_sdk::IdentifyItem {
                name: name.clone(),
                path: Some(path.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let on = identify::platform(&item, None, cfg);
            let on = on.or_else(|| cfg.own.platform_for_folder(headed.get(path)?)).map(|p| p.id.clone());
            let whole = wholly_named(&kept, &name).map(|g| g.id.clone());
            let is = move |g: &GameRecord| match &whole {
                Some(id) => g.id == *id,
                None => names_game(&name, &g.about) && on.as_ref().is_none_or(|on| g.on(on)),
            };
            (Says { year: release_game_title(&item.name).1, ..Default::default() }, is)
        };
        let quality = |path: PathBuf| std::future::ready(parse_quality(&name(&path)));
        let import = |path: PathBuf, game| async move { self.import_file_with(cfg, &path, game).await.map(Some) };
        self.games.import_arrivals(self, downloads, names, quality, import, summary).await?;
        self.import_additions(cfg, additions, summary).await
    }
}

impl Games {
    /// The games `found`: those kept (among `kept`) without catalogue
    /// ids identified again from what was read of them, and kept so; the
    /// new ones identified together ([`palantarr_manager::scan_files`]),
    /// each what it was found to be. The catalogue asked as the scan's
    /// `asking` asks it.
    async fn identified(
        &self,
        cfg: &GamesConfig,
        dat_index: &crate::DatIndex,
        found: &[Found<'_>],
        kept: &mut Vec<GameRecord>,
        asking: &mut palantarr_manager::Asking,
        summary: &mut ScanSummary,
    ) -> Result<Vec<Scan>, PluginError> {
        let what: HashMap<PathBuf, Held> = found.iter().map(|f| (f.path.clone(), f.read.held.clone())).collect();
        let holding = |rel: &str| kept.iter().find(|g| g.file_path.as_deref() == Some(rel));
        let again = palantarr_manager::identify_kept(
            MEDIA_TYPE,
            found.iter().filter_map(|f| Some((f.path.clone(), holding(f.rel)?))),
            |g| g.about.named(),
            |item| identify::identify(item, &what, dat_index, kept, cfg),
            asking,
        )
        .await?;
        for g in again {
            self.games.keep(kept, g).await?;
        }
        let had = |f: &Found<'_>| f.set.paths().any(|path| kept.iter().any(|g| g.has(path)));
        let asked: Vec<_> = found.iter().map(|f| (!had(f)).then(|| (f.path.clone(), BTreeMap::new()))).collect();
        let named = palantarr_manager::scan_files(
            ID,
            MEDIA_TYPE,
            &asked,
            &self.history,
            |item| identify::identify(item, &what, dat_index, kept, cfg),
            asking,
            &mut summary.failures,
        )
        .await?;
        Ok(named)
    }

    /// Writes what a scan found: the games `done` as they are `now`, each
    /// with the `copies` found of it and in place of those it's one with; a
    /// game with copies found whose own file wasn't read has those too.
    async fn keep_all(
        &self,
        mut kept: Vec<GameRecord>,
        mut now: Vec<GameRecord>,
        done: Vec<(String, Vec<String>)>,
        copies: Vec<(String, Vec<GameFile>)>,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError> {
        let mut ids: Vec<String> = done.iter().map(|(id, _)| id.clone()).collect();
        for (id, files) in copies {
            if let Some(at) = now.iter().position(|g| g.id == id) {
                now[at] = std::mem::take(&mut now[at]).with_files(files);
                ids.push(id);
            }
        }
        let mut judge = Judge::new(MEDIA_TYPE);
        ids.sort();
        ids.dedup();
        for id in ids {
            let Some(mut rec) = now.iter().find(|g| g.id == id).cloned() else { continue };
            if let Err(e) = judge.settle(&mut rec).await {
                summary.failures.push(format!("{}: {e}", rec.about.title));
            }
            self.games.keep(&mut kept, rec).await?;
        }
        for id in done.into_iter().flat_map(|(_, gone)| gone) {
            self.games.delete(&id).await?;
        }
        Ok(())
    }
}

impl Identifies for Games {
    /// Answers `identify` ([`identify`]): each item's file read, held to
    /// the DAT files in `cfg`'s `datDir` and the games kept.
    async fn identified_with(
        &self,
        cfg: &GamesConfig,
        payload: Value,
    ) -> Result<palantarr_sdk::Identified, PluginError> {
        let library = self.games.list().await?;
        let dats = dat_index(cfg).await;
        let asked = serde_json::from_value::<palantarr_sdk::IdentifyRequest>(payload.clone()).unwrap_or_default();
        let held = identify::held(&asked.items, cfg, &dats).await;
        palantarr_manager::identify(payload, |item| identify::identify(item, &held, &dats, &library, cfg)).await
    }
}

/// A game found in the library, by the copy of it that's kept.
struct Found<'a> {
    set: &'a Set,
    /// Which of the set's copies.
    copy: usize,
    /// Its file, whole and from the library.
    path: PathBuf,
    rel: &'a str,
    platform: &'a PlatformConfig,
    /// What that copy is known by ([`read_of`]).
    read: &'a Read,
}

impl<'a> Found<'a> {
    /// None while what the copy is known by wasn't read: left for the next
    /// scan.
    fn of(
        set: &'a Set,
        copy: usize,
        cfg: &'a GamesConfig,
        root: &Path,
        read: &'a HashMap<String, Read>,
    ) -> Option<Self> {
        let edition = &set.editions[copy];
        let rel = edition[0].0.as_str();
        let platform = cfg.own.platform_by_id(&set.platform)?;
        Some(Self { set, copy, path: root.join(rel), rel, platform, read: read_of(edition, read)? })
    }
}

/// What a scan makes of a game found.
enum Game {
    /// The game it's kept as, and the ids of those it's one with.
    Kept(Box<GameRecord>, Vec<String>),
    /// Copies of the game of this id, which has a file of its own.
    CopyOf(String, Vec<GameFile>),
}

/// A library as a scan read it, and its games as they're found to be `now`.
struct Library<'a> {
    cfg: &'a GamesConfig,
    root: &'a Path,
    dats: &'a crate::DatIndex,
    read: &'a HashMap<String, Read>,
    lists: gamelist::Lists,
    now: Vec<GameRecord>,
}

impl Library<'_> {
    /// The game `found` is, `new` what the catalogue said of one not kept
    /// yet.
    async fn game(
        &mut self,
        found: &Found<'_>,
        new: Option<palantarr_sdk::Candidate>,
        summary: &mut ScanSummary,
    ) -> Result<Game, PluginError> {
        let (bytes, held) = (&found.read.bytes, &found.read.held);
        let inside = held.archive.as_deref().unwrap_or_default();
        let own = self.read.get(found.rel).and_then(|r| r.bytes.hashes.as_ref());
        let dat = self.dats.find(bytes.hashes.as_ref(), inside).or_else(|| self.dats.find(own, &[]));
        let dat = dat.map(|hit| hit.entry.game_name.clone());
        summary.matched += usize::from(dat.is_some());
        let title = dat.as_deref().map_or_else(|| found.set.title.clone(), sets::title_without_disc);

        let (existing, gone) = kept_for(&self.now, self.root, found, self.read, &title).await?;
        let beside = files_of(self.root, found.set.beside(found.copy), self.read).await;
        if let Some(g) = &existing
            && let Some(file) = g.file_path.as_deref().filter(|f| !found.set.paths().any(|p| p == *f))
            && there(self.root, file).await?
        {
            let mut files = files_of(self.root, vec![(found.rel.to_owned(), Some(sets::COPY))], self.read).await;
            files.extend(beside.into_iter().map(|f| match is_part(&f.kind) {
                true => GameFile { kind: sets::COPY.into(), ..f },
                false => f,
            }));
            return Ok(Game::CopyOf(g.id.clone(), files));
        }

        let listed = self.lists.of(&self.cfg.library_root, found.rel).await?;
        let year = gamelist::entry(listed, found.rel).and_then(|g| g.year).or_else(|| sets::year_of(found.rel));
        let art = art_of(self.cfg, found.rel, listed).await?;
        // What the file says, over what's kept.
        let known = existing.is_some();
        let kept = existing.unwrap_or_default();
        let mut about = Described {
            title: if known { kept.about.title } else { title },
            year: kept.about.year.or(year),
            art,
            ..kept.about
        };
        // What the catalogue says of a new file, where it named the
        // game read.
        if let Some(c) = new.filter(|c| !c.external_ids.is_empty() && about.named().is(&c.title, c.year)) {
            about.took(&c);
        }
        let same =
            kept.file_path.as_deref().is_some_and(|f| found.set.editions[found.copy].iter().any(|(p, _)| p == f));
        let mut rec = GameRecord {
            id: if known { kept.id } else { game_id(&found.platform.id, &about) },
            about,
            platform: found.platform.id.clone(),
            status: "owned".into(),
            quality: Some(palantarr_titles::quality::label_of(found.rel)),
            grabs: kept.grabs.held(same),
            asset_types: palantarr_manager::assets::file_types(found.rel, Some(inside)),
            file_path: Some(found.rel.to_owned()),
            files: beside,
            dat_match: dat,
            updated_at: Utc::now().to_rfc3339(),
            ..kept
        };
        rec.took(bytes.clone());
        self.now.retain(|g| g.id != rec.id && !gone.contains(&g.id));
        self.now.push(rec.clone());
        Ok(Game::Kept(Box::new(rec), gone))
    }
}

/// Whether the library's file `rel`, under `root`, is there.
async fn there(root: &Path, rel: &str) -> Result<bool, PluginError> {
    let at = root.join(rel);
    palantarr_manager::off_runtime(move || at.is_file()).await
}

/// Every file under `lib_root`, with its platform; and each platform's,
/// counted in `summary` and read ([`Reader::read`]), with an archive's
/// directory (zip, RAR, 7z), the ROMs inside, their CRCs and names. A file's
/// platform is what its `tags` say, else its folder's, else its extension's
/// ([`platform_at`]).
async fn read_files<'a>(
    cfg: &'a GamesConfig,
    lib_root: &Path,
    kept: &[GameRecord],
    tags: &HashMap<String, FileRecord>,
    summary: &mut ScanSummary,
) -> (Vec<Listed<'a>>, HashMap<String, Read>) {
    let (mut listed, mut read) = (vec![], HashMap::new());
    let mut reader = Reader::new(&cfg.own.reading, lib_root, tags);
    for file_path in palantarr_manager::files_in(lib_root, 4, |_| true, &mut summary.failures).await {
        let Ok(rel) = file_path.strip_prefix(lib_root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        // Tagged only if it may be a game's ([`Scans::filed`]).
        let tagged = tags.get(&rel_str).filter(|_| Games::filed(cfg, rel).is_some());
        let platform = platform_at(cfg, rel, tagged);
        listed.push((rel_str.clone(), platform));
        if platform.is_none() {
            continue;
        }
        summary.scanned_files += 1;
        let holding = kept.iter().find(|g| g.file_path.as_deref() == Some(rel_str.as_str()));
        let Some(bytes) = reader.read(&rel_str, holding, summary).await else { continue };
        let held = held_as(file_path, bytes.hashes.clone()).await;
        read.insert(rel_str, Read { bytes, held });
    }
    (listed, read)
}

/// Whether a file is a game's, by its extension: any known here, or one of
/// `cfg`'s platforms'.
fn games_of(cfg: &GamesConfig) -> impl Fn(&Path) -> bool + Send + 'static + use<> {
    let platforms = cfg.own.extensions();
    move |path| {
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
        is_game_file(path) || ext.is_some_and(|e| platforms.contains(&e))
    }
}

/// Whether the file at `rel`, from the library, is in one of [`NOT_GAMES`].
fn holds_no_games(rel: &Path) -> bool {
    let folder = rel.parent().and_then(|p| p.iter().next());
    folder.is_some_and(|f| NOT_GAMES.iter().any(|n| f.eq_ignore_ascii_case(n)))
}

/// The games' files a scan passed over, by the library folder they're in
/// (none: the library itself): how many, and their extensions.
#[derive(Default)]
struct PassedOver(BTreeMap<String, (usize, BTreeSet<String>)>);

impl PassedOver {
    /// Those `listed` in `cfg`'s library that are no platform's, nor in one
    /// of `sets`.
    fn of(cfg: &GamesConfig, listed: &[Listed<'_>], sets: &[Set]) -> Self {
        let is_game = games_of(cfg);
        let taken: BTreeSet<&str> = sets.iter().flat_map(Set::paths).collect();
        let mut passed = Self::default();
        for (rel, _) in listed.iter().filter(|(rel, platform)| platform.is_none() && !taken.contains(rel.as_str())) {
            if is_game(Path::new(rel)) {
                passed.add(Path::new(rel));
            }
        }
        passed
    }

    /// Counts the file at `rel`, from the library.
    fn add(&mut self, rel: &Path) {
        let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
        if holds_no_games(rel) {
            return;
        }
        let folder = rel.parent().and_then(|p| p.iter().next()).map(text).unwrap_or_default();
        let (files, extensions) = self.0.entry(folder).or_default();
        *files += 1;
        extensions.extend(rel.extension().map(|e| format!(".{}", text(e).to_ascii_lowercase())));
    }

    /// Each folder of the library at `lib_root`, and why its files were
    /// passed over: it's no platform's, or they aren't its platform's.
    fn said(self, cfg: &GamesConfig, lib_root: &Path) -> Vec<String> {
        let why = |(folder, (files, extensions)): (String, (usize, BTreeSet<String>))| {
            if folder.is_empty() {
                return format!("{}: {files} game file(s) in no platform's folder", lib_root.display());
            }
            let at = lib_root.join(&folder);
            match cfg.own.platform_for_folder(&folder) {
                None => format!("{}: no platform's folder, {files} game file(s) in it", at.display()),
                Some(p) => {
                    let had = extensions.into_iter().collect::<Vec<_>>().join(", ");
                    format!("{}: {files} game file(s) not of {}'s extensions ({had})", at.display(), p.name)
                }
            }
        };
        self.0.into_iter().map(why).collect()
    }
}

/// The game among `kept` that's `found` (titled `title`): the one holding
/// its file (as its bytes say: [`palantarr_manager::Collection::follow_moves`]),
/// else another of its copies' files, else what's added to it, where a
/// catalogue named that; else one with its bytes, or whose own file moved to be
/// another of its copies ([`moved_among`]), else one of its title there. Every game holding it, as the one game they are ([`one_holding`]);
/// and the ids of the others, and of those no catalogue named holding what's
/// a part of it, to be deleted once it's kept.
async fn kept_for(
    kept: &[GameRecord],
    root: &Path,
    found: &Found<'_>,
    read: &HashMap<String, Read>,
    title: &str,
) -> Result<(Option<GameRecord>, Vec<String>), PluginError> {
    let at = |path: &str| kept.iter().find(|g| g.file_path.as_deref() == Some(path));
    let year = sets::year_of(found.rel);
    let titled = |g: &&GameRecord| {
        g.platform.eq_ignore_ascii_case(&found.platform.id)
            && g.about.title.eq_ignore_ascii_case(title)
            && g.about.year.zip(year).is_none_or(|(ours, says)| ours == says)
    };
    let copies = || found.set.editions.iter().flatten().find_map(|(path, _)| at(path));
    let known = |g: &&GameRecord| !g.about.external_ids.is_empty();
    let added = || found.set.extras.iter().filter_map(|(path, _)| at(path)).find(known);
    let holding = match at(found.rel).or_else(copies).or_else(added) {
        Some(g) => Some(g),
        None => palantarr_manager::of_these_bytes(kept, root, found.rel, |g| g.is_of(&found.read.bytes)).await?,
    };
    let holding = match holding {
        Some(g) => Some(g),
        None => moved_among(kept, root, found.set, read).await?,
    };
    Ok(match holding.or_else(|| kept.iter().find(titled)) {
        Some(g) => {
            let (one, mut gone) = one_holding(g.clone(), kept, found.rel);
            gone.extend(parts(found.set, kept).filter(|id| *id != one.id));
            (Some(one), gone)
        }
        None => (None, parts(found.set, kept).collect()),
    })
}

/// The game among `kept` whose file is gone from its place, one of `set`'s
/// copies its bytes.
async fn moved_among<'a>(
    kept: &'a [GameRecord],
    root: &Path,
    set: &Set,
    read: &HashMap<String, Read>,
) -> Result<Option<&'a GameRecord>, PluginError> {
    let copies: Vec<&Read> = set.editions.iter().filter_map(|edition| read_of(edition, read)).collect();
    for g in kept.iter().filter(|g| copies.iter().any(|r| g.is_of(&r.bytes))) {
        if let Some(file) = &g.file_path
            && !there(root, file).await?
        {
            return Ok(Some(g));
        }
    }
    Ok(None)
}

/// The ids of those of `kept` no catalogue named whose file is one of
/// `set`'s.
fn parts<'a>(set: &'a Set, kept: &'a [GameRecord]) -> impl Iterator<Item = String> + 'a {
    let unnamed = kept.iter().filter(|g| g.about.external_ids.is_empty());
    unnamed.filter(|g| g.file_path.as_deref().is_some_and(|f| set.paths().any(|p| p == f))).map(|g| g.id.clone())
}

/// The art of the game at library file `rel` ([`gamelist::art_of`]), looked
/// for on a blocking thread.
async fn art_of(cfg: &GamesConfig, rel: &str, listed: &[gamelist::Game]) -> Result<Option<String>, PluginError> {
    let (root, rel) = (cfg.library_root.clone(), rel.to_owned());
    let entry: Vec<_> = gamelist::entry(listed, &rel).cloned().into_iter().collect();
    palantarr_manager::off_runtime(move || gamelist::art_of(&root, &rel, &entry)).await
}
