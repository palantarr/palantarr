//! Cross-platform same-filesystem detection so media plugins and Doctor checks
//! can verify whether hardlinks and atomic renames between two paths will work.

use std::path::{Path, PathBuf};

use crate::error::{FileOpsError, Result, io_err};
use crate::transfer::same_but_for_case;

/// Diagnostic result of comparing two paths for shared-filesystem visibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SameFilesystemReport {
    /// True when both paths reside on the same filesystem/device/volume.
    pub same_filesystem: bool,
    /// Nearest existing canonicalized ancestor for the first path.
    pub resolved_a: PathBuf,
    /// Nearest existing canonicalized ancestor for the second path.
    pub resolved_b: PathBuf,
}

impl SameFilesystemReport {
    /// Returns an actionable remediation message referencing
    /// `docs/administering/storage.md` when the two paths do not share a
    /// filesystem, or `None` when hardlinks and atomic moves are supported.
    pub fn remediation(&self) -> Option<String> {
        if self.same_filesystem {
            None
        } else {
            Some(format!(
                "`{}` and `{}` are on different filesystems — hardlinks will fall back to copying. Mount a single shared /media volume at the same path (see docs/administering/storage.md).",
                self.resolved_a.display(),
                self.resolved_b.display()
            ))
        }
    }
}

/// Returns `true` when `a` and `b` reside on the same filesystem/device so
/// hardlinks and atomic renames succeed without copying bytes.
///
/// Either path may point to a file or directory that does not exist yet; its
/// nearest existing ancestor is resolved and compared.
pub fn same_filesystem(a: &Path, b: &Path) -> Result<bool> {
    Ok(check_same_filesystem(a, b)?.same_filesystem)
}

/// Resolves the nearest existing ancestors of `a` and `b` and checks whether
/// they live on the same filesystem/device.
pub fn check_same_filesystem(a: &Path, b: &Path) -> Result<SameFilesystemReport> {
    let resolved_a = canonical_existing_ancestor(a)?;
    let resolved_b = canonical_existing_ancestor(b)?;
    let same = same_device(&resolved_a, &resolved_b)?;
    Ok(SameFilesystemReport { same_filesystem: same, resolved_a, resolved_b })
}

fn canonical_existing_ancestor(path: &Path) -> Result<PathBuf> {
    let mut cur = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| io_err(path, e))?.join(path)
    };
    loop {
        if cur.exists() {
            return canonicalize(&cur).map_err(|e| io_err(&cur, e));
        }
        if !cur.pop() {
            return Err(FileOpsError::InvalidDirectory { path: path.to_path_buf() });
        }
    }
}

#[cfg(unix)]
fn same_device(a: &Path, b: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt as _;
    let ma = std::fs::metadata(a).map_err(|e| io_err(a, e))?;
    let mb = std::fs::metadata(b).map_err(|e| io_err(b, e))?;
    Ok(ma.dev() == mb.dev())
}

#[cfg(windows)]
fn same_device(a: &Path, b: &Path) -> Result<bool> {
    Ok(windows_volume_key(a) == windows_volume_key(b))
}

/// WASI tells no device, so: whether a file made beside `a` hardlinks
/// beside `b`.
#[cfg(not(any(unix, windows)))]
fn same_device(a: &Path, b: &Path) -> Result<bool> {
    let dir = |p: &Path| if p.is_dir() { p.to_path_buf() } else { p.parent().unwrap_or(p).to_path_buf() };
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| io_err(a, std::io::Error::other(e.to_string())))?;
    let name = format!(".palantarr-link-probe-{}", hex::encode(bytes));
    let (from, to) = (dir(a).join(&name), dir(b).join(&name));
    std::fs::write(&from, b"").map_err(|e| io_err(&from, e))?;
    let linked = std::fs::hard_link(&from, &to).is_ok();
    palantarr_sdk::disk::discard(&from);
    if linked {
        palantarr_sdk::disk::discard(&to);
    }
    Ok(linked)
}

#[cfg(windows)]
pub(crate) fn windows_volume_key(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    match path.components().next()? {
        Component::Prefix(p) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(format!("disk:{}", (d as char).to_ascii_uppercase())),
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Some(format!(
                "unc:{}:{}",
                server.to_string_lossy().to_ascii_lowercase(),
                share.to_string_lossy().to_ascii_lowercase()
            )),
            Prefix::Verbatim(v) | Prefix::DeviceNS(v) => {
                Some(format!("vol:{}", v.to_string_lossy().to_ascii_lowercase()))
            }
        },
        _ => None,
    }
}

