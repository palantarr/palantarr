//! The cores that play a system: the server fetches them once an admin
//! approved the set ([`set`]), each when a game first needs it.
//! `cores.txt` pins every one of EmulatorJS's builds: its SHA-256, its size
//! and its path in EmulatorJS's own release.
//!
//! A core comes as a 7z archive. It's served as a ZIP, which the browser
//! unpacks itself.

use std::{
    io::{Cursor, Read, Write},
    sync::{Arc, Mutex},
};

use palantarr_sdk::{
    AppRequest, FileSet, SetFile,
    runtime::{PluginError, UiFile, blocking, host},
    sync::Locked as _,
};
use serde_json::Value;
use sevenz_rust2::{BlockDecoder, Password};

/// What an admin approves: `fetches.cores`.
pub const SET: &str = "cores";
const RELEASE: &str = "https://cdn.emulatorjs.org/4.2.3/data/";
const PINS: &str = include_str!("../cores.txt");
/// What a 7z archive starts with.
const SEVEN_Z: &[u8] = b"7z\xBC\xAF\x27\x1C";
/// The most memory unpacking one may take, in KiB: past the largest's 24
/// MiB, within what a call of the plugin's module has.
const MEMORY_KB: usize = 32 * 1024;

/// The cores, pinned.
pub fn set() -> FileSet {
    FileSet::new(SET, "Plays the games: each system has an emulator core of its own", files())
}

fn files() -> impl Iterator<Item = SetFile> {
    PINS.lines().filter_map(|line| {
        let mut said = line.split(' ');
        let (sha256, size, path) = (said.next()?, said.next()?.parse().ok()?, said.next()?);
        Some(SetFile { path: path.into(), url: format!("{RELEASE}{path}"), sha256: sha256.into(), size })
    })
}

/// The files `core` is: its report, and each build of it, those with threads
/// only where it has no others.
pub fn of(core: &str) -> Vec<String> {
    let pinned = |path: &String| files().any(|f| f.path == *path);
    let builds = |of: &str| -> Vec<String> {
        ["legacy-wasm", "wasm"]
            .map(|build| format!("cores/{core}{of}-{build}.data"))
            .into_iter()
            .filter(pinned)
            .collect()
    };
    let plain = builds("");
    let builds = if plain.is_empty() { builds("-thread") } else { plain };
    [format!("cores/reports/{core}.json")].into_iter().filter(pinned).chain(builds).collect()
}

/// `GET {path}`: how much there is of `path` (`cores/<file>`); `POST`,
/// fetches it too.
pub async fn call(path: &str, req: &AppRequest) -> Result<Value, PluginError> {
    let host = host().ok_or_else(|| PluginError::Upstream("no server to fetch a core".into()))?;
    let state = match req.method.as_str() {
        "GET" => host.set_file_state(SET, path).await?,
        "POST" => host.fetch_set_file(SET, path).await?,
        _ => return Err(PluginError::BadRequest("a core is only read or fetched".into())),
    };
    serde_json::to_value(state).map_err(PluginError::upstream)
}

/// The last core served, by its path.
static LAST: Mutex<Option<Ready>> = Mutex::new(None);

/// A core's path, and it as it's served.
type Ready = (String, Arc<[u8]>);

/// Whether the core `path` is fetched. Asked each time, though it's at hand:
/// the set may have been revoked.
async fn held(path: &str) -> Result<bool, PluginError> {
    match host() {
        Some(host) if files().any(|f| f.path == path) => Ok(host.set_file_state(SET, path).await?.held),
        _ => Ok(false),
    }
}

/// The tag of a core fetched: of its pinned digest, and of how it's served.
/// The browser asks whether its own is still it each time a game opens, and
/// unpacking one to say so takes a second.
pub async fn tag(path: &str) -> Result<Option<String>, PluginError> {
    let pinned = files().find(|f| f.path == path).map(|f| format!("\"zip:{}\"", f.sha256));
    Ok(if held(path).await? { pinned } else { None })
}

/// A core fetched, as the screen reads it; none that isn't.
pub async fn served(path: &str) -> Result<Option<UiFile>, PluginError> {
    let (Some(host), Some(tag)) = (host(), tag(path).await?) else { return Ok(None) };
    let last = LAST.locked().clone().filter(|(of, _)| of == path);
    let bytes = if let Some((_, bytes)) = last {
        bytes
    } else {
        let Some(fetched) = host.set_file(SET, path).await? else { return Ok(None) };
        let ready: Arc<[u8]> = blocking(move || zipped(fetched))
            .await
            .map_err(PluginError::upstream)?
            .map_err(|e| PluginError::Upstream(format!("{path} can't be unpacked: {e}")))?
            .into();
        *LAST.locked() = Some((path.to_owned(), ready.clone()));
        ready
    };
    Ok(Some(UiFile { tag: Some(tag), ..crate::data_type(path, bytes.to_vec()) }))
}

/// A 7z archive as a ZIP; anything else as it is.
fn zipped(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(SEVEN_Z) {
        return Ok(bytes);
    }
    let said = |e: sevenz_rust2::Error| e.to_string();
    let mut from = Cursor::new(bytes);
    let password = Password::empty();
    let archive = sevenz_rust2::Archive::read_with_memory_limit(&mut from, &password, MEMORY_KB).map_err(said)?;
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for block in 0..archive.blocks.len() {
        BlockDecoder::new_with_memory_limit(1, MEMORY_KB, block, &archive, &password, &mut from)
            .for_each_entries(&mut |entry, body: &mut dyn Read| {
                if !entry.is_directory {
                    let kept = zip::write::SimpleFileOptions::default();
                    zip.start_file(entry.name.replace('\\', "/"), kept).map_err(std::io::Error::other)?;
                    std::io::copy(body, &mut zip)?;
                    zip.flush()?;
                }
                Ok(true)
            })
            .map_err(said)?;
    }
    zip.finish().map(Cursor::into_inner).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_core_is_pinned() {
        assert_eq!(files().count(), PINS.lines().count());
        assert!(files().all(|f| f.path.starts_with("cores/") && f.size > 0));
    }

    #[test]
    fn a_core_is_served_as_a_zip_of_the_same_files() {
        let mut packed = sevenz_rust2::ArchiveWriter::new(Cursor::new(vec![])).unwrap();
        let held: [(&str, Vec<u8>); 3] = [
            ("core.json", b"{}".to_vec()),
            ("a_libretro.wasm", (0..200_000_u32).map(|i| (i % 251) as u8).collect()),
            ("license.txt", b"as you like".to_vec()),
        ];
        for (name, bytes) in &held {
            packed.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(bytes.as_slice())).unwrap();
        }
        let ready = zipped(packed.finish().unwrap().into_inner()).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(ready)).unwrap();
        assert_eq!(zip.len(), held.len());
        for (name, bytes) in &held {
            let mut read = vec![];
            zip.by_name(name).unwrap().read_to_end(&mut read).unwrap();
            assert!(read == *bytes, "{name}");
        }
    }

    #[test]
    fn a_zip_is_served_as_it_is_and_a_broken_archive_says_so() {
        assert_eq!(zipped(b"PK\x03\x04rest".to_vec()).unwrap(), b"PK\x03\x04rest");
        assert!(zipped([SEVEN_Z, b"nothing like one"].concat()).is_err());
    }
}
