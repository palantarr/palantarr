//! A user's saves: what a game wrote on its memory card or the Wii's own
//! storage, and the states they saved, kept by palantarr as theirs and put
//! back in Dolphin's folder the next time they play it.
//!
//! A game's saves are one ZIP of the files Dolphin keeps, by their paths in
//! its folder; a state is its file. Each is a file kept for the user, named
//! by a document of its game's.

use std::{
    io::{Cursor, Read as _, Write as _},
    path::Path,
    time::SystemTime,
};

use palantarr_sdk::{
    BringDoc, BroughtDoc, CONFLICT_INFIX, FromPlugin, ItemRef, PlainFile, StoredDoc, USER_FILE_MAX_BYTES,
    USER_FILE_PART_BYTES, UserCollection, UserData, UserDocOf, UserFile, UserFileRefused, UserItem,
    runtime::{Expect, PluginError, PluginStore},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// A document a game, its saves; and one a state.
pub const SAVES: &str = "saves";
pub const STATES: &str = "states";

/// The most a game's saves unpack to.
const UNPACKED_MAX: u64 = 512 << 20;

pub fn collections() -> Vec<UserCollection> {
    [SAVES, STATES].map(|c| UserCollection::new(c).with_files()).into()
}

/// What's kept: a file, and the game's title to list it by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub file: UserFile,
    /// What Dolphin called it, a state's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The key of `item`'s saves.
pub fn key(item: &FromPlugin<ItemRef>) -> String {
    format!("{}:{}", item.plugin, item.item.item_id)
}

/// The key of a state of the game whose saves' is `game`.
pub fn slot_key(game: &str, slot: u8) -> String {
    format!("{game}:{slot}")
}

/// Whether the file at `path` in Dolphin's folder (its parts) is a game's
/// save: one on a GameCube card, or in a Wii title's own data. The console's
/// own title keeps its settings, which are Dolphin's to make.
fn is_save(path: &[&str]) -> bool {
    match path {
        ["GC", _, card, _] => card.starts_with("Card "),
        ["Wii", "title", kind, _, "data", _, ..] => *kind != "00000001",
        _ => false,
    }
}

fn files_in(root: &Path, under: &[&str], out: &mut Vec<String>) -> std::io::Result<()> {
    let at = under.iter().fold(root.to_owned(), |at, part| at.join(part));
    let entries = match std::fs::read_dir(&at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else { continue };
        let path: Vec<&str> = under.iter().copied().chain([name.as_str()]).collect();
        // Neither for a link: a game's saves are files.
        let is = entry.file_type()?;
        if is.is_dir() {
            files_in(root, &path, out)?;
        } else if is.is_file() && is_save(&path) {
            out.push(path.join("/"));
        }
    }
    Ok(())
}

fn paths(root: &Path) -> std::io::Result<Vec<String>> {
    let mut paths = vec![];
    for under in ["GC", "Wii"] {
        files_in(root, &[under], &mut paths)?;
    }
    paths.sort();
    Ok(paths)
}

/// The saves in Dolphin's folder `root` as they stand: each one's path, its
/// size and when it was written.
pub fn seen(root: &Path) -> Vec<(String, u64, Option<SystemTime>)> {
    let paths = paths(root).unwrap_or_default().into_iter();
    let stands = |p: String| {
        let m = std::fs::metadata(root.join(&p)).ok()?;
        Some((p, m.len(), m.modified().ok()))
    };
    paths.filter_map(stands).collect()
}

/// The saves in Dolphin's folder `root` as a ZIP, the same for the same
/// files; none, there are none.
pub fn packed(root: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let paths = paths(root)?;
    if paths.is_empty() {
        return Ok(None);
    }
    // No time in it: the same files are the same bytes.
    let plain = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for path in paths {
        let bytes = std::fs::read(root.join(&path))?;
        zip.start_file(path, plain).map_err(std::io::Error::other)?;
        zip.write_all(&bytes)?;
    }
    Ok(Some(zip.finish().map_err(std::io::Error::other)?.into_inner()))
}

/// Puts the saves of `zip` in Dolphin's folder `root`. The ZIP may be one a
/// user brought: only what a save's path is, is written.
pub fn unpacked(zip: Vec<u8>, root: &Path) -> std::io::Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).map_err(std::io::Error::other)?;
    let mut left = UNPACKED_MAX;
    for at in 0..zip.len() {
        let mut file = zip.by_index(at).map_err(std::io::Error::other)?;
        let name = file.name().map_err(std::io::Error::other)?.into_owned();
        let parts: Vec<&str> = name.split('/').collect();
        let plain = |p: &&str| !p.is_empty() && *p != "." && *p != ".." && !p.contains(['\\', '\0', ':']);
        if !file.is_file() || !parts.iter().all(plain) || !is_save(&parts) {
            tracing::warn!(name, "a file among a game's saves isn't one: left out");
            continue;
        }
        let mut bytes = vec![];
        let read = file.by_ref().take(left + 1).read_to_end(&mut bytes)? as u64;
        left = left.checked_sub(read).ok_or_else(|| std::io::Error::other("the saves are too large"))?;
        let to = root.join(&name);
        std::fs::create_dir_all(to.parent().unwrap_or(root))?;
        std::fs::write(to, bytes)?;
    }
    Ok(())
}

