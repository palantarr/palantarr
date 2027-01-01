//! Safe path resolution and recycle/trash operations with strict
//! path-traversal protection.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use crate::{
    error::{FileOpsError, Result, io_err},
    fs::{same_entry, same_file},
    transfer::{atomic_move, ensure_dir, hardlink_or_copy},
};

/// `dir`, canonical: it must be an existing directory.
pub(crate) fn canonical_dir(dir: &Path) -> Result<PathBuf> {
    if !dir.is_dir() {
        return Err(FileOpsError::InvalidDirectory { path: dir.to_path_buf() });
    }
    crate::fs::canonicalize(dir).map_err(|e| io_err(dir, e))
}

/// Joins a relative path onto `base_dir`, refusing absolute paths, drive
/// prefixes, `..` traversal components, and symlinks that escape `base_dir`.
///
/// The resulting path does not need to exist yet, though `base_dir` must be an
/// existing directory.
pub fn safe_join(base_dir: &Path, relative: &Path) -> Result<PathBuf> {
    let canon_base = canonical_dir(base_dir)?;
    let mut joined = canon_base.clone();
    for comp in relative.components() {
        match comp {
            Component::Normal(part) => joined.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(FileOpsError::PathTraversal { path: relative.to_path_buf() });
            }
        }
    }
    // If any existing prefix of `joined` is a symlink pointing outside
    // `canon_base`, canonicalizing the deepest existing ancestor catches it.
    let mut check = joined.clone();
    while !check.exists() {
        if !check.pop() {
            return Err(FileOpsError::PathTraversal { path: relative.to_path_buf() });
        }
    }
    let canon_check = crate::fs::canonicalize(&check).map_err(|e| io_err(&check, e))?;
    if !canon_check.starts_with(&canon_base) {
        return Err(FileOpsError::PathTraversal { path: relative.to_path_buf() });
    }
    Ok(joined)
}

/// Moves `target` (which must be an existing regular file strictly inside
/// `base_dir`) into `recycle_dir`, preserving its path relative to `base_dir`.
///
/// - Refuses `target` paths that escape `base_dir` via `..` or symlinks
///   ([`FileOpsError::PathTraversal`]).
/// - If a file already exists at the destination in `recycle_dir`, disambiguates
///   with a numeric suffix (`name.1.ext`, `name.2.ext`, …) so previous recycled
///   files are never clobbered.
/// - Returns the final path inside `recycle_dir`.
pub fn recycle_file(base_dir: &Path, target: &Path, recycle_dir: &Path) -> Result<PathBuf> {
    let (target, dest) = recycled_name(base_dir, target, recycle_dir)?;
    let final_dest = names(&dest).find(|c| !c.exists()).ok_or(FileOpsError::AlreadyExists { path: dest })?;
    atomic_move(&target, &final_dest)?;
    Ok(final_dest)
}

/// [`recycle_file`] for each file under the folder `target`, and under those
/// of the folders `beside` it (by name, whatever its case) that are there;
/// the emptied folders are then removed. Returns where `target`'s files are.
pub fn recycle_folder(base_dir: &Path, target: &Path, beside: &[&str], recycle_dir: &Path) -> Result<PathBuf> {
    let beside = folders_beside(target, beside)?;
    let at = recycle_one(base_dir, target, recycle_dir)?;
    for folder in beside {
        recycle_one(base_dir, &folder, recycle_dir)?;
    }
    Ok(at)
}

