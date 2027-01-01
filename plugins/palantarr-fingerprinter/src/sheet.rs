//! Track lists beside a disc's tracks: a cue sheet, a GD-ROM's.

use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::Path;

use palantarr_probe::HEAD;
use palantarr_titles::sheet;

use crate::disc;
use crate::header::{For, Header, extension};
use crate::source::Source;

/// What `src`, the file at `path`, says as a track list. Only one named as
/// one is read as one: they're text.
pub fn read<R: Read + Seek>(src: &mut Source<R>, path: &Path) -> io::Result<Option<Header>> {
    let ext = extension(&path.to_string_lossy());
    if ext != "cue" && ext != "gdi" {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&src.at(0, sheet::SHEET_MAX)?).into_owned();
    if ext == "gdi" {
        return Ok(is_gdi(&text).then(|| Header::of(&["gdi"], "dreamcast", "a GD-ROM's track list")));
    }
    Ok(cue(&text, path))
}

/// How many tracks, then each on a line of its own: its number, where it
/// starts, its type, its sectors' size, its file and an offset.
fn is_gdi(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let tracks = lines.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or_default();
    let lines: Vec<&str> = lines.collect();
    let numbered = |l: &&str| l.split_whitespace().take(4).filter(|w| w.parse::<u32>().is_ok()).count() == 4;
    tracks > 0 && lines.len() == tracks && lines.iter().all(numbered)
}

/// A cue sheet goes by its data tracks, those beside it; one of music alone
/// is no platform's.
fn cue(text: &str, path: &Path) -> Option<Header> {
    const CUE: &[&str] = &["cue"];
    let files = sheet::cue(text);
    let tracks: usize = files.iter().map(|f| f.tracks).sum();
    let mut data: Vec<&str> = files.iter().filter(|f| f.data).map(|f| f.name).collect();
    if tracks == 0 {
        return None;
    }
    if data.is_empty() {
        return Some(Header::format(CUE, For::None, "a cue sheet of music alone"));
    }
    data.dedup();
    for name in data {
        if let Some(Header { platform: platform @ For::Platform(_), why, .. }) = track(path, name) {
            return Some(Header::format(CUE, platform, format!("its track {name}: {why}")));
        }
    }
    Some(Header::format(CUE, For::Unsaid, "a cue sheet"))
}

/// What the track `name`, a file in the same folder as the list at `path`,
/// says; none for one elsewhere, or that can't be read: the list is then
/// known by its own words.
fn track(path: &Path, name: &str) -> Option<Header> {
    if name.contains(['/', '\\', ':']) || name == ".." {
        return None;
    }
    let at = path.with_file_name(name);
    // told: the list says it names a track with nothing to go by.
    if !std::fs::symlink_metadata(&at).ok()?.is_file() {
        return None;
    }
    // told: as above.
    let mut src = Source::new(File::open(at).ok()?).ok()?;
    let head = src.at(0, HEAD).ok()?;
    disc::read(&mut src, &head).ok()?
}
