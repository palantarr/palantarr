//! For tests: a file or folder that can't be read while it's held, and a
//! rename that takes on any disk.

use std::path::Path;
#[cfg(not(windows))]
use std::path::PathBuf;

/// Renames `from` to `to`, by way of another name: a Linux disk that
/// ignores case takes a rename in case alone as done, and does nothing.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let aside = from.with_extension("renamed-aside");
    std::fs::rename(from, &aside)?;
    std::fs::rename(aside, to)
}

/// A file or folder no one can read until this is dropped: held open
/// exclusively on Windows; elsewhere, its permissions taken away (and
/// given back).
pub struct Unreadable {
    #[cfg(windows)]
    _held: std::fs::File,
    #[cfg(not(windows))]
    path: PathBuf,
    #[cfg(not(windows))]
    mode: u32,
}

impl Unreadable {
    /// The file at `path`.
    pub fn file(path: &Path) -> Self {
        Self::lock(path)
    }

    /// The folder at `path`.
    pub fn dir(path: &Path) -> Self {
        Self::lock(path)
    }

    #[cfg(windows)]
    fn lock(path: &Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        // Backup semantics: a folder can be opened too.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let mut alone = std::fs::OpenOptions::new();
        alone.read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        // A virus scanner, an indexer or a server reading its library may
        // have a file just written open.
        for _ in 0..6000 {
            if let Ok(held) = alone.open(path) {
                return Unreadable { _held: held };
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Unreadable { _held: alone.open(path).expect("held open alone") }
    }

    #[cfg(not(windows))]
    fn lock(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).expect("there").permissions().mode();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).expect("permissions taken");
        Unreadable { path: path.to_path_buf(), mode }
    }
}

#[cfg(not(windows))]
impl Drop for Unreadable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(self.mode));
    }
}
