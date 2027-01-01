//! Logiqx / No-Intro / Redump XML `.dat` files, parsed in pure Rust, and
//! what a game's file holds as it's matched to them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use palantarr_manager::hash::{Hashes, hash_file};
use serde::{Deserialize, Serialize};

use crate::GamesConfig;

/// One ROM entry parsed from a Logiqx / No-Intro / Redump XML `.dat` file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatRomEntry {
    pub game_name: String,
    pub rom_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dat_name: Option<String>,
}

/// In-memory hash index built from one or more XML `.dat` files.
#[derive(Clone, Debug, Default)]
pub struct DatIndex {
    by_sha1: BTreeMap<String, DatRomEntry>,
    by_crc: BTreeMap<String, Vec<DatRomEntry>>,
    /// The `.dat` files (or their folder) that couldn't be read, and why.
    unreadable: Vec<String>,
}

impl DatIndex {
    /// The index of the `.dat` files in `dir` (none if it isn't one); each
    /// that couldn't be read, or isn't XML, is [`Self::unreadable`].
    pub fn read(dir: &Path) -> Self {
        let mut index = Self::default();
        let listed = palantarr_file_ops::listed_under(dir, 0);
        index.unreadable.extend(listed.unreadable.iter().map(|(d, e)| format!("{}: {e}", d.display())));
        let is_dat = |p: &Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dat"));
        for path in listed.files.into_iter().filter(|p| is_dat(p)) {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|xml| parse(&xml)) {
                Ok(entries) => entries.into_iter().for_each(|e| index.insert(e)),
                Err(e) => index.unreadable.push(format!("{}: {e}", path.display())),
            }
        }
        index
    }

    /// The `.dat` files [`Self::read`] couldn't, and why: a scan's failures.
    pub fn unreadable(&self) -> &[String] {
        &self.unreadable
    }

    pub fn insert(&mut self, entry: DatRomEntry) {
        if let Some(sha1) = &entry.sha1 {
            self.by_sha1.insert(sha1.to_ascii_lowercase(), entry.clone());
        }
        if let Some(crc) = &entry.crc {
            self.by_crc.entry(crc.to_ascii_lowercase()).or_default().push(entry);
        }
    }

    pub fn extend_from_xml(&mut self, xml: &str) {
        for entry in parse_dat_xml(xml) {
            self.insert(entry);
        }
    }

    pub fn len(&self) -> usize {
        self.by_sha1.len().max(self.by_crc.values().map(Vec::len).sum())
    }

    pub fn is_empty(&self) -> bool {
        self.by_sha1.is_empty() && self.by_crc.is_empty()
    }

    /// The entry listing a file of `hashes` (none: it wasn't read whole), or one of the ROMs `inside` it
    /// (an archive's, by the CRC and size its directory keeps), and by what.
    pub fn find<'a>(&'a self, hashes: Option<&Hashes>, inside: &[palantarr_probe::Entry]) -> Option<DatHit<'a>> {
        hashes.and_then(|h| self.hashed(h)).or_else(|| {
            inside.iter().find_map(|e| {
                let entry = self.lookup(None, Some(&format!("{:08x}", e.crc32?)), Some(e.size))?;
                Some(DatHit { entry, by: DatBy::Inside { name: e.name.clone(), sized: entry.size == Some(e.size) } })
            })
        })
    }

    /// The entry listing a file of `hashes`, and by which.
    fn hashed<'a>(&'a self, hashes: &Hashes) -> Option<DatHit<'a>> {
        if let Some(entry) = self.lookup(Some(&hashes.sha1), None, None) {
            return Some(DatHit { entry, by: DatBy::Sha1(hashes.sha1.clone()) });
        }
        let entry = self.lookup(None, Some(&hashes.crc32), Some(hashes.size))?;
        let sized = entry.size == Some(hashes.size);
        Some(DatHit { entry, by: DatBy::Crc { crc32: hashes.crc32.clone(), sized } })
    }

    /// Looks up a file by SHA-1 first, then CRC-32 (preferring matching size).
    pub fn lookup(&self, sha1: Option<&str>, crc32: Option<&str>, size: Option<u64>) -> Option<&DatRomEntry> {
        if let Some(h) = sha1
            && let Some(hit) = self.by_sha1.get(&h.to_ascii_lowercase())
        {
            return Some(hit);
        }
        if let Some(c) = crc32
            && let Some(list) = self.by_crc.get(&c.to_ascii_lowercase())
        {
            if let Some(sz) = size
                && let Some(exact) = list.iter().find(|e| e.size == Some(sz))
            {
                return Some(exact);
            }
            return list.first();
        }
        None
    }
}

