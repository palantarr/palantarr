//! Games' stored record: a game's file, as the store keeps it, the library
//! shows it and its profile grades it.

use chrono::{DateTime, Utc};
use palantarr_manager::Described;
use palantarr_sdk::{Item, Release};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identify::another_platforms;
use crate::names::names_game;
use crate::{Games, GamesConfig, MEDIA_TYPE};

/// A file of a game's beside its own ([`GameRecord::file_path`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameFile {
    /// Relative path inside `libraryRoot`.
    pub path: String,
    /// What it is: a disc's `data`, another `disc`, an `update`, a `dlc`,
    /// a `patch`, a `manual`, or another `copy`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// Persisted game record in the plugin store (`games` collection).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GameRecord {
    pub id: String,
    /// What it is.
    #[serde(flatten)]
    pub about: Described,
    /// The ids requests asked for it by (a catalogue's), besides its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked_as: Vec<String>,
    pub platform: String,
    /// One of `"owned"`, `"wanted"`, `"downloading"`, `"cutoff_unmet"`,
    /// `"missing"`.
    pub status: String,
    #[serde(default)]
    pub monitored: bool,
    /// Its quality profile's id, as the quality plugin names it; empty
    /// until it's asked, the media type's default.
    #[serde(default)]
    pub quality_profile: String,
    /// Its file's quality, as the quality plugin reads a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc32: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    /// What tells its file's bytes from another's without reading them all
    /// ([`palantarr_manager::file_tags::FileRecord::content`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Relative path inside `libraryRoot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// The size of what its hashes are of: its file, or the largest a
    /// disc's sheet names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Its other files: what a disc's sheet names, more discs, updates and
    /// add-ons, and other copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<GameFile>,
    /// The updates and add-ons that were imported for it, as each was named:
    /// one deleted since isn't imported again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brought: Vec<GameFile>,
    /// What its file plays as ([`Item::asset_types`]), a zip's by the ROMs
    /// inside: read as it was scanned or imported, so a listing never
    /// opens it ([`palantarr_manager::assets::file_types`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_types: Vec<String>,
    /// When its file was last changed, as it was hashed: while the file
    /// keeps this and its size, its hashes stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_modified: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dat_match: Option<String>,
    /// Its file, gone from the library: where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<palantarr_manager::Missing>,
    /// What it's being fetched from, and never will be again.
    #[serde(flatten)]
    pub grabs: palantarr_manager::Grabs,
    pub updated_at: String,
}

palantarr_manager::of_bytes!(GameRecord);
palantarr_manager::graded_record!(GameRecord {
    collection: "games",
    media_type: MEDIA_TYPE,
    words: ["title", "platform", "genres"],
    item: GameRecord::item,
    by_name: crate::request::by_name,
    refuses: GameRecord::refuses,
    beside: GameRecord::parts, respelled by GameRecord::respell,
    imports: "games" as Games, by crate::import::import_id, from crate::import::record,
});

impl GameRecord {
    /// As the library shows it.
    fn item(&self) -> Item {
        let mut item = self.about.item(&self.id, MEDIA_TYPE);
        let fields = &mut item.fields;
        fields.insert("platform".into(), Value::String(self.platform.clone()));
        fields.insert("status".into(), Value::String(self.status.clone()));
        if let Some(crc) = &self.crc32 {
            fields.insert("crc32".into(), Value::String(crc.clone()));
        }
        if let Some(sha1) = &self.sha1 {
            fields.insert("sha1".into(), Value::String(sha1.clone()));
        }
        palantarr_manager::with_file(
            &mut item,
            self.file_path.as_deref(),
            self.size_bytes,
            self.grabs.imported.as_ref(),
        );
        for f in &mut item.files {
            f.kind = file_kind(&f.name).map(str::to_owned);
            // Its data's size is its data's.
            f.size_bytes = f.size_bytes.filter(|_| palantarr_titles::sheet::rank(&f.name).is_none());
        }
        if self.file_path.is_some() {
            item.files.extend(self.files.iter().map(|f| palantarr_sdk::ItemFile {
                kind: Some(f.kind.clone()),
                ..palantarr_sdk::ItemFile::new(&f.path, f.size_bytes)
            }));
        }
        item.asset_types.clone_from(&self.asset_types);
        item.subtitle = match (self.about.year, self.platform.is_empty()) {
            (Some(y), false) => Some(format!("{} · {y}", self.platform.to_uppercase())),
            (Some(y), true) => Some(y.to_string()),
            (None, false) => Some(self.platform.to_uppercase()),
            (None, true) => None,
        };
        item.available = self.is_owned();
        item
    }

