//! `identify`: what a file or release is, if it's a game. From the file
//! alone: its hashes and an archive's ROMs held to the DAT files, the
//! extensions its platforms' files have, its name and the folders above
//! it; then the type its history gives, catalogue ids already known and the
//! library.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use palantarr_manager::{Named, Weighed, path};
use palantarr_sdk::{Candidate, IdentifyItem};
use palantarr_titles::platform::SHARED_EXTENSIONS;

use crate::names::{release_game_title, roms_inside};
use crate::{DatBy, DatIndex, GameRecord, GameSettings, GamesConfig, Held, MEDIA_TYPE, PC, PlatformConfig};

/// What the files of `items` hold ([`crate::held`]), by their paths: those
/// with a platform's extension, or any while there are DATs to hold them to;
/// none another media type's. Those that can't be read are left out.
pub async fn held(items: &[IdentifyItem], cfg: &GamesConfig, dats: &DatIndex) -> HashMap<PathBuf, Held> {
    let mut read = HashMap::new();
    for item in items {
        let Some(p) = item.path.as_deref() else { continue };
        let another = item.media_type.as_deref().is_some_and(|t| t != MEDIA_TYPE);
        let kept = extension(Path::new(&item.name)).is_some_and(|e| !cfg.own.platforms_keeping(&e).is_empty());
        if another || !(kept || !dats.is_empty()) {
            continue;
        }
        let p = PathBuf::from(p);
        match crate::held(p.clone()).await {
            Ok(h) => _ = read.insert(p, h),
            Err(e) => palantarr_sdk::log::warn!(path = p.display(), error = e; "identifying: it can't be read"),
        }
    }
    read
}

/// What `item` may be, if a game: what its file holds, among `held` by its
/// path ([`held`]), if it was read ([`identify_with`]).
pub fn identify(
    item: &IdentifyItem,
    held: &HashMap<PathBuf, Held>,
    dats: &DatIndex,
    library: &[GameRecord],
    cfg: &GamesConfig,
) -> Option<Candidate> {
    let read = item.path.as_deref().and_then(|p| held.get(Path::new(p)));
    identify_with(item, read, dats, library, cfg)
}

/// What `item` may be, if a game; `held` is what its file holds, `dats`
/// the DAT files, `library` the games kept and `cfg` the platforms and
/// folders (which name no game).
pub fn identify_with(
    item: &IdentifyItem,
    held: Option<&Held>,
    dats: &DatIndex,
    library: &[GameRecord],
    cfg: &GamesConfig,
) -> Option<Candidate> {
    let ext = extension(Path::new(&item.name));
    let mut keeping = ext.as_deref().map(|e| cfg.own.platforms_keeping(e)).unwrap_or_default();
    let shared = ext.as_deref().is_some_and(|e| SHARED_EXTENSIONS.contains(&e));
    let entries = held.and_then(|h| h.archive.as_deref());
    let roms = entries.map(|e| roms_inside(e, |p| is_rom(p, cfg))).unwrap_or_default();
    let hit = held.and_then(|h| dats.find(h.hashes.as_ref(), entries.unwrap_or_default()));
    let sha1 = held.and_then(|h| h.hashes.as_ref()).map(|h| h.sha1.as_str());
    let copy = sha1.and_then(|s| library.iter().find(|r| r.sha1.as_deref() == Some(s)));

    // Its platform's folder says which, and names no game.
    let roots = path::roots(&cfg.library_root, &cfg.downloads_root);
    let mut above = path::above_item(item, &roots);
    let folder = in_folder(&above, cfg);
    let headed = held.and_then(|h| by_header(h, cfg));
    // One that says so only there (`platform::FOLDER_ONLY`), or in its header.
    if keeping.is_empty() {
        keeping.extend(folder.or(headed).filter(|p| ext.as_deref().is_some_and(|e| p.keeps(e))));
    }
    above.retain(|a| cfg.own.platform_for_folder(&a.name).is_none());
    let platform = folder.or_else(|| by_extension(ext.as_deref(), entries, cfg)).or(headed);

    let own = !keeping.is_empty() && !shared;
    // A release asked about by its name alone, its history saying a game's.
    let released = item.path.is_none() && item.media_type.as_deref() == Some(MEDIA_TYPE);
    // A shared extension says a game's only by what's inside: an archive
    // holding no ROM is another's; a disc image can't be looked into.
    let unread = shared && !keeping.is_empty() && entries.is_none();
    let reads = hit.is_some() || copy.is_some() || own || !roms.is_empty() || unread || released;
    let mut w = Weighed::start(item, MEDIA_TYPE, reads, "not a game's file")?;

    let name = named(&item.name);
    let above = [roms.clone(), above].concat();
    let reads = |n: &str| Some(named(n));
    let named = match (&hit, copy) {
        (Some(hit), _) => {
            let dat = hit.entry.dat_name.as_deref().unwrap_or("a DAT");
            let (by, weight) = match &hit.by {
                DatBy::Sha1(sha1) => (format!("its SHA-1 {sha1} is in {dat}"), 30),
                DatBy::Crc { crc32, sized } => {
                    (format!("its CRC-32 {crc32}{} is in {dat}", and_size(*sized)), weigh(*sized))
                }
                DatBy::Inside { name, sized } => {
                    (format!("the CRC-32{} of {name} inside it is in {dat}", and_size(*sized)), weigh(*sized))
                }
            };
            w.signal("dat", by, weight);
            w.embedded(&format!("{dat} entry"), self::named(&hit.entry.game_name), name, &above, reads)
        }
        (None, Some(kept)) => w.embedded("SHA-1, a kept game's,", kept.about.named(), name, &above, reads),
        (None, None) => w.named(name, &above, reads)?,
    };

    match (ext.as_deref(), roms.first()) {
        (Some(e), _) if own => w.signal("extension", format!(".{e}, as {} games are kept", names(&keeping)), 20),
        (_, Some(rom)) => w.signal("inside", format!("{}, a ROM, is inside it", rom.name), 20),
        (Some(e), None) if unread => w.holds_anything(e),
        _ => {}
    }
    if let Some(p) = folder {
        w.signal("platform", format!("in {}'s folder", p.name), 10);
    }

    Some(w.candidate(item, MEDIA_TYPE, named, vec![], Default::default(), |n| {
        let rec = library.iter().find(|r| {
            r.sha1.as_deref().is_some_and(|s| Some(s) == sha1)
                || (palantarr_titles::same_title(&release_game_title(&r.about.title).0, &n.title)
                    && platform.is_none_or(|p| p.id.eq_ignore_ascii_case(&r.platform)))
        })?;
        Some(rec.about.named())
    }))
}

