//! Dolphin itself: Debian's package of it, in two files the server fetches
//! once an admin approved the set, unpacked here when a game first needs it.
//! What it runs on (its libraries, a screen) is in this plugin's image.

use std::path::{Path, PathBuf};

use palantarr_sdk::{
    FileSet, SetFile,
    runtime::{Host, PluginError},
};
use tokio::{process::Command, sync::Mutex};

/// What an admin approves: `fetches.dolphin`.
pub const SET: &str = "dolphin";
/// Its version, as Debian numbers it.
pub const VERSION: &str = "2503+dfsg-1+deb13u1";
/// The day's archive the image's own packages are from too (`Dockerfile`).
const ARCHIVE: &str = "https://snapshot.debian.org/archive/debian/20261219T223927Z/pool/main/d/dolphin-emu/";
/// The program, in what's unpacked.
pub const RUNS: &str = "usr/games/dolphin-emu-nogui";

/// How often the server is asked how a fetch is going.
const ASK_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

/// Each file: its name, size and SHA-256.
const FILES: [(&str, u64, &str); 2] = [
    (
        "dolphin-emu_2503+dfsg-1+deb13u1_amd64.deb",
        13_662_596,
        "e751db9d8b4cd1462050f977dfe8a0da0f64426ea349df45425d0e6f72cb82ff",
    ),
    (
        "dolphin-emu-data_2503+dfsg-1+deb13u1_all.deb",
        2_787_724,
        "859bd4fe3cc75750d15b2a33dcfa53fd91c9c219ebeada6f516f109642f292ec",
    ),
];

/// The package, pinned.
pub fn set() -> FileSet {
    let files = FILES.map(|(name, size, sha256)| SetFile {
        path: name.into(),
        url: format!("{ARCHIVE}{}", name.replace('+', "%2b")),
        sha256: sha256.into(),
        size,
    });
    FileSet::new(SET, format!("Plays the games: Dolphin {VERSION}, as Debian packages it"), files)
}

/// Dolphin unpacked in one folder, by whichever game needed it first.
pub struct Package {
    folder: PathBuf,
    one: Mutex<()>,
}

impl Package {
    pub fn new(folder: PathBuf) -> Self {
        Package { folder, one: Mutex::default() }
    }

    /// Its folder, fetched and unpacked if it isn't yet. The server is asked
    /// each time: the approval may have been taken back. `told` hears how far
    /// a fetch is, in bytes, and of how many.
    pub async fn ready<F: Future<Output = ()>>(
        &self,
        host: &Host,
        told: impl Fn(u64, u64) -> F,
    ) -> Result<PathBuf, PluginError> {
        fetched(host, told).await?;
        let _one = self.one.lock().await;
        let there = self.folder.join(VERSION);
        if !there.join(RUNS).is_file() {
            self.unpack(host, &there).await?;
        }
        Ok(there)
    }

    async fn unpack(&self, host: &Host, there: &Path) -> Result<(), PluginError> {
        let part = self.folder.join("part");
        let failed = |what: &str, e: std::io::Error| PluginError::Upstream(format!("Dolphin can't be {what}: {e}"));
        match tokio::fs::remove_dir_all(&part).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed("unpacked", e)),
            _ => {}
        }
        tokio::fs::create_dir_all(&part).await.map_err(|e| failed("unpacked", e))?;
        for (name, ..) in FILES {
            let bytes = host.set_file(SET, name).await?;
            let bytes = bytes.ok_or_else(|| PluginError::Upstream(format!("{name} isn't fetched any more")))?;
            let deb = self.folder.join("part.deb");
            tokio::fs::write(&deb, bytes).await.map_err(|e| failed("written", e))?;
            unpacked(&deb, &part).await?;
            tokio::fs::remove_file(&deb).await.map_err(|e| failed("unpacked", e))?;
        }
        tokio::fs::rename(&part, there).await.map_err(|e| failed("unpacked", e))
    }
}

/// Has the server fetch what it hasn't yet, and waits until it's all there.
async fn fetched<F: Future<Output = ()>>(host: &Host, told: impl Fn(u64, u64) -> F) -> Result<(), PluginError> {
    let total = FILES.iter().map(|f| f.1).sum();
    let mut asked = false;
    loop {
        let (mut got, mut held) = (0, true);
        for (name, ..) in FILES {
            let mut state = host.set_file_state(SET, name).await?;
            if !state.held && !state.fetching {
                if let Some(why) = state.failed.filter(|_| asked) {
                    return Err(PluginError::Upstream(format!("Dolphin couldn't be fetched: {why}")));
                }
                state = host.fetch_set_file(SET, name).await?;
            }
            got += state.got;
            held &= state.held;
        }
        if held {
            return Ok(());
        }
        asked = true;
        told(got, total).await;
        tokio::time::sleep(ASK_EVERY).await;
    }
}

/// Unpacks a package's files into `to`; none of its scripts are run.
async fn unpacked(deb: &Path, to: &Path) -> Result<(), PluginError> {
    let run = Command::new("dpkg-deb").arg("-x").arg(deb).arg(to).kill_on_drop(true).output().await;
    let run = run.map_err(|e| PluginError::Upstream(format!("Dolphin can't be unpacked: {e}")))?;
    if run.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&run.stderr);
    Err(PluginError::Upstream(format!("Dolphin can't be unpacked: {}", why.trim())))
}