/// The bytes of the document `key` in `collection`; none, there's none.
pub async fn read(store: &PluginStore, collection: &str, key: &str) -> Result<Option<Vec<u8>>, PluginError> {
    let Some(doc) = store.get::<Kept>(collection, key).await? else { return Ok(None) };
    bytes_of(store, key, &doc.value.file).await.map(Some)
}

async fn bytes_of(store: &PluginStore, key: &str, file: &UserFile) -> Result<Vec<u8>, PluginError> {
    let mut bytes = vec![];
    while (bytes.len() as u64) < file.size {
        let part = store.file_part(&file.sha256, bytes.len() as u64, USER_FILE_PART_BYTES as u64).await?;
        match part {
            Some(part) if !part.is_empty() => bytes.extend(part),
            _ => return Err(PluginError::Upstream(format!("{key}'s bytes aren't all there"))),
        }
    }
    Ok(bytes)
}

/// Whether there's a state of this key.
pub async fn holds(store: &PluginStore, key: &str) -> Result<bool, PluginError> {
    Ok(store.get::<Kept>(STATES, key).await?.is_some())
}

/// A state: its file's name, and its bytes.
pub async fn state(store: &PluginStore, key: &str) -> Result<Option<(String, Vec<u8>)>, PluginError> {
    let Some(doc) = store.get::<Kept>(STATES, key).await? else { return Ok(None) };
    // It may have been brought by the user: a name, and no path.
    let name = doc.value.name.filter(|n| slot_of(n).is_some());
    let name = name.ok_or_else(|| PluginError::BadRequest("this saved state has no name Dolphin knows".into()))?;
    Ok(Some((name, bytes_of(store, key, &doc.value.file).await?)))
}

/// The slot of the state Dolphin calls `name` (`GZLE01.s03`).
pub fn slot_of(name: &str) -> Option<u8> {
    let (game, slot) = name.rsplit_once(".s")?;
    let plain = !game.is_empty() && !name.contains(['/', '\\', '\0', ':']);
    (plain && slot.len() == 2).then(|| slot.parse().ok())?
}

/// Keeps `bytes` as the document `key` of `collection`, over what's there.
pub async fn keep(
    store: &PluginStore,
    collection: &str,
    key: &str,
    (title, name): (Option<&str>, Option<&str>),
    bytes: &[u8],
) -> Result<(), PluginError> {
    let refused = |why: UserFileRefused| PluginError::BadRequest(why.to_string());
    let file = UserFile { sha256: hex::encode(Sha256::digest(bytes)), size: bytes.len() as u64 };
    if file.size > USER_FILE_MAX_BYTES {
        return Err(refused(UserFileRefused::TooLarge));
    }
    let mut state = store.file_state(&file).await?;
    while !state.held {
        let from = usize::try_from(state.got).unwrap_or(usize::MAX);
        let part = bytes.get(from..).unwrap_or_default();
        let part = &part[..part.len().min(USER_FILE_PART_BYTES)];
        let next = store.put_file_part(&file, state.got, part).await?.map_err(refused)?;
        if !next.held && next.got <= state.got {
            return Err(PluginError::Upstream("the server takes no more of a save".into()));
        }
        state = next;
    }
    let kept = Kept { file, name: name.map(str::to_owned), title: title.map(str::to_owned) };
    let written = store.put(collection, key, &kept, Expect::Any).await?;
    written.map(|_| ()).map_err(|_| PluginError::Upstream("another write came first".into()))
}

/// The game a key is of, and its slot, a state's.
fn game_of<'k>(collection: &str, key: &'k str) -> Option<(&'k str, Option<&'k str>)> {
    let of = key.split_once(CONFLICT_INFIX).map_or(key, |(of, _)| of);
    match collection {
        SAVES => Some((of, None)),
        STATES => of.rsplit_once(':').map(|(game, slot)| (game, Some(slot))),
        _ => None,
    }
}

/// The caller's documents, each as the file it is.
pub async fn take(store: &PluginStore) -> Result<UserData, PluginError> {
    let mut docs = vec![];
    for collection in [SAVES, STATES] {
        let kept = store.list_all::<Kept>(collection, "", None).await?;
        docs.extend(kept.into_iter().filter_map(|doc| said(collection, doc)));
    }
    Ok(UserData { docs, records: vec![] })
}

fn said(collection: &str, doc: StoredDoc<Kept>) -> Option<UserDocOf> {
    let (game, slot) = game_of(collection, &doc.key)?;
    let (plugin, item_id) = game.split_once(':')?;
    let title = doc.value.title.filter(|t| !t.trim().is_empty());
    let stem = title.clone().unwrap_or_else(|| item_id.to_owned());
    let when = doc.key.split_once(CONFLICT_INFIX).map(|(_, at)| format!(" ({at})")).unwrap_or_default();
    let name = match slot {
        None => format!("{stem}{when}.zip"),
        Some(slot) => format!("{stem} slot {slot}{when}.sav"),
    };
    let item = UserItem { plugin: plugin.into(), media_type: String::new(), item_id: item_id.into() };
    let plain = Some(PlainFile { name, field: None });
    Some(UserDocOf { collection: collection.into(), title, item: Some(item), plain, key: doc.key })
}

/// A document brought back, under its game's id here.
pub fn fit(doc: BringDoc) -> Result<BroughtDoc, PluginError> {
    let of = doc.key.clone();
    let brought = doc.rekeyed(|doc| game_of(&doc.collection, &doc.key).map(|(game, _)| game.len()));
    brought.ok_or_else(|| PluginError::BadRequest(format!("{of} isn't a game's")))
}

#[cfg(test)]
mod tests;