    /// Why `release` isn't this game, if it isn't: another's name, or
    /// another year's, where both say; or another platform's file.
    fn refuses(&self, release: &Release) -> Option<String> {
        if !names_game(&release.title, &self.about) {
            return Some("not this game".to_owned());
        }
        another_platforms(&release.title, &self.platform, &GamesConfig::now().own)
            .then(|| format!("not for {}", self.platform))
    }

    /// Its other files, removed with it.
    fn parts(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }

    /// The one of its other files at `from` is called `to` now.
    fn respell(&mut self, from: &str, to: &str) {
        for f in self.files.iter_mut().chain(&mut self.brought).filter(|f| f.path == from) {
            to.clone_into(&mut f.path);
        }
    }

    /// Whether the library's file at `path` is one of its.
    pub(crate) fn has(&self, path: &str) -> bool {
        self.file_path.as_deref() == Some(path) || self.files.iter().any(|f| f.path == path)
    }

    /// Whether the file `name` of `size`, which adds to it, is here, or was.
    pub(crate) fn was_brought(&self, name: &str, size: Option<u64>) -> bool {
        let base = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
        let is = |f: &GameFile| base(&f.path).eq_ignore_ascii_case(name) && f.size_bytes == size;
        self.files.iter().chain(&self.brought).any(is)
    }

    /// With `files` too, each once.
    pub(crate) fn with_files(mut self, files: Vec<GameFile>) -> Self {
        for f in files {
            if !self.has(&f.path) {
                self.files.push(f);
            }
        }
        self
    }

    /// Whether it's on `platform`, or on none that's known.
    pub(crate) fn on(&self, platform: &str) -> bool {
        self.platform.is_empty() || self.platform.eq_ignore_ascii_case(platform)
    }

    /// Whether `other` may be this game kept twice: its title on its
    /// platform, no year or id they both have saying otherwise.
    pub(crate) fn may_be(&self, other: &Self) -> bool {
        let (ours, theirs) = (&self.about, &other.about);
        self.platform.eq_ignore_ascii_case(&other.platform)
            && palantarr_titles::same_title(&ours.title, &theirs.title)
            && ours.year.zip(theirs.year).is_none_or(|(a, b)| a == b)
            && ours.external_ids.iter().all(|(scheme, id)| theirs.external_ids.get(scheme).is_none_or(|t| t == id))
    }

