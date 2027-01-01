//! Programs a launcher's server fetches itself: where an admin approves a
//! plugin's program without giving its path, and the program declares a
//! download for this machine ([`ProgramSource`]), the server fetches that
//! file from the public internet, checks its size and SHA-256 against the
//! declared, unpacks the program from it where it's an archive
//! (`crate::program_archives`), and keeps it in its own folder by plugin
//! and program. Never on its own: only as an admin approves it
//! (`crate::programs::approval`).

use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

use palantarr_sdk::{ArchiveKind, ProgramSource, SET_FILE_MAX_BYTES, disk::discard};
use sha2::{Digest, Sha256};

/// The most a program's download may be, where it declares no size.
pub const PROGRAM_MAX: u64 = SET_FILE_MAX_BYTES;
/// How long a program's download may take.
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// This machine, as a [`ProgramSource`] names one: its `os` and `arch`.
pub fn this_machine() -> (&'static str, &'static str) {
    (std::env::consts::OS, std::env::consts::ARCH)
}

/// Where `plugin`'s `program`, fetched from `source`, is kept in `dir`: a
/// folder for the plugin and one for the program, the file named as its
/// URL names it, or its archive's member (the program's name, if that's
/// nothing that can be a file's name).
pub fn kept_at(dir: &Path, plugin: &str, program: &str, source: &ProgramSource) -> PathBuf {
    let path = source.member.as_deref().unwrap_or_else(|| source.url.split(['?', '#']).next().unwrap_or_default());
    let named = path.rsplit('/').next().unwrap_or_default();
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let file = if named.is_empty() || named.starts_with('.') || !named.chars().all(fits) { program } else { named };
    dir.join(plugin).join(program).join(file)
}

/// The SHA-256 of the file at `at`.
pub(crate) fn sha256_of(at: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(at)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}

/// Whether the file at `at` is there with this `sha256`: one that can't be
/// read is said, and isn't.
fn is_kept(at: &Path, sha256: &str) -> bool {
    match sha256_of(at) {
        Ok(is) => is == sha256,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %at.display(), error = %e, "a program kept here can't be read: fetched again");
            }
            false
        }
    }
}

/// What [`fetch`] got: the download's size, and the size of the file kept
/// (the same, or its archive's member).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub size: u64,
    pub kept: u64,
}

/// Fetches `source` with `http` to `at`: written beside it, and moved there
/// only once it's whole, its size and SHA-256 the declared, and where it's
/// an archive its member unpacked (the archive then removed); nothing is
/// left on a failure. A program's own file already at `at` with that
/// SHA-256 is kept, not fetched again (an archive's member is fetched
/// again: its SHA-256 is the archive's). What it got, or why not.
pub async fn fetch(http: &reqwest::Client, source: &ProgramSource, at: &Path) -> Result<Fetched, String> {
    let archive = match (&source.member, source.archive()) {
        (None, _) => None,
        (Some(member), Some(kind)) => Some((member.clone(), kind)),
        (Some(_), None) => return Err(format!("{} isn't a .zip, .tar.xz or .tar.gz", source.url)),
    };
    if archive.is_none() && is_kept(at, &source.sha256) {
        let size =
            std::fs::metadata(at).map(|m| m.len()).map_err(|e| format!("{} can't be read: {e}", at.display()))?;
        return Ok(Fetched { size, kept: size });
    }
    let folder = at.parent().ok_or_else(|| format!("{} has no folder", at.display()))?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{} can't be made: {e}", folder.display()))?;
    let part = beside(at);
    let got = match download(http, Pin::of(source), &part, &|_| {}).await {
        Ok(size) => keep(&part, archive, size, at).await,
        Err(why) => Err(why),
    };
    discard(&part);
    got
}

/// A file beside `at` to write before it's whole.
pub(crate) fn beside(at: &Path) -> PathBuf {
    at.with_file_name(format!(".{}.part", crate::grants::token()))
}

/// The download at `part`, `size` bytes, kept at `at`, runnable: itself,
/// or its archive's member unpacked.
async fn keep(part: &Path, archive: Option<(String, ArchiveKind)>, size: u64, at: &Path) -> Result<Fetched, String> {
    let (file, kept) = match archive {
        None => (part.to_owned(), size),
        Some((member, kind)) => {
            let (from, program) = (part.to_owned(), beside(at));
            let to = program.clone();
            let unpacked = move || crate::program_archives::unpack(&from, kind, &member, &to, PROGRAM_MAX);
            let kept = tokio::task::spawn_blocking(unpacked)
                .await
                .unwrap_or_else(|e| Err(format!("it wasn't unpacked: {e}")))?;
            (program, kept)
        }
    };
    let moved = executable(&file)
        .and_then(|()| std::fs::rename(&file, at).map_err(|e| format!("{} can't be kept: {e}", at.display())));
    if moved.is_err() {
        discard(&file);
    }
    moved.map(|()| Fetched { size, kept })
}