/// The folders in the one `folder` is in that `names` names, whatever its
/// case; none where that isn't there.
pub(crate) fn folders_beside(folder: &Path, names: &[&str]) -> Result<Vec<PathBuf>> {
    let Some(within) = folder.parent().filter(|p| !names.is_empty() && p.is_dir()) else { return Ok(vec![]) };
    let mut found = vec![];
    for entry in fs::read_dir(within).map_err(|e| io_err(within, e))? {
        let entry = entry.map_err(|e| io_err(within, e))?;
        let named = |n: &&str| entry.file_name().eq_ignore_ascii_case(n);
        if names.iter().any(named) && entry.file_type().is_ok_and(|t| t.is_dir()) {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// [`recycle_folder`] for `target` alone.
fn recycle_one(base_dir: &Path, target: &Path, recycle_dir: &Path) -> Result<PathBuf> {
    let canon_base = canonical_dir(base_dir)?;
    let target = crate::fs::canonicalize(target).map_err(|e| io_err(target, e))?;
    let rel = target.strip_prefix(&canon_base).ok().filter(|rel| !rel.as_os_str().is_empty());
    let rel = rel.ok_or_else(|| FileOpsError::PathTraversal { path: target.clone() })?;
    let listed = crate::fs::listed_under(&target, usize::MAX);
    if let Some((dir, _)) = listed.unreadable.first() {
        return Err(FileOpsError::InvalidSource { path: dir.clone() });
    }
    for file in &listed.files {
        recycle_file(base_dir, file, recycle_dir)?;
    }
    remove_empty(&target).map_err(|e| io_err(&target, e))?;
    safe_join(recycle_dir, rel)
}

/// Removes the folder `dir` and those in it, none of which holds a file.
pub(crate) fn remove_empty(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_empty(&entry.path())?;
        }
    }
    fs::remove_dir(dir)
}

/// A file put in the recycle folder while it's still where it was.
pub(crate) struct Kept {
    pub(crate) at: PathBuf,
    /// Whether it wasn't there before.
    made: bool,
}

impl Kept {
    /// Takes it out of the recycle folder again, once the file is at `file`,
    /// where it was: put back there if it's gone. Where it is, if it can't
    /// be.
    pub(crate) fn undo(self, file: &Path) -> Option<PathBuf> {
        let there = fs::symlink_metadata(file).is_ok() || hardlink_or_copy(&self.at, file).is_ok();
        (!there || (self.made && fs::remove_file(&self.at).is_err())).then_some(self.at)
    }
}

/// Puts `target` in `recycle_dir` as [`recycle_file`] does, but leaves it
/// where it is too: hardlinked, or copied whole. One there already (the
/// same file, recycled before) is that one.
pub(crate) fn keep_copy(base_dir: &Path, target: &Path, recycle_dir: &Path) -> Result<Kept> {
    let (target, dest) = recycled_name(base_dir, target, recycle_dir)?;
    // Only where a file's identity is told: another of the same bytes isn't it.
    let there = |c: &Path| cfg!(any(unix, windows)) && same_file(c, &target) && !same_entry(c, &target);
    let at = names(&dest).find(|c| !c.exists() || there(c)).ok_or(FileOpsError::AlreadyExists { path: dest })?;
    let made = !there(&at);
    if made {
        hardlink_or_copy(&target, &at)?;
    }
    Ok(Kept { at, made })
}

/// `target` resolved, a regular file strictly inside `base_dir`, and its
/// place in `recycle_dir` (made if missing, never `base_dir` itself),
/// whether or not a file is there.
fn recycled_name(base_dir: &Path, target: &Path, recycle_dir: &Path) -> Result<(PathBuf, PathBuf)> {
    let canon_base = canonical_dir(base_dir)?;

    // Check containment even when `target` does not exist so callers cannot use
    // `InvalidSource` vs `PathTraversal` to probe files outside `base_dir`.
    if !target.exists() {
        return Err(missing(&canon_base, target));
    }
    let canon_target = crate::fs::canonicalize(target).map_err(|e| io_err(target, e))?;
    if !canon_target.starts_with(&canon_base) {
        return Err(FileOpsError::PathTraversal { path: target.to_path_buf() });
    }
    if !canon_target.is_file() {
        return Err(FileOpsError::InvalidSource { path: target.to_path_buf() });
    }

    let rel = canon_target
        .strip_prefix(&canon_base)
        .map_err(|_| FileOpsError::PathTraversal { path: target.to_path_buf() })?;
    if rel.as_os_str().is_empty() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(FileOpsError::PathTraversal { path: target.to_path_buf() });
    }

    let unfit = |why| FileOpsError::BadRecycleFolder { path: recycle_dir.to_path_buf(), why };
    if recycle_dir.as_os_str().is_empty() {
        return Err(unfit("isn't set"));
    }
    ensure_dir(recycle_dir)?;
    if same_entry(recycle_dir, &canon_base) || same_file(recycle_dir, &canon_base) {
        return Err(unfit("is the library itself"));
    }
    let dest = safe_join(recycle_dir, rel)?;
    Ok((canon_target, dest))
}

