//! Small jobs on the disk whose failing changes nothing for anyone, each
//! logged all the same.

use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

/// Removes a file of our own that nobody was told of (a temporary one, one
/// half written, one left from before), if it's there. One that can't be is
/// logged at debug: whatever makes such a file makes it anew, or sweeps it.
/// Not for a file anyone knows of, or misses the room of: there the failure
/// is said.
pub fn discard(file: &Path) {
    passed_over(file, "a temporary file is left", fs::remove_file(file));
}

/// [`discard`], of a folder and all that's in it.
pub fn discard_folder(folder: &Path) {
    passed_over(folder, "a temporary folder is left", fs::remove_dir_all(folder));
}

/// Makes a rename in `folder` outlast a power cut, where a folder can be
/// synced: some shares can't, and the file's own bytes are synced as it's
/// written.
pub fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    passed_over(folder, "a folder isn't synced", fs::File::open(folder).and_then(|f| f.sync_all()));
    #[cfg(not(unix))]
    let _ = folder;
}

fn passed_over(at: &Path, what: &str, done: io::Result<()>) {
    if let Err(e) = done
        && e.kind() != ErrorKind::NotFound
    {
        crate::log::debug!(path = at.display(), error = e; "{what}");
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use super::*;
    use crate::testing::{Logs, TempDir};

    #[test]
    fn what_cant_be_discarded_is_logged_and_what_isnt_there_is_no_failure() {
        let logs = Logs::down_to(tracing::Level::DEBUG);
        let tmp = TempDir::new("discard");
        let (file, folder) = (tmp.path().join("a.part"), tmp.path().join("b"));
        fs::write(&file, b"half").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("in it"), b"").unwrap();
        // A folder is no file to remove, nor is a file a folder.
        discard(&folder);
        assert!(logs.text().contains("a temporary file is left"), "{}", logs.text());
        assert!(folder.exists());
        for _ in 0..2 {
            discard(&file);
            discard_folder(&folder);
        }
        assert!(!file.exists() && !folder.exists());
        assert_eq!(logs.text().lines().count(), 1, "{}", logs.text());
    }
}