/// A file as declared: where it is, and what it must be.
#[derive(Clone, Copy)]
pub(crate) struct Pin<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
    pub size: Option<u64>,
}

impl<'a> Pin<'a> {
    fn of(source: &'a ProgramSource) -> Self {
        Pin { url: &source.url, sha256: &source.sha256, size: source.size }
    }
}

/// Writes `source` to `to`, held to its declared size (or
/// [`PROGRAM_MAX`]) and checked against its SHA-256: its size. `got` is
/// told how much of it there is, as it comes.
pub(crate) async fn download(
    http: &reqwest::Client,
    source: Pin<'_>,
    to: &Path,
    got: &(dyn Fn(u64) + Sync),
) -> Result<u64, String> {
    if let Some(size) = source.size.filter(|size| *size > PROGRAM_MAX) {
        return Err(format!("it says it's {size} bytes, past the {PROGRAM_MAX} a program may be"));
    }
    let resp = http.get(source.url).timeout(FETCH_TIMEOUT).send().await.map_err(failed)?;
    if !resp.status().is_success() {
        return Err(format!("it couldn't be fetched: its source answered {}", resp.status()));
    }
    taken(resp, source, to, got).await
}

fn failed(e: reqwest::Error) -> String {
    format!("it couldn't be fetched: {}", crate::body::unanswered(e))
}

/// [`download`]'s answer, `resp`, written and checked as it says.
pub(crate) async fn taken(
    mut resp: reqwest::Response,
    source: Pin<'_>,
    to: &Path,
    got: &(dyn Fn(u64) + Sync),
) -> Result<u64, String> {
    let max = source.size.unwrap_or(PROGRAM_MAX);
    let mut file = std::fs::File::create(to).map_err(|e| format!("{} can't be written: {e}", to.display()))?;
    let (mut hash, mut size) = (Sha256::new(), 0u64);
    while let Some(chunk) = resp.chunk().await.map_err(failed)? {
        size += chunk.len() as u64;
        if size > max {
            return Err(format!("it's more than the {max} bytes it should be"));
        }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|e| format!("{} can't be written: {e}", to.display()))?;
        got(size);
    }
    file.sync_all().map_err(|e| format!("{} can't be written: {e}", to.display()))?;
    if source.size.is_some_and(|declared| declared != size) {
        return Err(format!("it's {size} bytes, not the {max} it should be"));
    }
    let sha256 = hex::encode(hash.finalize());
    if sha256 != source.sha256 {
        return Err(format!(
            "its SHA-256 is {sha256}, not the {} declared: it isn't the file the plugin names",
            source.sha256
        ));
    }
    Ok(size)
}

/// Lets `at` be run: its mode.
#[cfg(unix)]
fn executable(at: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{} can't be made runnable: {e}", at.display()))
}