/// A DAT's entry for a file ([`DatIndex::find`]), and what matched it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatHit<'a> {
    pub entry: &'a DatRomEntry,
    pub by: DatBy,
}

/// What a file matched a DAT's entry by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatBy {
    /// Its SHA-1.
    Sha1(String),
    /// Its CRC-32; `sized` when its size is the entry's too.
    Crc { crc32: String, sized: bool },
    /// The CRC-32 of the ROM `name` inside it; `sized` as for [`DatBy::Crc`].
    Inside { name: String, sized: bool },
}

/// The DAT files in `cfg`'s `datDir`, read on a blocking thread.
pub async fn dat_index(cfg: &GamesConfig) -> DatIndex {
    let dats = cfg.own.dat_dir.clone().map(PathBuf::from);
    palantarr_sdk::runtime::blocking(move || dats.as_deref().map(DatIndex::read).unwrap_or_default())
        .await
        .unwrap_or_default()
}

/// What a game's file holds, as it's matched to the DATs: its hashes (none
/// when it wasn't read whole), and an archive's entries (none when it isn't
/// one); and the id of the platform its header says it's for, where that's
/// what tells it from another's file (`names::headed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub hashes: Option<Hashes>,
    pub archive: Option<Vec<palantarr_probe::Entry>>,
    pub headed: Option<&'static str>,
}

/// What the file at `path` holds ([`Held`]), read whole on blocking threads.
pub async fn held(path: PathBuf) -> std::io::Result<Held> {
    let hashes = hash_file(path.clone()).await?;
    Ok(held_as(path, Some(hashes)).await)
}

/// What the file at `path` holds, its `hashes` as given: only an archive's
/// directory, or its header, is read.
pub async fn held_as(path: PathBuf, hashes: Option<Hashes>) -> Held {
    let read = move || {
        let headed = crate::names::headed(&path).unwrap_or_else(|e| {
            palantarr_sdk::log::warn!(path = path.display(), error = e; "a file's header can't be read");
            None
        });
        (palantarr_probe::archive(&path).ok().flatten(), headed)
    };
    let (archive, headed) = palantarr_sdk::runtime::blocking(read).await.unwrap_or_default();
    Held { hashes, archive: archive.map(|a| a.entries), headed }
}

/// Parses a Logiqx / No-Intro / Redump XML `.dat` document into
/// [`DatRomEntry`]s: each named ROM of each named game (or machine). A
/// document that isn't XML lists none.
pub fn parse_dat_xml(xml: &str) -> Vec<DatRomEntry> {
    parse(xml).unwrap_or_default()
}

/// [`parse_dat_xml`]; a document that isn't XML is an error, saying why.
fn parse(xml: &str) -> Result<Vec<DatRomEntry>, String> {
    use palantarr_xml::Element;
    let doc = palantarr_xml::parse(xml).map_err(|e| format!("not a DAT: {e}"))?;
    let named = |e: &Element, name: &str| e.name.eq_ignore_ascii_case(name);
    let attr = |e: &Element, name: &str| {
        e.attributes
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let hash = |e: &Element, name: &str| attr(e, name).map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty());
    let header = doc.descendants().find(|e| named(e, "header"));
    let dat_name = header
        .and_then(|h| h.elements().find(|e| named(e, "name")))
        .map(|n| n.text().trim().to_owned())
        .filter(|n| !n.is_empty());
    let mut entries = vec![];
    for game in doc.descendants().filter(|e| named(e, "game") || named(e, "machine")) {
        let Some(game_name) = attr(game, "name") else { continue };
        for rom in game.descendants().filter(|e| named(e, "rom")) {
            let Some(rom_name) = attr(rom, "name") else { continue };
            entries.push(DatRomEntry {
                game_name: game_name.clone(),
                rom_name,
                size: attr(rom, "size").and_then(|s| s.trim().parse().ok()),
                crc: hash(rom, "crc"),
                sha1: hash(rom, "sha1"),
                md5: hash(rom, "md5"),
                dat_name: dat_name.clone(),
            });
        }
    }
    Ok(entries)
}
