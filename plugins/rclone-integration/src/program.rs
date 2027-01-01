//! rclone itself: the server fetches its release once an admin approved it
//! ([`files`]), pinned by its digest, and it's unpacked here to be run.

use std::{
    io::{Cursor, Read as _},
    path::{Path, PathBuf},
    time::Duration,
};

use palantarr_sdk::{
    FileSet, SetFile, SetFileState,
    runtime::{Host, PluginError, blocking, host},
};

/// What an admin approves: `fetches.rclone`.
pub const PROGRAM: &str = "rclone";
pub const VERSION: &str = "1.76.1";
/// Each processor's, as rclone names it, its release's digest and size.
const PINS: [(&str, &str, u64); 2] = [
    ("amd64", "76e009a1d5d9325eeec3f9e0f6140c48f7b06a8cc66cec4d8ce8f1024ffa6c31", 31_742_532),
    ("arm64", "3eef4b7ed3f71f9d8c37ab63939caafb35f61441819bb91c53b4ce5c1181c698", 28_776_577),
];
/// The most its executable may be, unpacked.
const UNPACKED_MAX: u64 = 192 << 20;
/// How long a storage opened waits for it to be fetched: past that, it says
/// how far it is.
const FETCHED_WITHIN: Duration = Duration::from_secs(90);

fn path(arch: &str) -> String {
    format!("v{VERSION}/linux-{arch}.zip")
}

/// The release, pinned.
pub fn files() -> FileSet {
    let release = |(arch, sha256, size): (&str, &str, u64)| SetFile {
        path: path(arch),
        url: format!("https://downloads.rclone.org/v{VERSION}/rclone-v{VERSION}-linux-{arch}.zip"),
        sha256: sha256.into(),
        size,
    };
    FileSet::new(PROGRAM, "Copies users' own data to the storage each of them linked", PINS.map(release))
}

/// The release for this machine.
fn mine() -> Result<String, String> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => return Err(format!("rclone isn't pinned for this machine's processor ({other})")),
    };
    if cfg!(target_os = "linux") { Ok(path(arch)) } else { Err("rclone runs in this plugin's container only".into()) }
}

/// What a user is told of it while it's `state`: none once it's there.
fn waiting(state: &SetFileState) -> Option<String> {
    let mb = |bytes: u64| bytes / (1 << 20);
    match state {
        SetFileState { held: true, .. } => None,
        SetFileState { failed: Some(why), .. } => {
            Some(format!("rclone couldn't be fetched, and is tried again: {why}"))
        }
        SetFileState { got, size, .. } => {
            Some(format!("rclone is being fetched: {} of {} MB. Look again in a moment.", mb(*got), mb(*size)))
        }
    }
}

fn server() -> Result<Host, PluginError> {
    host().ok_or_else(|| PluginError::Upstream("no server to fetch rclone".into()))
}

/// Why rclone can't be used yet, as a user reads it; fetched if it's
/// approved and isn't here.
pub async fn not_ready() -> Result<Option<String>, PluginError> {
    let path = match mine() {
        Ok(path) => path,
        Err(why) => return Ok(Some(why)),
    };
    match server()?.fetch_set_file(PROGRAM, &path).await.map_err(PluginError::from) {
        Ok(state) => Ok(waiting(&state)),
        Err(PluginError::PermissionDenied { .. }) => {
            Ok(Some("An admin hasn't approved rclone yet (Plugins, rclone).".into()))
        }
        Err(e) => Err(e),
    }
}

/// Waits until it's fetched: refused if an admin hasn't approved it, or no
/// longer does.
pub async fn fetched() -> Result<(), PluginError> {
    let began = std::time::Instant::now();
    while let Some(why) = not_ready().await? {
        let fetching = why.starts_with("rclone is being");
        if !fetching || began.elapsed() > FETCHED_WITHIN {
            return Err(PluginError::Upstream(why));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

/// The executable, unpacked into `folder`.
pub async fn unpacked(folder: PathBuf) -> Result<PathBuf, PluginError> {
    let path = mine().map_err(PluginError::Upstream)?;
    let zip = server()?.set_file(PROGRAM, &path).await?;
    let zip = zip.ok_or_else(|| PluginError::Upstream("rclone isn't fetched yet: try again".into()))?;
    let put = blocking(move || unpack(zip, &folder)).await.map_err(PluginError::upstream)?;
    put.map_err(|e| PluginError::Upstream(format!("rclone can't be unpacked: {e}")))
}

fn unpack(zip: Vec<u8>, folder: &Path) -> std::io::Result<PathBuf> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).map_err(std::io::Error::other)?;
    let is_it = |name: &str| name.split('/').nth(1) == Some("rclone");
    let count = zip.len();
    let found = (0..count).find(|i| zip.by_index(*i).is_ok_and(|f| f.name().is_ok_and(|n| is_it(&n))));
    let found = found.ok_or_else(|| std::io::Error::other("its release has no rclone in it"))?;
    let member = zip.by_index(found).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(folder)?;
    let (new, at) = (folder.join("rclone.new"), folder.join("rclone"));
    let mut file = std::fs::File::create(&new)?;
    std::io::copy(&mut member.take(UNPACKED_MAX), &mut file)?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    drop(file);
    std::fs::rename(&new, &at)?;
    Ok(at)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn its_release_is_pinned_for_each_processor() {
        let p = files();
        assert_eq!(p.files.len(), 2);
        assert!(p.files.iter().all(|f| f.url.contains(VERSION) && f.sha256.len() == 64), "{p:?}");
    }

    #[test]
    fn a_user_is_told_how_far_it_is() {
        let state = SetFileState { got: 12 << 20, size: 30 << 20, fetching: true, ..Default::default() };
        assert!(waiting(&state).unwrap().contains("12 of 30 MB"));
        let failed = SetFileState { failed: Some("no route".into()), ..Default::default() };
        assert!(waiting(&failed).unwrap().contains("no route"));
        assert_eq!(waiting(&SetFileState { held: true, ..Default::default() }), None);
    }

    #[test]
    fn only_the_program_is_taken_out_of_its_release() {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        for (name, bytes) in [("rclone-v1/README.txt", "read"), ("rclone-v1/rclone", "run")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        let folder = std::env::temp_dir().join(format!("palantarr-rclone-{}", std::process::id()));
        let at = unpack(zip.finish().unwrap().into_inner(), &folder).unwrap();
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "run");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(unpack(b"not a zip".to_vec(), &folder).is_err());
    }
}
