//! What a file's path says beyond its name: the folders above it, nearest
//! first, each evidence of what it holds (`Films/Nosferatu (1922)/disc1/
//! movie.mkv` is titled two folders up). A library's root is no evidence:
//! `Films` names no film.

use std::path::{Path, PathBuf};

use crate::Named;

/// How far up a path is read: libraries nest a title two or three deep
/// (`Title/Season 1/`, `Title/disc1/`).
pub const MAX_UP: usize = 4;

/// A folder above a file: its name, and how far up (1, the file's own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Above {
    pub name: String,
    pub up: usize,
}

/// The folders above `path`, nearest first: up to [`MAX_UP`], and none at
/// or above any of `roots` (a manager's library and downloads roots) or a
/// folder named as a library's is ([`palantarr_titles::is_library_folder`]).
pub fn above(path: &Path, roots: &[PathBuf]) -> Vec<Above> {
    path.ancestors()
        .skip(1)
        .take(MAX_UP)
        .take_while(|dir| !roots.iter().any(|r| !r.as_os_str().is_empty() && r.starts_with(dir)))
        .map_while(|dir| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .take_while(|name| !palantarr_titles::is_library_folder(name))
        .enumerate()
        .map(|(n, name)| Above { name, up: n + 1 })
        .collect()
}

/// The folders inside an archive that all of its `entries` in a folder are
/// in (a comic's `Saga 013/001.jpg`), nearest the files first: names of
/// what it holds, each `up` 0, inside it. Files at its root (a
/// `ComicInfo.xml`) don't count; folders its files don't all share say
/// nothing of the whole.
pub fn inside(entries: &[palantarr_probe::Entry]) -> Vec<Above> {
    let mut folders = entries.iter().filter_map(|e| e.name.rsplit_once('/').map(|(dir, _)| dir));
    let Some(first) = folders.next() else { return vec![] };
    let mut shared: Vec<&str> = first.split('/').collect();
    for dir in folders {
        let n = shared.iter().zip(dir.split('/')).take_while(|(a, b)| *a == b).count();
        shared.truncate(n);
    }
    shared.iter().rev().filter(|n| !n.is_empty()).map(|n| Above { name: (*n).to_owned(), up: 0 }).collect()
}

/// Where `a` is: inside the file, or how far up.
pub fn whereabouts(a: &Above) -> String {
    if a.up == 0 { "inside it".into() } else { format!("{} up", a.up) }
}

/// A manager's roots: its library's and its downloads'.
pub fn roots(library_root: &str, downloads_root: &str) -> Vec<PathBuf> {
    [library_root, downloads_root].map(PathBuf::from).into()
}

/// The folders above `item`'s file, if it has a path: [`above`].
pub fn above_item(item: &palantarr_sdk::IdentifyItem, roots: &[PathBuf]) -> Vec<Above> {
    item.path.as_deref().map(|p| above(Path::new(p), roots)).unwrap_or_default()
}

/// Whether `named` says something: a title that isn't a generic name
/// ([`palantarr_titles::says_nothing`]), or one with a year or an id.
pub fn speaks(named: &Named) -> bool {
    !named.title.is_empty()
        && (!palantarr_titles::says_nothing(&named.title) || named.year.is_some() || !named.external_ids.is_empty())
}

/// What names a file: `named`, its name's reading, when that
/// [`speaks`]; otherwise the nearest of `above` whose name `reads` as a
/// title that speaks, with that folder. None when nothing names it.
pub fn titled(named: Named, above: &[Above], reads: impl Fn(&str) -> Option<Named>) -> Option<(Named, Option<&Above>)> {
    if speaks(&named) {
        return Some((named, None));
    }
    above.iter().find_map(|a| reads(&a.name).filter(speaks).map(|n| (n, Some(a))))
}

/// `full`, weighed by how near a folder `up` is: all of it for the file's
/// own, a quarter less each folder further.
pub fn nearness(full: i32, up: usize) -> i32 {
    let up = up.clamp(1, MAX_UP) as i32;
    full * (MAX_UP as i32 + 1 - up) / MAX_UP as i32
}

/// A stable id for the file at `path`: the same across builds and
/// platforms, which a std hasher isn't (FNV-1a), 16 hex digits.
pub fn id(path: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_one_id() {
        assert_eq!(id("/dl/a.mkv"), id("/dl/a.mkv"));
        assert_ne!(id("/dl/a.mkv"), id("/dl/b.mkv"));
        assert_eq!(id("").len(), 16);
    }

    fn names(path: &str, roots: &[&str]) -> Vec<(String, usize)> {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        above(Path::new(path), &roots).into_iter().map(|a| (a.name, a.up)).collect()
    }

    #[test]
    fn the_folders_above_a_file_nearest_first_below_its_root() {
        assert_eq!(
            names("/media/Films/Nosferatu (1922)/disc1/movie.mkv", &["/media/Films"]),
            [("disc1".into(), 1), ("Nosferatu (1922)".into(), 2)]
        );
        // Under no root given: as far up as is read.
        assert_eq!(names("/a/b/c/d/e/f.mkv", &[]).len(), MAX_UP);
        // A root above it in another tree changes nothing.
        assert_eq!(names("/dl/Heat/heat.mkv", &["/media/Films"]), [("Heat".into(), 1), ("dl".into(), 2)]);
        // A file in its root has none, given or named as a library's is.
        assert!(names("/media/Films/movie.mkv", &["/media/Films", ""]).is_empty());
        assert!(names("/srv/Films/movie.mkv", &[]).is_empty());
        assert_eq!(names("/srv/TV Shows/Pioneer One/02.mkv", &[]), [("Pioneer One".into(), 1)]);
        assert!(names("movie.mkv", &[]).is_empty());
    }

    #[test]
    fn a_name_that_says_nothing_is_titled_by_the_nearest_folder_that_does() {
        let read = |s: &str| Some(Named { title: s.into(), ..Default::default() });
        let above = [
            Above { name: "disc1".into(), up: 1 },
            Above { name: "Nosferatu".into(), up: 2 },
            Above { name: "Classics".into(), up: 3 },
        ];
        let (n, from) = titled(read("movie").unwrap(), &above, read).unwrap();
        assert_eq!((n.title.as_str(), from.map(|a| a.up)), ("Nosferatu", Some(2)));
        let (n, from) = titled(read("Heat").unwrap(), &above, read).unwrap();
        assert_eq!((n.title.as_str(), from), ("Heat", None));
        assert!(titled(read("movie").unwrap(), &above[..1], read).is_none());
        // A generic name with a year says something.
        let dated = Named { title: "Movie".into(), year: Some(2005), ..Default::default() };
        assert_eq!(titled(dated, &above, read).unwrap().1, None);
    }

    #[test]
    fn the_folders_inside_an_archive_are_those_all_its_files_share() {
        use palantarr_probe::testing::{In, zip};
        let names = |entries: &[&str]| {
            let bytes = zip(&entries.iter().map(|n| In(n, b"page", false)).collect::<Vec<_>>());
            let len = bytes.len() as u64;
            let read = palantarr_probe::archive_reader(&mut std::io::Cursor::new(bytes), len).unwrap().unwrap();
            inside(&read.entries).into_iter().map(|a| (a.name, a.up)).collect::<Vec<_>>()
        };
        assert_eq!(names(&["ComicInfo.xml", "Saga 013/001.jpg", "Saga 013/002.jpg"]), [("Saga 013".into(), 0)]);
        assert_eq!(
            names(&["Scans/Saga 013/001.jpg", "Scans/Saga 013/002.jpg"]),
            [("Saga 013".into(), 0), ("Scans".into(), 0)]
        );
        assert_eq!(names(&["Saga 013/001.jpg", "Saga 013/extra/x.jpg"]), [("Saga 013".into(), 0)]);
        assert!(names(&["a/001.jpg", "b/002.jpg"]).is_empty(), "no folder all share");
        assert!(names(&["001.jpg", "002.jpg"]).is_empty(), "none");
        assert_eq!(whereabouts(&Above { name: "x".into(), up: 0 }), "inside it");
        assert_eq!(whereabouts(&Above { name: "x".into(), up: 2 }), "2 up");
    }

    #[test]
    fn nearer_folders_weigh_more() {
        assert_eq!([1, 2, 3, 4, 9].map(|up| nearness(40, up)), [40, 30, 20, 10, 10]);
    }
}