/// The platform `item` is for, as what's known of it says: the platform's
/// folder it's in, else the one platform its extension, or a ROM's inside
/// it (`held`), is kept by, else the one its header says.
pub(crate) fn platform<'a>(
    item: &IdentifyItem,
    held: Option<&Held>,
    cfg: &'a GamesConfig,
) -> Option<&'a PlatformConfig> {
    let roots = path::roots(&cfg.library_root, &cfg.downloads_root);
    let entries = held.and_then(|h| h.archive.as_deref());
    in_folder(&path::above_item(item, &roots), cfg)
        .or_else(|| by_extension(extension(Path::new(&item.name)).as_deref(), entries, cfg))
        .or_else(|| by_header(held?, cfg))
}

/// The platform the header of what's `held` says ([`Held::headed`]).
fn by_header<'a>(held: &Held, cfg: &'a GamesConfig) -> Option<&'a PlatformConfig> {
    cfg.own.platform_for_folder(held.headed?)
}

/// The platform a new game's `file` is filed on when nothing says which
/// ([`platform`]): of those keeping its extension (one other media don't
/// share), the first.
pub(crate) fn likeliest<'a>(file: &Path, cfg: &'a GamesConfig) -> Option<&'a PlatformConfig> {
    let ext = extension(file).filter(|e| !SHARED_EXTENSIONS.contains(&e.as_str()))?;
    cfg.own.platforms_keeping(&ext).into_iter().next()
}

/// Whether a release named `name` is a file of other platforms than
/// `platform`, by its extension: one other media don't share, kept by some
/// platform but not that one. Never for a platform not configured, whose
/// extensions aren't known, nor for [`PC`], which a game nothing names a
/// platform for is taken to be on.
pub(crate) fn another_platforms(name: &str, platform: &str, own: &GameSettings) -> bool {
    let Some(wanted) = own.platform_by_id(platform).filter(|p| p.id != PC) else { return false };
    extension(Path::new(name)).is_some_and(|e| {
        !SHARED_EXTENSIONS.contains(&e.as_str()) && !wanted.keeps(&e) && !own.platforms_keeping(&e).is_empty()
    })
}

/// The platform whose folder is one of `above`: it says which, and names
/// no game.
fn in_folder<'a>(above: &[path::Above], cfg: &'a GamesConfig) -> Option<&'a PlatformConfig> {
    above.iter().find_map(|a| cfg.own.platform_for_folder(&a.name))
}

/// The one platform extension `ext` (one other media don't share), else a
/// ROM's `inside` an archive, is kept by.
pub(crate) fn by_extension<'a>(
    ext: Option<&str>,
    inside: Option<&[palantarr_probe::Entry]>,
    cfg: &'a GamesConfig,
) -> Option<&'a PlatformConfig> {
    let only = |e: &str| match cfg.own.platforms_keeping(e).as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    let rom_ext =
        || inside.into_iter().flatten().map(|e| Path::new(&e.name)).filter(|p| is_rom(p, cfg)).find_map(extension);
    ext.filter(|e| !SHARED_EXTENSIONS.contains(e)).and_then(only).or_else(|| only(&rom_ext()?))
}

/// Whether `p` is a ROM: a file of a platform's own extension, not one
/// other media share.
fn is_rom(p: &Path, cfg: &GamesConfig) -> bool {
    extension(p).is_some_and(|e| !SHARED_EXTENSIONS.contains(&e.as_str()) && !cfg.own.platforms_keeping(&e).is_empty())
}

/// A game's name, a release's or a file's, read as what names it: the
/// title, and the year it gives bare (`Title.2019`) or tagged (`(2019)`,
/// as games are filed).
pub(crate) fn named(name: &str) -> Named {
    let (title, year) = release_game_title(name);
    let tagged = || {
        name.split(['(', '['])
            .skip(1)
            .filter_map(|t| t.split([')', ']']).next())
            .find_map(|t| t.trim().parse().ok().filter(|y| (1970..2100).contains(y)))
    };
    Named { title, year: year.or_else(tagged), ..Default::default() }
}

/// `path`'s extension, lower case.
fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

/// The names of `platforms`, listed.
fn names(platforms: &[&PlatformConfig]) -> String {
    platforms.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(" and ")
}

fn and_size(sized: bool) -> &'static str {
    if sized { " and size" } else { "" }
}

/// A CRC match's weight: one whose size agrees is near certain; a CRC
/// alone, 32 bits, may be another file's.
fn weigh(sized: bool) -> i32 {
    if sized { 25 } else { 10 }
}