/// Whether it's approved, and fetched yet: why not, in words.
pub async fn stands(host: &Host) -> Result<String, String> {
    let mut held = true;
    for (name, ..) in FILES {
        let state = host.set_file_state(SET, name).await.map_err(|e| format!("Dolphin can't be fetched: {e}"))?;
        held &= state.held;
    }
    Ok(match held {
        true => format!("Dolphin {VERSION} is here"),
        false => format!("Dolphin {VERSION} is fetched when the first game starts"),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use palantarr_sdk::{
        sync::Locked as _,
        testing::{FakeServer, TempDir},
    };

    use super::*;

    #[tokio::test]
    async fn it_waits_for_both_files_saying_how_far_the_fetch_is() {
        let server = FakeServer::start().await;
        FILES.iter().for_each(|(name, ..)| server.set_file(SET, name, b"bytes"));
        let (host, heard) = (server.host(), Mutex::new(vec![]));
        let told = |done, total| {
            heard.locked().push((done, total));
            FILES.iter().for_each(|(name, ..)| server.set_file_arrives(SET, name, None));
            std::future::ready(())
        };
        fetched(&host, told).await.unwrap();
        assert_eq!(*heard.locked(), [(0, FILES[0].1 + FILES[1].1)]);
    }

    #[tokio::test]
    async fn whether_its_approved_and_here_is_said() {
        let server = FakeServer::start().await;
        FILES.iter().for_each(|(name, ..)| server.set_file(SET, name, b"bytes"));
        let host = server.host();
        assert!(stands(&host).await.unwrap().ends_with("is fetched when the first game starts"));
        fetched_all(&server);
        assert_eq!(stands(&host).await.unwrap(), format!("Dolphin {VERSION} is here"));
        server.refuse_file_sets(true);
        assert!(stands(&host).await.unwrap_err().starts_with("Dolphin can't be fetched: "));
    }

    fn fetched_all(server: &FakeServer) {
        FILES.iter().for_each(|(name, ..)| server.set_file_arrives(SET, name, None));
    }

    async fn ready(server: &FakeServer, package: &Package) -> Result<PathBuf, PluginError> {
        package.ready(&server.host(), |_, _| std::future::ready(())).await
    }

    #[tokio::test]
    async fn what_isnt_a_package_is_never_taken_for_dolphin() {
        let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-broken"));
        FILES.iter().for_each(|(name, ..)| server.set_file(SET, name, b"no package"));
        fetched_all(&server);
        let package = Package::new(tmp.path().join("dolphin"));
        for _ in 0..2 {
            let why = ready(&server, &package).await.unwrap_err().to_string();
            assert!(why.contains("can't be unpacked"), "{why}");
            assert!(!tmp.path().join("dolphin").join(VERSION).exists());
        }
    }

    /// A package of `file`, made where Debian's own tool is.
    #[cfg(target_os = "linux")]
    fn deb(tmp: &Path, file: &str) -> Vec<u8> {
        let (root, to) = (tmp.join(file.replace('/', "-")), tmp.join("made.deb"));
        let control = "Package: a\nVersion: 1\nArchitecture: all\nMaintainer: a <a@example.com>\nDescription: a\n";
        for (at, text) in [("DEBIAN/control", control), (file, file)] {
            std::fs::create_dir_all(root.join(at).parent().unwrap()).unwrap();
            std::fs::write(root.join(at), text).unwrap();
        }
        let made = std::process::Command::new("dpkg-deb").arg("-b").arg(root).arg(&to).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        std::fs::read(to).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn both_files_are_unpacked_in_one_folder_once() {
        let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-unpacked"));
        let data = "usr/share/games/dolphin-emu/sys/codehandler.bin";
        server.set_file(SET, FILES[0].0, &deb(tmp.path(), RUNS));
        server.set_file(SET, FILES[1].0, &deb(tmp.path(), data));
        fetched_all(&server);
        let package = Package::new(tmp.path().join("dolphin"));
        let there = ready(&server, &package).await.unwrap();
        assert!(there.join(RUNS).is_file() && there.join(data).is_file());
        std::fs::write(there.join("mark"), "").unwrap();
        assert_eq!(ready(&server, &package).await.unwrap(), there);
        assert!(there.join("mark").exists(), "it's not unpacked again");
    }

    #[tokio::test]
    async fn a_fetch_that_fails_or_isnt_approved_says_why() {
        let server = FakeServer::start().await;
        FILES.iter().for_each(|(name, ..)| server.set_file(SET, name, b"bytes"));
        let host = server.host();
        let told = |_, _| {
            FILES.iter().for_each(|(name, ..)| server.set_file_arrives(SET, name, Some("not found")));
            std::future::ready(())
        };
        let failed = fetched(&host, told).await.unwrap_err();
        assert!(failed.to_string().contains("couldn't be fetched: not found"), "{failed}");
        server.refuse_file_sets(true);
        let refused = fetched(&host, |_, _| std::future::ready(())).await.unwrap_err();
        assert!(matches!(refused, PluginError::PermissionDenied { .. }), "{refused:?}");
    }
}