/// Why `target`, which doesn't exist, can't be recycled: outside
/// `canon_base` by where its nearest existing ancestor really is, else not
/// there.
fn missing(canon_base: &Path, target: &Path) -> FileOpsError {
    let absolute = if target.is_absolute() {
        target.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(dir) => dir.join(target),
            Err(e) => return io_err(target, e),
        }
    };
    let mut ancestor = lexically_normal(&absolute);
    while !ancestor.exists() {
        if !ancestor.pop() {
            return FileOpsError::PathTraversal { path: target.to_path_buf() };
        }
    }
    match crate::fs::canonicalize(&ancestor) {
        Err(e) => io_err(&ancestor, e),
        Ok(real) if !real.starts_with(canon_base) => FileOpsError::PathTraversal { path: target.to_path_buf() },
        Ok(_) => FileOpsError::InvalidSource { path: target.to_path_buf() },
    }
}

/// `path` with its `.` and `..` resolved by name alone.
fn lexically_normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The file `old` (relative to `base_dir`) was replaced by `new`: recycles
/// it, unless it is the same file (spelt otherwise, on a filesystem that
/// ignores case) or already gone. Returns where it went.
pub fn recycle_replaced(base_dir: &Path, old: &str, new: &str, recycle_dir: &Path) -> Result<Option<PathBuf>> {
    let target = safe_join(base_dir, Path::new(old))?;
    if !target.is_file() || same_entry(&target, &base_dir.join(new)) {
        return Ok(None);
    }
    recycle_file(base_dir, &target, recycle_dir).map(Some)
}

/// The names a file recycled to `dest` may have: its own, then numbered
/// (`name.1.ext`), then one at random.
fn names(dest: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let ext = dest.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let numbered = move |n: String| parent.join(format!("{stem}.{n}{ext}"));
    let random = || {
        let mut bytes = [0u8; 8];
        let _ = getrandom::fill(&mut bytes);
        hex::encode(bytes)
    };
    let suffixes = (1..10_000u32).map(|n| n.to_string()).chain(std::iter::once_with(random));
    std::iter::once(dest.to_path_buf()).chain(suffixes.map(numbered))
}

#[cfg(test)]
mod tests {
    use super::*;
    use palantarr_sdk::testing::TempDir;

    #[test]
    fn recycle_file_preserves_relative_path_and_disambiguates_collisions() {
        let dir = TempDir::new("recycle");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        let target = library.join("Movies").join("Dune (2021)").join("Dune (2021).mkv");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"first-cut").unwrap();

        let moved1 = recycle_file(&library, &target, &recycle).unwrap();
        assert!(!target.exists());
        assert_eq!(fs::read(&moved1).unwrap(), b"first-cut");
        assert!(moved1.ends_with(Path::new("Movies").join("Dune (2021)").join("Dune (2021).mkv")));