/// Whether `a` and `b` are one file on disk: one path, or two hardlinks.
/// Not when either can't be found. Neither is opened: on a network share,
/// one of two hardlinks may not open while the other is.
#[cfg(unix)]
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let id = |p: &Path| std::fs::metadata(p).map(|m| (m.dev(), m.ino()));
    matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
}

/// Whether `a` and `b` are one file on disk: one path, or two hardlinks.
/// Not when either can't be read.
#[cfg(windows)]
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    same_file::is_same_file(a, b).unwrap_or(false)
}

/// WASI tells no file's identity, so: whether they hold the same, which
/// hardlinks do.
#[cfg(not(any(unix, windows)))]
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    same_contents(a, b).unwrap_or(false)
}

/// Whether files `a` and `b` changed at the same time and hold the same
/// bytes, read only when their times and sizes agree.
#[cfg(any(test, not(any(unix, windows))))]
fn same_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::{BufRead, BufReader};
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (of_a, of_b) = (a.metadata()?, b.metadata()?);
    if !of_a.is_file() || of_a.len() != of_b.len() || of_a.modified()? != of_b.modified()? {
        return Ok(false);
    }
    let (mut a, mut b) = (BufReader::with_capacity(1 << 16, &mut a), BufReader::with_capacity(1 << 16, &mut b));
    loop {
        let (left, right) = (a.fill_buf()?, b.fill_buf()?);
        let n = left.len().min(right.len());
        if n == 0 {
            return Ok(left.len() == right.len());
        }
        if left[..n] != right[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Whether `a` and `b` are one name of one file: the same path once
/// resolved, or the same but for case on a filesystem that ignores it. Two
/// hardlinks aren't. By what the folders list: a network share or a phone's
/// storage may give one file another identity each time it's asked.
pub fn same_entry(a: &Path, b: &Path) -> bool {
    same_entry_by(a, b, same_file)
}

/// [`same_entry`], where the folders don't say, by whether the two are the
/// `same_file`.
fn same_entry_by(a: &Path, b: &Path, same_file: impl Fn(&Path, &Path) -> bool) -> bool {
    let (Ok(real_a), Ok(real_b)) = (canonicalize(a), canonicalize(b)) else { return false };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    real_a == real_b
        || (lower(&real_a) == lower(&real_b) && !told_apart(&real_a, &real_b).unwrap_or_else(|| !same_file(a, b)))
}

/// Whether the filesystem tells `a` and `b`, both there and differing by case
/// alone, apart: a folder where they part lists both names. None when one
/// can't be read, or lists neither.
fn told_apart(a: &Path, b: &Path) -> Option<bool> {
    let parting = a.ancestors().zip(b.ancestors()).filter(|(a, b)| a.file_name() != b.file_name());
    let mut sure = true;
    for (a, b) in parting {
        // told: none, and the caller asks the files themselves.
        let listed = a.parent().and_then(|dir| std::fs::read_dir(dir).ok());
        let names: Vec<_> = listed.into_iter().flatten().flatten().map(|e| e.file_name()).collect();
        match [a, b].iter().filter(|p| names.iter().any(|n| Some(n.as_os_str()) == p.file_name())).count() {
            2 => return Some(true),
            1 => {}
            _ => sure = false,
        }
    }
    sure.then_some(false)
}

/// Whether `path`'s folder lists it by its very name, case and all.
pub(crate) fn listed_as_named(path: &Path) -> bool {
    let Some(Ok(listed)) = path.parent().map(std::fs::read_dir) else { return false };
    listed.flatten().any(|e| Some(e.file_name().as_os_str()) == path.file_name())
}

/// `rel` in the folder `root`, as its folders list it: a name of it that's
/// there in another case, on a disk that ignores case, is the one it has
/// there. A name no folder lists is left as it is.
pub fn as_listed(root: &Path, rel: &Path) -> PathBuf {
    rel.iter().fold(PathBuf::new(), |at, name| {
        let listed = std::fs::read_dir(root.join(&at)).into_iter().flatten().flatten().map(|e| e.file_name());
        let same: Vec<_> = listed.filter(|n| same_but_for_case(Path::new(n), Path::new(name))).collect();
        let as_named = same.iter().any(|n| n == name);
        at.join(if as_named { name } else { same.first().map_or(name, |n| n.as_os_str()) })
    })
}

/// The files under `root`, down to `max_depth` folders below it (0 is
/// `root` alone), sorted. Folders that can't be read are passed over
/// ([`listed_under`] says which), and a symlink is neither: what it points
/// at may be anywhere.
pub fn files_under(root: &Path, max_depth: usize) -> Vec<PathBuf> {
    listed_under(root, max_depth).files
}

/// What [`listed_under`] found.
#[derive(Debug, Default)]
pub struct Listed {
    /// Sorted.
    pub files: Vec<PathBuf>,
    /// The folders that couldn't be read, and why.
    pub unreadable: Vec<(PathBuf, std::io::Error)>,
}

/// [`files_under`], and the folders under `root` (it too) that couldn't be
/// read; one gone (or never there) isn't unreadable.
pub fn listed_under(root: &Path, max_depth: usize) -> Listed {
    let mut out = Listed::default();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                out.unreadable.push((dir, e));
                continue;
            }
        };
        for entry in rd.flatten() {
            // The entry's own type: a symlink isn't followed.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < max_depth {
                    stack.push((entry.path(), depth + 1));
                }
            } else if kind.is_file() {
                out.files.push(entry.path());
            }
        }
    }
    out.files.sort();
    out.unreadable.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `path` absolute, with no `.`, `..` or symlink in it, as