/// Lets `at` be run: on Windows, any file may be.
#[cfg(not(unix))]
fn executable(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{Router, routing::get};
    use palantarr_sdk::testing::TempDir;

    use super::*;

    const TOOL: &[u8] = b"a program's bytes";

    /// A server of `TOOL` at `/dl/tool.exe`, and how often it was asked.
    async fn serving() -> (String, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let app = Router::new()
            .route(
                "/dl/tool.exe",
                get(move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    async { TOOL }
                }),
            )
            .route("/dl/gone", get(|| async { axum::http::StatusCode::NOT_FOUND }));
        (palantarr_sdk::testing::serve(app).await, asked)
    }

    fn source(url: String, sha256: &str, size: Option<u64>) -> ProgramSource {
        let (os, arch) = this_machine();
        ProgramSource { os: os.into(), arch: arch.into(), url, sha256: sha256.into(), size, member: None }
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    /// What's in `dir`, every file under it.
    fn files(dir: &Path) -> Vec<PathBuf> {
        let mut found = vec![];
        let mut todo = vec![dir.to_owned()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                if e.path().is_dir() { todo.push(e.path()) } else { found.push(e.path()) }
            }
        }
        found
    }

    #[test]
    fn a_download_is_kept_by_plugin_and_program_named_as_its_url_names_it() {
        let dir = Path::new("/data/programs");
        let at = |url: &str| kept_at(dir, "fetcher", "tool", &source(url.into(), "", None));
        assert_eq!(at("https://tools.example/v1/tool.exe?x=1"), dir.join("fetcher").join("tool").join("tool.exe"));
        for odd in
            ["https://tools.example/", "https://tools.example/..", "https://tools.example/a%20b", "https://x/.env"]
        {
            assert_eq!(at(odd), dir.join("fetcher").join("tool").join("tool"), "{odd}");
        }
    }

    #[test]
    fn a_programs_member_is_kept_named_as_the_member_names_it() {
        let dir = Path::new("/data/programs");
        let packed = ProgramSource {
            member: Some("tool-1/bin/tool.exe".into()),
            ..source("https://tools.example/tool-1-win.zip".into(), "", None)
        };
        assert_eq!(kept_at(dir, "fetcher", "tool", &packed), dir.join("fetcher").join("tool").join("tool.exe"));
    }

    #[tokio::test]
    async fn an_archives_member_is_unpacked_and_kept_alone_runnable() {
        use crate::program_archives::testing::{Entry, zip};
        let packed = zip(&[Entry::File("tool-1/README", b"read me"), Entry::File("tool-1/bin/tool", TOOL)]);
        let served = packed.clone();
        let app = Router::new().route("/dl/tool-1.zip", get(move || async move { served.clone() }));
        let url = palantarr_sdk::testing::serve(app).await;
        let dir = TempDir::new("program-member");
        let s = ProgramSource {
            member: Some("tool-1/bin/tool".into()),
            ..source(format!("{url}/dl/tool-1.zip"), &sha(&packed), Some(packed.len() as u64))
        };
        let at = kept_at(dir.path(), "p", "tool", &s);
        let got = fetch(&reqwest::Client::new(), &s, &at).await;
        assert_eq!(got, Ok(Fetched { size: packed.len() as u64, kept: TOOL.len() as u64 }));
        assert_eq!(std::fs::read(&at).unwrap(), TOOL);
        assert_eq!(files(dir.path()), std::slice::from_ref(&at), "the member alone, no archive left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // A member it doesn't hold: refused, nothing kept.
        let missing = ProgramSource { member: Some("tool-1/bin/other".into()), ..s.clone() };
        let why = fetch(&reqwest::Client::new(), &missing, &dir.path().join("other")).await.unwrap_err();
        assert!(why.contains("tool-1/bin/other isn't in it"), "{why}");
        assert_eq!(files(dir.path()), std::slice::from_ref(&at));
    }

    #[tokio::test]
    async fn a_download_is_kept_once_its_size_and_sha256_are_the_declared() {
        let (url, asked) = serving().await;
        let dir = TempDir::new("program-fetch");
        let at = dir.path().join("p").join("tool").join("tool.exe");
        let s = source(format!("{url}/dl/tool.exe"), &sha(TOOL), Some(TOOL.len() as u64));
        assert_eq!(fetch(&reqwest::Client::new(), &s, &at).await.map(|f| f.kept), Ok(TOOL.len() as u64));
        assert_eq!(std::fs::read(&at).unwrap(), TOOL);
        assert_eq!(files(dir.path()), std::slice::from_ref(&at), "nothing else left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // Kept: not fetched again.
        assert_eq!(fetch(&reqwest::Client::new(), &s, &at).await.map(|f| f.kept), Ok(TOOL.len() as u64));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_download_whose_sha256_differs_is_refused_and_nothing_kept() {
        let (url, _) = serving().await;
        let dir = TempDir::new("program-mismatch");
        let at = dir.path().join("tool.exe");
        let s = source(format!("{url}/dl/tool.exe"), &sha(b"another program"), None);
        let why = fetch(&reqwest::Client::new(), &s, &at).await.unwrap_err();
        assert!(why.contains(&format!("its SHA-256 is {}", sha(TOOL))) && why.contains("not the"), "{why}");
        assert!(files(dir.path()).is_empty(), "{:?}", files(dir.path()));
    }

    #[tokio::test]
    async fn a_download_of_another_size_than_declared_is_refused() {
        let (url, _) = serving().await;
        let dir = TempDir::new("program-size");
        let at = dir.path().join("tool.exe");
        for size in [TOOL.len() as u64 - 1, TOOL.len() as u64 + 1, PROGRAM_MAX + 1] {
            let s = source(format!("{url}/dl/tool.exe"), &sha(TOOL), Some(size));
            let why = fetch(&reqwest::Client::new(), &s, &at).await.unwrap_err();
            assert!(why.contains("bytes"), "{size}: {why}");
        }
        assert!(files(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn a_download_that_fails_says_why() {
        let (url, _) = serving().await;
        let dir = TempDir::new("program-gone");
        let s = source(format!("{url}/dl/gone"), &sha(TOOL), None);
        let why = fetch(&reqwest::Client::new(), &s, &dir.path().join("t")).await.unwrap_err();
        assert!(why.contains("answered 404"), "{why}");
        assert!(files(dir.path()).is_empty());
    }
}
