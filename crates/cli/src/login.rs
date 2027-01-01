//! The CLI's own logins (signed in by the device flow,
//! [`palantarr_device_login`]), kept per server in one file, readable only
//! by the user.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use palantarr_device_login::Login;

/// Where logins are kept: `palantarr/cli-logins.json` in the user's config
/// directory.
pub fn store_path() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        env("APPDATA")?
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
    };
    Some(dir.join("palantarr").join("cli-logins.json"))
}

/// The logins kept at `path`: none when there's no file; one that isn't
/// logins is an error, never read as none (and then overwritten).
fn read_all(path: &Path) -> Result<BTreeMap<String, Login>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    serde_json::from_str(&text)
        .map_err(|e| format!("{} isn't palantarr's logins ({e}): fix or remove it", path.display()))
}

/// Writes the logins to a new file beside `path`, only the user's from the
/// start (mode `0600` on Unix), then puts it in `path`'s place: never a
/// moment readable by others, nor half written.
fn write_all(path: &Path, all: &BTreeMap<String, Login>) -> Result<(), String> {
    use std::io::Write as _;
    let dir = path.parent().ok_or_else(|| format!("{} has no folder", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
    let file_name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let next = dir.join(format!(".{file_name}.{}", std::process::id()));
    // A stale one (a write cut short) would keep its mode: made anew.
    // told: one that can't be removed fails the making.
    let _ = std::fs::remove_file(&next);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let written =
        opts.open(&next).and_then(|mut f| f.write_all(text.as_bytes())).and_then(|()| std::fs::rename(&next, path));
    written.map_err(|e| {
        let left = match std::fs::remove_file(&next) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                format!(" ({}, with your logins in it, couldn't be removed: {e})", next.display())
            }
            _ => String::new(),
        };
        format!("can't write {}: {e}{left}", path.display())
    })
}

/// The login kept for `server`.
pub fn kept(path: &Path, server: &str) -> Result<Option<Login>, String> {
    Ok(read_all(path)?.remove(server))
}

pub fn keep(path: &Path, server: &str, login: Login) -> Result<(), String> {
    let mut all = read_all(path)?;
    all.insert(server.to_owned(), login);
    write_all(path, &all)
}

/// Forgets `server`'s login; whether there was one.
pub fn forget(path: &Path, server: &str) -> Result<bool, String> {
    let mut all = read_all(path)?;
    let had = all.remove(server).is_some();
    if had {
        write_all(path, &all)?;
    }
    Ok(had)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logins_are_kept_per_server_and_forgotten() {
        let tmp = palantarr_sdk::testing::TempDir::new("cli-logins");
        let dir = tmp.path();
        let path = dir.join("cli-logins.json");
        let l =
            Login { issuer: "https://idp".into(), client_id: "c".into(), id_token: "t".into(), refresh_token: None };
        keep(&path, "https://a", l.clone()).unwrap();
        keep(&path, "https://b", Login { id_token: "u".into(), ..l.clone() }).unwrap();
        assert_eq!(kept(&path, "https://a"), Ok(Some(l)));
        assert!(forget(&path, "https://a").unwrap());
        assert!(!forget(&path, "https://a").unwrap());
        assert_eq!(kept(&path, "https://b").unwrap().unwrap().id_token, "u");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_isnt_logins_is_an_error_and_never_overwritten() {
        let tmp = palantarr_sdk::testing::TempDir::new("cli-logins-corrupt");
        let path = tmp.path().join("cli-logins.json");
        std::fs::write(&path, "{ not json").unwrap();
        let l =
            Login { issuer: "https://idp".into(), client_id: "c".into(), id_token: "t".into(), refresh_token: None };
        let err = keep(&path, "https://a", l).unwrap_err();
        assert!(err.contains("cli-logins.json"), "{err}");
        assert!(kept(&path, "https://a").is_err());
        assert!(forget(&path, "https://a").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_only_ever_the_users() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = palantarr_sdk::testing::TempDir::new("cli-logins-mode");
        let path = tmp.path().join("cli-logins.json");
        let l =
            Login { issuer: "https://idp".into(), client_id: "c".into(), id_token: "t".into(), refresh_token: None };
        keep(&path, "https://a", l.clone()).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        // One left open by something else is replaced by one that isn't.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        keep(&path, "https://b", l).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let names: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["cli-logins.json"], "nothing left beside it");
    }
}
