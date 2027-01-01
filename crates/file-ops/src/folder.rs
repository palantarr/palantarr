//! A folder of the user's kept in step with something else: whether it's
//! this palantarr's to keep, and what's put in or taken out of it. Nothing
//! outside it is ever written, whatever a file is called.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{atomic_move, atomic_write, finish_staged, recycle_file, safe_join, steps::name_is_sound};

/// What everything palantarr keeps in such a folder for itself begins with.
const OURS: &str = ".palantarr-";
/// Where a file goes before another takes its place.
pub const RECYCLED: &str = ".palantarr-recycled";

/// Whether `path` in such a folder is palantarr's own, no file of the
/// user's, however a disk that ignores case finds it.
pub fn is_ours(path: &str) -> bool {
    path.split('/').any(|part| part.get(..OURS.len()).is_some_and(|p| p.eq_ignore_ascii_case(OURS)))
}

/// A folder opened: there, and this palantarr's.
#[derive(Clone, Debug)]
pub struct Opened {
    root: PathBuf,
}

impl Opened {
    /// The folder the user wrote as `folder`, claimed for the palantarr
    /// `id` if it's no one's yet: `marker`, a name of palantarr's own
    /// ([`is_ours`]) in it, says whose. Each plugin has its own, so two may
    /// keep one folder.
    pub fn claim(folder: &str, marker: &str, id: &str) -> Result<Opened, String> {
        let root = palantarr_sdk::local_path(folder);
        if !root.is_absolute() {
            return Err("it isn't a whole path".into());
        }
        if !root.is_dir() {
            return Err("there is no such folder on this device, or it can't be opened".into());
        }
        let at = safe_join(&root, Path::new(marker)).map_err(|e| e.to_string())?;
        match fs::read_to_string(&at) {
            Ok(owner) if owner.trim() == id => {}
            Ok(_) => {
                return Err(format!(
                    "another palantarr keeps this folder in step. If none does any more, delete {marker} in it and retry"
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                atomic_write(&at, id.as_bytes(), false).map_err(|e| format!("it can't be written in: {e}"))?;
            }
            Err(e) => return Err(format!("{marker} in it can't be read: {e}")),
        }
        Ok(Opened { root })
    }

    /// The user's `folder`, only to look in: whoever's it is, nothing is
    /// put in it.
    pub fn unclaimed(folder: &str) -> Opened {
        Opened { root: palantarr_sdk::local_path(folder) }
    }

    /// Whether the user's `folder` says a palantarr keeps it: one that did
    /// and doesn't is empty now, or another's in its place.
    pub fn is_claimed(folder: &str, marker: &str) -> bool {
        fs::symlink_metadata(palantarr_sdk::local_path(folder).join(marker)).is_ok()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `path` (`/` between its parts) is in it: refused if that
    /// leads out, by its name or by a link.
    pub fn at(&self, path: &str) -> Result<PathBuf, String> {
        if !name_is_sound(path) {
            return Err(format!("{path:?} isn't a name every system can hold"));
        }
        safe_join(&self.root, Path::new(path)).map_err(|e| e.to_string())
    }

    /// Puts the whole file `staged` at `path`; one there already goes to
    /// the recycle folder first, and only if `replacing` it.
    pub fn put(&self, staged: &str, path: &str, replacing: bool) -> Result<(), String> {
        let (from, to) = (self.at(staged)?, self.at(path)?);
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let recycled = match replacing && fs::symlink_metadata(&to).is_ok() {
            true => Some(self.recycle(path, |_| Ok(()))?),
            false => None,
        };
        finish_staged(&from, &to).map_err(|e| match recycled {
            // The old one goes back where it was.
            Some(old) => match atomic_move(&old, &to) {
                Ok(_) => e.to_string(),
                Err(back) => format!("{e}; the file that was there is in {RECYCLED}: {back}"),
            },
            None => e.to_string(),
        })
    }

    /// Moves the file at `path` to the recycle folder, and says where, once
    /// `is_it` finds there what was to go: a program may have written to it
    /// up to the last moment, and then it goes back.
    pub fn recycle(&self, path: &str, is_it: impl Fn(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
        let from = self.at(path)?;
        let to = recycle_file(&self.root, &from, &self.at(RECYCLED)?).map_err(|e| e.to_string())?;
        match is_it(&to) {
            Ok(()) => Ok(to),
            // Never over one written there since, and then it stays.
            Err(why) => match atomic_move(&to, &from) {
                Ok(_) => Err(why),
                Err(back) => Err(format!("{why}; what was there is in {RECYCLED}: {back}")),
            },
        }
    }

    /// Deletes the file at `path`, and the folders that leaves empty.
    pub fn delete(&self, path: &str) -> Result<(), String> {
        match fs::remove_file(self.at(path)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        let mut path = path;
        while let Some((dir, _)) = path.rsplit_once('/') {
            // Only an empty one is removed.
            if self.at(dir).map_or(true, |d| fs::remove_dir(d).is_err()) {
                break;
            }
            path = dir;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::TempDir;

    use super::*;

    const MARKER: &str = ".palantarr-by-test";

    #[test]
    fn what_palantarr_keeps_for_itself_is_no_file_of_the_users() {
        for ours in [MARKER, RECYCLED, ".PALANTARR-RECYCLED/x", "a/.palantarr-tmp-1"] {
            assert!(is_ours(ours), "{ours}");
        }
        for theirs in ["a.sav", ".palantarr", "palantarr-1/x", "é/.palantar"] {
            assert!(!is_ours(theirs), "{theirs}");
        }
    }

    #[test]
    fn a_folder_kept_by_another_is_refused() {
        let dir = TempDir::new("sync-claim");
        let folder = dir.path().to_string_lossy().into_owned();
        assert!(Opened::claim(&folder, MARKER, "one").is_ok());
        assert!(Opened::claim(&folder, MARKER, "one").is_ok(), "its own");
        assert!(Opened::claim(&folder, MARKER, "two").unwrap_err().contains("another palantarr"));
        fs::remove_file(dir.path().join(MARKER)).unwrap();
        assert!(Opened::claim(&folder, MARKER, "two").is_ok(), "no one's any more");
        assert!(Opened::claim(&format!("{folder}/missing"), MARKER, "one").is_err());
        assert!(Opened::claim("books", MARKER, "one").is_err());
    }

    #[test]
    fn a_replaced_file_is_in_the_recycle_folder() {
        let dir = TempDir::new("sync-put");
        let folder = Opened::claim(&dir.path().to_string_lossy(), MARKER, "one").unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::create_dir_all(at("Orbit")).unwrap();
        fs::write(at("Orbit/a.mkv"), "old").unwrap();
        fs::write(at("Orbit/.staged"), "new").unwrap();
        assert!(folder.put("Orbit/.staged", "Orbit/a.mkv", false).is_err(), "not over another");
        assert_eq!(fs::read(at("Orbit/a.mkv")).unwrap(), b"old");
        fs::write(at("Orbit/.staged"), "new").unwrap();
        folder.put("Orbit/.staged", "Orbit/a.mkv", true).unwrap();
        assert_eq!(fs::read(at("Orbit/a.mkv")).unwrap(), b"new");
        assert_eq!(fs::read(at(RECYCLED).join("Orbit/a.mkv")).unwrap(), b"old");
        // With nothing to put, the old one is back.
        assert!(folder.put("Orbit/.staged", "Orbit/a.mkv", true).is_err());
        assert_eq!(fs::read(at("Orbit/a.mkv")).unwrap(), b"new");
        folder.delete("Orbit/a.mkv").unwrap();
        assert!(!at("Orbit").exists() && dir.path().exists());
        folder.delete("Orbit/a.mkv").unwrap();
    }

    #[test]
    fn what_goes_back_from_the_recycle_folder_is_never_lost() {
        let dir = TempDir::new("sync-back");
        let folder = Opened::claim(&dir.path().to_string_lossy(), MARKER, "one").unwrap();
        let slot = dir.path().join("slot");
        fs::write(&slot, "changed").unwrap();
        assert_eq!(folder.recycle("slot", |_| Err("not it".into())), Err("not it".into()));
        assert_eq!(fs::read(&slot).unwrap(), b"changed", "back where it was");
        // A program made another meanwhile: both are kept.
        let why = folder.recycle("slot", |_| {
            fs::write(&slot, "newer").unwrap();
            Err("not it".into())
        });
        assert!(why.unwrap_err().contains(RECYCLED));
        assert_eq!(fs::read(&slot).unwrap(), b"newer");
        assert_eq!(fs::read(dir.path().join(RECYCLED).join("slot")).unwrap(), b"changed");
    }

    #[test]
    fn a_link_out_of_the_folder_is_never_followed() {
        let (dir, out) = (TempDir::new("sync-link"), TempDir::new("sync-link-out"));
        let folder = Opened::claim(&dir.path().to_string_lossy(), MARKER, "one").unwrap();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(out.path(), dir.path().join("Orbit"));
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(out.path(), dir.path().join("Orbit"));
        if let Err(e) = made {
            // Windows lets only some make one.
            eprintln!("no link can be made here, nothing checked: {e}");
            return;
        }
        assert!(folder.at("Orbit/a.mkv").is_err());
        assert!(folder.delete("Orbit/a.mkv").is_err());
    }
}