        // Recycling another file at the same relative path keeps both copies.
        fs::write(&target, b"second-cut").unwrap();
        let moved2 = recycle_file(&library, &target, &recycle).unwrap();
        assert_ne!(moved1, moved2);
        assert_eq!(fs::read(&moved1).unwrap(), b"first-cut");
        assert_eq!(fs::read(&moved2).unwrap(), b"second-cut");
        assert!(moved2.file_name().unwrap().to_string_lossy().contains(".1."));
    }

    #[test]
    fn a_folder_is_recycled_whole() {
        let dir = TempDir::new("recycle-folder");
        let (library, recycle) = (dir.path().join("library"), dir.path().join("recycle"));
        let disc = library.join("Dune/BDMV");
        fs::create_dir_all(disc.join("STREAM")).unwrap();
        fs::write(disc.join("index.bdmv"), "i").unwrap();
        fs::write(disc.join("STREAM/00001.m2ts"), "film").unwrap();
        fs::write(library.join("Dune/poster.jpg"), "p").unwrap();

        let at = recycle_folder(&library, &disc, &[], &recycle).unwrap();
        assert!(same_entry(&at, &recycle.join("Dune/BDMV")));
        assert_eq!(fs::read(at.join("STREAM/00001.m2ts")).unwrap(), b"film");
        assert!(at.join("index.bdmv").is_file() && !disc.exists() && library.join("Dune/poster.jpg").is_file());
        assert!(
            recycle_folder(&library, &dir.path().join("recycle/Dune"), &[], &recycle).is_err(),
            "out of the library"
        );
    }

    #[test]
    fn a_replaced_file_is_recycled_unless_it_is_the_new_one_or_gone() {
        let dir = TempDir::new("replaced");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        fs::create_dir_all(library.join("Dune")).unwrap();
        fs::write(library.join("Dune/Dune 720p.mkv"), b"old").unwrap();
        fs::write(library.join("Dune/Dune 1080p.mkv"), b"new").unwrap();

        let moved = recycle_replaced(&library, "Dune/Dune 720p.mkv", "Dune/Dune 1080p.mkv", &recycle).unwrap();
        assert_eq!(fs::read(moved.unwrap()).unwrap(), b"old");
        assert!(!library.join("Dune/Dune 720p.mkv").exists());

        // The same path: it is the new file. Gone: nothing to do.
        assert_eq!(recycle_replaced(&library, "Dune/Dune 1080p.mkv", "Dune/Dune 1080p.mkv", &recycle).unwrap(), None);
        assert!(library.join("Dune/Dune 1080p.mkv").exists());
        assert_eq!(recycle_replaced(&library, "Dune/Dune 720p.mkv", "Dune/x.mkv", &recycle).unwrap(), None);
        // Outside the library: refused.
        assert!(recycle_replaced(&library, "../x.mkv", "Dune/x.mkv", &recycle).is_err());
    }

    #[test]
    fn a_file_gone_from_its_place_is_put_back_before_its_kept_copy_is_taken_out() {
        let tmp = TempDir::new("put-back");
        let (library, recycle) = (tmp.path().join("library"), tmp.path().join("recycle"));
        fs::create_dir_all(&library).unwrap();
        let file = library.join("Heron.mkv");
        fs::write(&file, "old").unwrap();
        for gone in [false, true] {
            let kept = keep_copy(&library, &file, &recycle).unwrap();
            if gone {
                fs::remove_file(&file).unwrap();
            }
            assert_eq!(kept.undo(&file), None);
            assert_eq!(fs::read(&file).unwrap(), b"old");
            assert!(!recycle.join("Heron.mkv").exists());
        }
        // It can't be put back: what's kept is all there is.
        let kept = keep_copy(&library, &file, &recycle).unwrap();
        fs::remove_dir_all(&library).unwrap();
        fs::write(&library, "").unwrap();
        assert_eq!(fs::read(kept.undo(&file).unwrap()).unwrap(), b"old");
    }

    #[test]
    fn a_kept_copy_leaves_the_file_and_is_taken_out_only_if_it_was_put_there() {
        let dir = TempDir::new("kept");
        let (library, recycle) = (dir.path().join("library"), dir.path().join("recycle"));
        let file = library.join("Heron.mkv");
        fs::create_dir_all(&library).unwrap();
        fs::write(&file, b"heron").unwrap();
        let first = keep_copy(&library, &file, &recycle).unwrap();
        let again = keep_copy(&library, &file, &recycle).unwrap();
        assert!(file.exists() && first.at == again.at, "{} {}", first.at.display(), again.at.display());
        assert_eq!(again.undo(&file), None);
        assert!(first.at.exists(), "it was there before");
        let at = first.at.clone();
        assert_eq!(first.undo(&file), None);
        assert!(!at.exists() && file.exists());
    }

    #[test]
    fn recycle_file_refuses_path_traversal_outside_base_dir() {
        let dir = TempDir::new("recycle-escape");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        let outside = dir.path().join("secret.txt");
        fs::create_dir_all(&library).unwrap();
        fs::write(&outside, b"do-not-touch").unwrap();

        // Direct path outside `base_dir`.
        let err = recycle_file(&library, &outside, &recycle).unwrap_err();
        assert!(matches!(err, FileOpsError::PathTraversal { .. }), "got {err:?}");
        assert!(outside.exists());

        // `..` traversal through `base_dir`.
        let via_dots = library.join("..").join("secret.txt");
        let err = recycle_file(&library, &via_dots, &recycle).unwrap_err();
        assert!(matches!(err, FileOpsError::PathTraversal { .. }), "got {err:?}");
        assert!(outside.exists());
    }

    #[test]
    fn only_a_file_inside_an_existing_library_is_recycled() {
        let dir = TempDir::new("recycle-what");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        fs::create_dir_all(library.join("Movies")).unwrap();

        let no_library = recycle_file(&dir.path().join("none"), &library.join("x.mkv"), &recycle).unwrap_err();
        assert!(matches!(no_library, FileOpsError::InvalidDirectory { .. }), "got {no_library:?}");
        let a_folder = recycle_file(&library, &library.join("Movies"), &recycle).unwrap_err();
        assert!(matches!(a_folder, FileOpsError::InvalidSource { .. }), "got {a_folder:?}");
        let itself = recycle_file(&library, &library, &recycle).unwrap_err();
        assert!(matches!(itself, FileOpsError::InvalidSource { .. }), "got {itself:?}");
        assert!(!recycle.exists(), "nothing recycled, nothing made");
    }

    #[test]
    fn a_missing_file_is_missing_inside_the_library_and_refused_outside_it() {
        let dir = TempDir::new("recycle-missing");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        fs::create_dir_all(library.join("Movies")).unwrap();
        let refused = |target: &Path| recycle_file(&library, target, &recycle).unwrap_err();

        for inside in
            [library.join("Movies/gone.mkv"), library.join("Movies/../Shows/./gone.mkv"), library.join("a/b/c")]
        {
            assert!(matches!(refused(&inside), FileOpsError::InvalidSource { .. }), "{}", inside.display());
        }
        for outside in [
            dir.path().join("elsewhere/gone.mkv"),
            library.join("Movies/../../gone.mkv"),
            PathBuf::from("relative-and-gone.mkv"),
        ] {
            assert!(matches!(refused(&outside), FileOpsError::PathTraversal { .. }), "{}", outside.display());
        }
    }

    #[test]
    fn a_path_is_normalised_by_its_names_alone() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(lexically_normal(&p("a/./b/../c")), p("a/c"));
        assert_eq!(lexically_normal(&p("a/b/../../..")), p(""));
        assert_eq!(lexically_normal(&p("./a")), p("a"));
    }

    #[test]
    fn safe_join_rejects_parent_dir_and_absolute_paths() {
        let dir = TempDir::new("safe-join");
        assert!(safe_join(dir.path(), Path::new("Movies/Dune (2021)/Dune.mkv")).is_ok());
        assert!(matches!(safe_join(dir.path(), Path::new("../outside.mkv")), Err(FileOpsError::PathTraversal { .. })));
        assert!(matches!(
            safe_join(dir.path(), Path::new("Movies/../../outside.mkv")),
            Err(FileOpsError::PathTraversal { .. })
        ));
        let abs = if cfg!(windows) { Path::new(r"C:\Windows\System32") } else { Path::new("/etc/passwd") };
        assert!(matches!(safe_join(dir.path(), abs), Err(FileOpsError::PathTraversal { .. })));
        // Current-dir dot segments are normalized cleanly without escaping.
        let cur = safe_join(dir.path(), Path::new("./nested/./sub/file.epub")).unwrap();
        assert!(cur.ends_with(Path::new("nested").join("sub").join("file.epub")));
        // Non-existent base directory fails with InvalidDirectory.
        let missing_base = dir.path().join("no-such-base");
        assert!(matches!(safe_join(&missing_base, Path::new("file.epub")), Err(FileOpsError::InvalidDirectory { .. })));
    }

    #[test]
    fn end_to_end_template_safe_join_import_and_recycle_flow() {
        use crate::{
            same_filesystem,
            template::{TemplateContext, render_template},
            transfer::{ImportMethod, hardlink_or_copy},
        };

        let dir = TempDir::new("e2e");
        let downloads = dir.path().join("downloads");
        let library = dir.path().join("library");
        let recycle = dir.path().join("recycle");
        fs::create_dir_all(&downloads).unwrap();
        fs::create_dir_all(&library).unwrap();

        let incoming = downloads.join("raw-download.mkv");
        fs::write(&incoming, b"mkv-stream").unwrap();

        assert!(same_filesystem(&incoming, &library).unwrap());

        let ctx = TemplateContext::new().with("title", "Blade Runner: 2049").with("year", "2017").with("ext", "mkv");
        let rel = render_template("{title} ({year})/{title} ({year}).{ext}", &ctx).unwrap();
        let dest = safe_join(&library, &rel).unwrap();

        let method = hardlink_or_copy(&incoming, &dest).unwrap();
        assert_eq!(method, ImportMethod::Hardlink);
        assert_eq!(fs::read(&dest).unwrap(), b"mkv-stream");

        let trashed = recycle_file(&library, &dest, &recycle).unwrap();
        assert!(!dest.exists());
        assert!(incoming.exists(), "original download remains intact after hardlink + recycle");
        assert_eq!(fs::read(&trashed).unwrap(), b"mkv-stream");
    }
}