    /// It and `other`, which hold one file, as the one game they are: the
    /// one with ids, else the one whose file's release is known, else it;
    /// what only the other says filled in, and the other's id among those
    /// it's asked by.
    pub(crate) fn merged(self, other: Self) -> Self {
        let rank = |g: &Self| (!g.about.external_ids.is_empty(), g.grabs.imported.is_some());
        let (keep, gone) = if rank(&other) > rank(&self) { (other, self) } else { (self, other) };
        let mut asked_as = keep.asked_as.clone();
        for id in gone.asked_as.into_iter().chain([gone.id]) {
            if id != keep.id && !asked_as.contains(&id) {
                asked_as.push(id);
            }
        }
        let mut grabs = keep.grabs;
        for from in gone.grabs.grabbed_from {
            grabs.grabbed_from(from);
        }
        grabs.imported = grabs.imported.or(gone.grabs.imported);
        for blocked in gone.grabs.blocklist {
            if !grabs.blocks(&blocked.release) {
                grabs.blocklist.push(blocked);
            }
        }
        let mut about = keep.about;
        for (scheme, id) in gone.about.external_ids {
            about.external_ids.entry(scheme).or_insert(id);
        }
        let about = Described {
            year: about.year.or(gone.about.year),
            release_date: about.release_date.or(gone.about.release_date),
            overview: about.overview.or(gone.about.overview),
            art: about.art.or(gone.about.art),
            link: about.link.or(gone.about.link),
            rating: about.rating.or(gone.about.rating),
            genres: if about.genres.is_empty() { gone.about.genres } else { about.genres },
            aliases: if about.aliases.is_empty() { gone.about.aliases } else { about.aliases },
            ..about
        };
        GameRecord {
            about,
            asked_as,
            quality_profile: if keep.quality_profile.is_empty() { gone.quality_profile } else { keep.quality_profile },
            quality: keep.quality.or(gone.quality),
            crc32: keep.crc32.or(gone.crc32),
            sha1: keep.sha1.or(gone.sha1),
            file_path: keep.file_path.or(gone.file_path),
            files: if keep.files.is_empty() { gone.files } else { keep.files },
            size_bytes: keep.size_bytes.or(gone.size_bytes),
            asset_types: if keep.asset_types.is_empty() { gone.asset_types } else { keep.asset_types },
            file_modified: keep.file_modified.or(gone.file_modified),
            dat_match: keep.dat_match.or(gone.dat_match),
            grabs,
            ..keep
        }
    }
}

/// A game's id, the same whichever way it comes in (a request, a scan, a
/// download, an import): its platform's, then by its IGDB id, else its
/// title and year ([`palantarr_manager::title_id`]).
pub fn game_id(platform: &str, about: &Described) -> String {
    let by = [(palantarr_titles::scheme::IGDB, "igdb-")];
    let id = palantarr_manager::title_id(&about.external_ids, &by, &about.title, about.year, "game");
    format!("{platform}-{id}")
}

/// `rec` and those of the games among `kept` holding the file at `path` (in
/// the library) that may be it ([`GameRecord::may_be`]) as the one game they
/// are ([`GameRecord::merged`]); and the ids of those it isn't, to be
/// deleted once it's kept.
pub(crate) fn one_holding(rec: GameRecord, kept: &[GameRecord], path: &str) -> (GameRecord, Vec<String>) {
    let others: Vec<&GameRecord> =
        kept.iter().filter(|g| g.id != rec.id && g.file_path.as_deref() == Some(path) && rec.may_be(g)).collect();
    let mut ids: Vec<String> = others.iter().map(|g| g.id.clone()).collect();
    ids.push(rec.id.clone());
    let one = others.into_iter().cloned().fold(rec, GameRecord::merged);
    ids.retain(|id| *id != one.id);
    (one, ids)
}

/// What a game's file at `path` is beside the game itself, as its
/// extension or a tag of its name says: a `patch`, an `update`, a `dlc`
/// or a `manual`. None for the game.
pub fn file_kind(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    if ["ips", "bps", "ups", "xdelta", "aps", "ppf"].contains(&ext) {
        return Some("patch");
    }
    if ext == "pdf" {
        return Some("manual");
    }
    // The words inside its name's (…) and […] tags.
    let tagged: Vec<&str> = name
        .split(['(', '['])
        .skip(1)
        .filter_map(|t| t.split([')', ']']).next())
        .flat_map(|t| t.split([' ', ',']))
        .collect();
    let has = |words: &[&str]| tagged.iter().any(|w| words.contains(w));
    match () {
        _ if has(&["update", "upd"]) => Some("update"),
        _ if has(&["dlc", "add-on", "addon"]) => Some("dlc"),
        _ if has(&["patch"]) => Some("patch"),
        _ if has(&["manual"]) => Some("manual"),
        _ => None,
    }
}

/// The version a file's name tags it with, as an update's is (`[v65536]`),
/// a game's own 0.
pub(crate) fn version(path: &str) -> Option<u64> {
    let tags = path.rsplit(['/', '\\']).next()?.split('[').skip(1).filter_map(|t| t.split(']').next());
    tags.filter_map(|t| t.strip_prefix(['v', 'V'])?.parse().ok()).last()
}
