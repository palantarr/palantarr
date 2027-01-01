//! A film's disc, as a library keeps one: an image of it (`.iso`), or its
//! folder (`BDMV`, `VIDEO_TS`) with its files as they are on the disc. A
//! folder is known by its index, the file a player opens first.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// Each disc folder, the index in it, and what else is beside it at the
/// root of such a disc.
const FOLDERS: [(&str, &str, &[&str]); 2] = [
    ("BDMV", "index.bdmv", &["AACS", "ANYVM", "BDSVM", "CERTIFICATE", "SLYVM"]),
    ("VIDEO_TS", "VIDEO_TS.IFO", &["AUDIO_TS", "JACKET_P"]),
];

fn parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split(['/', '\\'])
}

/// `path` without its last `n` parts; empty when it has no more.
fn without_last(path: &str, n: usize) -> &str {
    (0..n).fold(path, |p, _| p.rfind(['/', '\\']).map_or("", |at| &p[..at]))
}

/// The folder whose index `path` is: `Alpha (2026)/BDMV` of
/// `Alpha (2026)/BDMV/index.bdmv`.
pub fn folder(path: &str) -> Option<&str> {
    beside(path).map(|_| without_last(path, 1))
}

/// The folders a disc has beside the one whose index `path` is, by name:
/// with them, a copy is the disc as it was. None when `path` is no index.
pub fn beside(path: &str) -> Option<&'static [&'static str]> {
    let mut last = parts(path).rev();
    let (file, dir) = (last.next()?, last.next()?);
    let is = |(d, f, _): &&(&str, &str, _)| d.eq_ignore_ascii_case(dir) && f.eq_ignore_ascii_case(file);
    FOLDERS.iter().find(is).map(|(_, _, beside)| *beside)
}

/// The index each disc folder that some of `files` are in hasn't, though
/// they're all there are: where it would be. Nothing opens such a folder.
pub fn missing_indexes(files: &[PathBuf]) -> BTreeSet<PathBuf> {
    let index = |at: &Path| {
        let name = at.file_name()?.to_str()?;
        FOLDERS.iter().find(|(d, ..)| d.eq_ignore_ascii_case(name)).map(|(_, index, _)| at.join(index))
    };
    let wanted: BTreeSet<_> = files.iter().filter_map(|f| f.ancestors().skip(1).find_map(index)).collect();
    let had: BTreeSet<_> =
        files.iter().filter(|f| folder(&f.to_string_lossy()).is_some()).filter_map(|f| f.parent()).collect();
    wanted.into_iter().filter(|index| index.parent().is_some_and(|at| !had.contains(at))).collect()
}

/// Whether `path` is a disc: its image, or its folder's index.
pub fn is_disc(path: &str) -> bool {
    folder(path).is_some() || path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("iso"))
}

/// What names the disc at `path`: itself, or the folder its folder is in.
pub fn named(path: &str) -> &str {
    if folder(path).is_some() { without_last(path, 2) } else { path }
}

/// The name that says what the video at `path` is: its file's own, or that
/// of the folder its disc's folder is in.
pub fn file_name(path: &Path) -> String {
    let path = path.to_string_lossy();
    parts(named(&path)).next_back().unwrap_or_default().to_owned()
}

/// Whether `path` is a title of its own in a library of videos: a video
/// file or a disc, and not one of the files a disc's folder holds.
pub fn is_library_video(path: &Path) -> bool {
    let path = path.to_string_lossy();
    if folder(&path).is_some() {
        return true;
    }
    let within = |part: &str| FOLDERS.iter().any(|(d, ..)| d.eq_ignore_ascii_case(part));
    !parts(&path).rev().skip(1).any(within) && crate::is_video_file(Path::new(&*path))
}
