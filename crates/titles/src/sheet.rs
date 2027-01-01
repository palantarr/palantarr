//! A disc's sheet: the text file naming a disc's data beside it (a cue
//! sheet, a GD-ROM's track list), or the discs of a set (a playlist). What
//! opens the disc opens its sheet. And which disc of several a name is.

/// The extensions of a disc's sheet, the one naming the others first.
const SHEETS: [&str; 6] = ["m3u", "cue", "gdi", "ccd", "toc", "mds"];

/// How large a sheet is read.
pub const SHEET_MAX: usize = 64 * 1024;

/// The words that number a disc.
const DISCS: [&str; 4] = ["disc", "disk", "cd", "dvd"];

/// Which kind of sheet the file at `path` is, by its extension: 0 the one
/// that names the others. None when it's no sheet.
pub fn rank(path: &str) -> Option<usize> {
    let (_, ext) = file_name(path).rsplit_once('.')?;
    SHEETS.iter().position(|s| s.eq_ignore_ascii_case(ext))
}

/// A file a cue sheet names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CueFile<'a> {
    pub name: &'a str,
    pub tracks: usize,
    /// Whether one of its tracks isn't music.
    pub data: bool,
}

/// The files the cue sheet `text` names, in order.
pub fn cue(text: &str) -> Vec<CueFile<'_>> {
    let mut files: Vec<CueFile<'_>> = vec![];
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = after(line, "FILE") {
            files.push(CueFile { name: first(name), tracks: 0, data: false });
        } else if let Some(track) = after(line, "TRACK")
            && let Some(file) = files.last_mut()
        {
            file.tracks += 1;
            file.data |= !track.trim_end().to_ascii_uppercase().ends_with("AUDIO");
        }
    }
    files
}

/// The files the sheet at `path`, reading `text`, names: `/`-separated, from
/// its own folder, in order, each once. One that leads out of that folder
/// isn't named. A sheet whose format holds no names (`.ccd`, `.mds`) goes
/// with the files of its own name.
pub fn named(path: &str, text: &str) -> Vec<String> {
    let name = file_name(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let of_its_name = |all: &[&str]| all.iter().map(|ext| format!("{stem}.{ext}")).collect::<Vec<_>>();
    let lines = || text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
    let owned = |found: Vec<&str>| found.into_iter().map(str::to_owned).collect::<Vec<_>>();
    let found = match rank(path).map(|r| SHEETS[r]) {
        Some("m3u") => {
            owned(lines().filter(|l| !l.starts_with('#')).map(|l| l.split('|').next().unwrap_or(l).trim()).collect())
        }
        Some("cue") => owned(cue(text).into_iter().map(|f| f.name).collect()),
        Some("gdi") => owned(lines().skip(1).filter_map(gdi_file).collect()),
        Some("toc") => owned(
            lines()
                .filter_map(|l| ["DATAFILE", "AUDIOFILE", "FILE"].iter().find_map(|w| after(l, w)).map(first))
                .collect(),
        ),
        Some("ccd") => of_its_name(&["img", "sub"]),
        Some("mds") => of_its_name(&["mdf"]),
        _ => vec![],
    };
    let mut kept: Vec<String> = vec![];
    for name in found.iter().filter_map(|n| beside(n)) {
        if !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

/// `name` without the mark of the disc it is of several (`(Disc 2 of 3)`,
/// `[CD1]`, a trailing `disc 2`), and which; none when it has no such mark.
/// All of `name` may be one.
pub fn disc(name: &str) -> Option<(String, u32)> {
    in_brackets(name).or_else(|| trailing(name))
}

/// The mark in a `(…)` or `[…]` of its own.
fn in_brackets(name: &str) -> Option<(String, u32)> {
    for (from, open) in name.char_indices().filter(|(_, c)| "([".contains(*c)) {
        let close = if open == '(' { ')' } else { ']' };
        let Some(len) = name[from..].find(close) else { continue };
        let Some(n) = numbered(&name[from + 1..from + len], true) else { continue };
        let (before, after) = (name[..from].trim_end(), &name[from + len + 1..]);
        return Some((trimmed(&format!("{before}{after}")), n));
    }
    None
}

/// The mark at the end of a name, or before its first tag.
fn trailing(name: &str) -> Option<(String, u32)> {
    let tags = name.find(['(', '[']).unwrap_or(name.len());
    let (plain, tags) = (name[..tags].trim_end_matches(SEPARATORS), &name[tags..]);
    // Its last word, then its last two: `cd2`, `disc 2`.
    let mut at = plain.len();
    for _ in 0..2 {
        at = plain[..at].trim_end_matches(SEPARATORS).rfind(SEPARATORS).map_or(0, |i| i + 1);
        if let Some(n) = numbered(&plain[at..], false) {
            let title = plain[..at].trim_end_matches(SEPARATORS);
            let space = if title.is_empty() || tags.is_empty() { "" } else { " " };
            return Some((trimmed(&format!("{title}{space}{tags}")), n));
        }
    }
    None
}

const SEPARATORS: [char; 4] = [' ', '_', '.', '-'];

/// The number `text` gives a disc, all of it or, with `more`, its start: a
/// letter too then, as disks are named.
fn numbered(text: &str, more: bool) -> Option<u32> {
    let text = text.trim().to_ascii_lowercase();
    let word = DISCS.iter().find(|w| text.starts_with(**w))?;
    let rest = text[word.len()..].trim_start_matches([' ', '_', '.', '-', '#']);
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (said, after) = rest.split_at(if digits == 0 { rest.len().min(1) } else { digits });
    let ends = if more { !after.starts_with(|c: char| c.is_alphanumeric()) } else { after.is_empty() };
    let number = match said.as_bytes() {
        [letter @ b'a'..=b'h'] if more => u32::from(letter - b'a') + 1,
        _ => said.parse().ok().filter(|n| (1..=99).contains(n))?,
    };
    ends.then_some(number)
}

fn trimmed(name: &str) -> String {
    name.trim_end_matches([' ', '_', '-', ',', ':']).trim().to_owned()
}

/// The file on a line of a GD-ROM's track list: after its number, where it
/// starts, its type and its sectors' size.
fn gdi_file(line: &str) -> Option<&str> {
    let mut rest = line;
    for _ in 0..4 {
        rest = rest.split_once(char::is_whitespace)?.1.trim_start();
    }
    Some(first(rest)).filter(|f| !f.is_empty())
}

/// What follows `word` on `line`.
fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let (said, rest) = line.split_once(char::is_whitespace)?;
    said.eq_ignore_ascii_case(word).then(|| rest.trim_start())
}

/// The first of `text`'s words, or all between its quotes.
fn first(text: &str) -> &str {
    match text.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(quoted),
        None => text.split_whitespace().next().unwrap_or(text),
    }
}

/// `name` as a path from the sheet's folder, unless it leads out of it.
fn beside(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    let parts: Vec<&str> = name.split('/').filter(|p| *p != ".").collect();
    let sound = !parts.is_empty() && !parts.iter().any(|p| p.is_empty() || *p == ".." || p.contains(':'));
    sound.then(|| parts.join("/"))
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