/// [`std::fs::canonicalize`]; it must exist. WASI has no `realpath`, so
/// there it is resolved a component at a time.
pub fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(not(target_os = "wasi"))]
    {
        std::fs::canonicalize(path)
    }
    #[cfg(target_os = "wasi")]
    {
        use std::path::Component;
        // The parts still to walk, the next last.
        fn push(pending: &mut Vec<std::ffi::OsString>, p: &Path) {
            for c in p.components().rev() {
                match c {
                    Component::Normal(p) => pending.push(p.to_owned()),
                    Component::ParentDir => pending.push("..".into()),
                    _ => {}
                }
            }
        }
        let mut pending = vec![];
        let start = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
        push(&mut pending, &start);
        let mut out = PathBuf::from("/");
        let mut links = 0;
        while let Some(part) = pending.pop() {
            if part == ".." {
                out.pop();
                continue;
            }
            let next = out.join(&part);
            // Above the directories it was given, a component isn't seen.
            let link = match std::fs::symlink_metadata(&next) {
                Ok(m) => m.file_type().is_symlink(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && !pending.is_empty() => false,
                Err(e) => return Err(e),
            };
            if link {
                links += 1;
                if links > 40 {
                    return Err(std::io::Error::other(format!("too many symlinks under {}", path.display())));
                }
                let target = std::fs::read_link(&next)?;
                if target.is_absolute() {
                    out = PathBuf::from("/");
                }
                push(&mut pending, &target);
            } else {
                out = next;
            }
        }
        std::fs::metadata(&out)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palantarr_sdk::testing::TempDir;

    /// Names that differ by case alone are one where the filesystem ignores
    /// it, and two where it doesn't, hardlinks of one file or not.
    #[test]
    fn two_hardlinks_that_differ_by_case_are_two_names() {
        let dir = TempDir::new("case");
        for (a, b) in [("Kestrel.mkv", "kestrel.mkv"), ("Season/a.mkv", "season/a.mkv")] {
            let (a, b) = (dir.path().join(a), dir.path().join(b));
            std::fs::create_dir_all(a.parent().unwrap()).unwrap();
            std::fs::create_dir_all(b.parent().unwrap()).unwrap();
            std::fs::write(&a, "x").unwrap();
            let two = std::fs::hard_link(&a, &b).is_ok();
            assert_eq!(same_entry(&a, &b), !two, "{}", b.display());
            // Where a file has no steady identity, or every one the same.
            for same in [false, true] {
                assert_eq!(same_entry_by(&a, &b, |_, _| same), !two, "{}", b.display());
            }
        }
    }

    /// WASI's stand-in for a file's identity: hardlinks agree, as does a
    /// copy with its time kept; anything else doesn't.
    #[test]
    fn files_hold_the_same_when_their_times_sizes_and_bytes_agree() {
        let tmp = TempDir::new("contents");
        let at = |name: &str| tmp.path().join(name);
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let long = vec![7u8; 200_000];
        let changed = [&long[..199_999], &[8]].concat();
        for (name, bytes, when) in [
            ("a", &long, time),
            ("copy", &long, time),
            ("changed", &changed, time),
            ("later", &long, time + std::time::Duration::from_secs(9)),
        ] {
            std::fs::write(at(name), bytes).unwrap();
            std::fs::File::options().write(true).open(at(name)).unwrap().set_modified(when).unwrap();
        }
        std::fs::hard_link(at("a"), at("link")).unwrap();
        let same = |b: &str| same_contents(&at("a"), &at(b)).unwrap();
        assert_eq!(["a", "link", "copy", "changed", "later"].map(same), [true, true, true, false, false]);
        assert!(same_contents(&at("a"), &at("gone")).is_err());
    }

    #[test]
    fn a_path_is_told_as_its_folders_list_it() {
        let tmp = TempDir::new("as-listed");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("Orbit Racer/Extras")).unwrap();
        std::fs::write(root.join("Orbit Racer/orbit racer.mkv"), "x").unwrap();
        let told = |rel: &str| as_listed(root, Path::new(rel)).to_string_lossy().replace('\\', "/");
        assert_eq!(told("orbit racer/Orbit Racer.mkv"), "Orbit Racer/orbit racer.mkv");
        assert_eq!(told("Orbit Racer/orbit racer.mkv"), "Orbit Racer/orbit racer.mkv");
        assert_eq!(told("Orbit Racer/new/One.mkv"), "Orbit Racer/new/One.mkv");
        // Where case is heeded, each is the one it names.
        if std::fs::create_dir(root.join("orbit racer")).is_ok() {
            assert_eq!(told("orbit racer/Orbit Racer.mkv"), "orbit racer/Orbit Racer.mkv");
        }
    }

    #[test]
    fn a_hardlink_is_the_same_file_and_another_entry() {
        let tmp = TempDir::new("entry");
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&a, "x").unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        assert!(same_file(&a, &b) && !same_entry(&a, &b));
        assert!(same_entry(&a, &tmp.path().join("./a")));
        assert!(!same_entry(&a, &tmp.path().join("gone")));
    }

    /// As one of two hardlinks may not on a network share, while the other's
    /// open.
    #[cfg(unix)]
    #[test]
    fn a_hardlink_that_cant_be_opened_is_still_the_same_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = TempDir::new("unopened");
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&a, "x").unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(same_file(&a, &b));
    }

    #[test]
    fn files_under_a_folder_to_a_depth_sorted() {
        let tmp = TempDir::new("walk");
        let root = tmp.path();
        for rel in ["b.mkv", "a/one.mkv", "a/deep/two.mkv", "a/deep/deeper/three.mkv"] {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
        }
        let names = |depth| -> Vec<String> {
            files_under(root, depth)
                .iter()
                .map(|p| p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"))
                .collect()
        };
        assert_eq!(names(0), ["b.mkv"]);
        assert_eq!(names(2), ["a/deep/two.mkv", "a/one.mkv", "b.mkv"]);
        assert!(files_under(&root.join("missing"), 3).is_empty());
    }

    #[test]
    fn a_folder_that_cant_be_read_is_listed_with_why() {
        let tmp = TempDir::new("walk-unreadable");
        let root = tmp.path();
        for rel in ["a/one.mkv", "locked/two.mkv"] {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
        }
        let _locked = crate::testing::Unreadable::dir(&root.join("locked"));
        let listed = listed_under(root, 3);
        assert_eq!(listed.files, [root.join("a/one.mkv")]);
        assert_eq!(listed.unreadable.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), [root.join("locked")]);
        assert_eq!(files_under(root, 3), listed.files);
        assert!(listed_under(&root.join("missing"), 3).unreadable.is_empty(), "nothing there isn't unreadable");
    }

    #[test]
    fn sibling_paths_in_same_directory_share_filesystem() {
        let dir = TempDir::new("same-fs");
        let a = dir.path().join("downloads").join("movie.mkv");
        let b = dir.path().join("library").join("Movies").join("movie.mkv");
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::write(&a, b"data").unwrap();

        // `b` does not exist yet — nearest existing ancestor (`dir`) is resolved.
        let report = check_same_filesystem(&a, &b).unwrap();
        assert!(report.same_filesystem, "expected same filesystem: {report:?}");
        assert!(report.remediation().is_none());
        assert!(same_filesystem(&a, &b).unwrap());
    }

    #[test]
    fn remediation_message_mentions_storage_doc_when_different_filesystems() {
        let report = SameFilesystemReport {
            same_filesystem: false,
            resolved_a: PathBuf::from("/downloads"),
            resolved_b: PathBuf::from("/library"),
        };
        let msg = report.remediation().expect("expected remediation when same_filesystem is false");
        assert!(msg.contains("docs/administering/storage.md"));
        assert!(msg.contains("/downloads"));
        assert!(msg.contains("/library"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_volume_key_distinguishes_drives_and_unc_shares() {
        assert_eq!(
            windows_volume_key(Path::new(r"\\?\C:\media\downloads")),
            windows_volume_key(Path::new(r"\\?\c:\media\library"))
        );
        assert_ne!(windows_volume_key(Path::new(r"\\?\C:\media")), windows_volume_key(Path::new(r"\\?\D:\media")));
        assert_ne!(
            windows_volume_key(Path::new(r"\\?\UNC\nas\downloads")),
            windows_volume_key(Path::new(r"\\?\UNC\nas\library"))
        );
        assert_eq!(
            windows_volume_key(Path::new(r"\\?\UNC\NAS\Media\a")),
            windows_volume_key(Path::new(r"\\?\UNC\nas\media\b"))
        );
    }
}
