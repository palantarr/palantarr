//! A comic book's file or release name: its series, volume, issue number
//! and year (`Saga v02 #013 (2019) (Digital).cbz`, `Batman (2016) #050`,
//! `All_Top_Comics_006_(1947).cbz`), and the catalogue ids it carries.
//! What follows the number (scan tags, an issue's own title) isn't part of
//! the series.

use std::collections::BTreeMap;

use crate::{ids, scheme};

/// What a comic's file or release name says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedComic {
    /// Empty when the name gives none (`001.cbz`, `Volume 2`).
    pub series: String,
    pub volume: Option<u32>,
    /// As written, its leading zeros dropped: `13`, `1.5`, `0`.
    pub number: Option<String>,
    pub year: Option<i32>,
    pub external_ids: BTreeMap<String, String>,
}

/// Comic book file extensions: the archives (zip, RAR, 7z, tar) and PDF.
pub const COMIC_EXTENSIONS: &[&str] = &["cbz", "cbr", "cb7", "cbt", "pdf"];

/// Whether `ext` (any case, with or without its `.`) is a comic book's.
pub fn is_comic_extension(ext: &str) -> bool {
    let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    COMIC_EXTENSIONS.contains(&ext.as_str())
}

/// Whether `path` names a comic book file, by its extension.
pub fn is_comic_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(is_comic_extension)
}

/// A comic's file name (a path's last part) or release name, parsed.
pub fn parse(input: &str) -> ParsedComic {
    let trimmed = input.trim();
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let stem = match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && is_comic_extension(ext) => stem,
        _ => base,
    };
    let (external_ids, rest) = ids::extract(stem);
    // Dots separate words only in a name without spaces (`Ms. Marvel 001`).
    let spaced = if rest.contains(' ') { rest.replace('_', " ") } else { rest.replace(['.', '_'], " ") };
    let toks = tokens(&spaced);

    let mut series: Vec<&str> = Vec::new();
    let (mut volume, mut number, mut year) = (None, None, None);
    let mut done = false;
    let mut i = 0;
    while i < toks.len() {
        let next = toks.get(i + 1);
        let next_word = next.and_then(Tok::word);
        match &toks[i] {
            Tok::Group(g) => {
                year = year.or_else(|| group_year(g));
                done |= !series.is_empty();
            }
            Tok::Word(w) => {
                let lower = w.to_lowercase();
                if let Some(n) = w.strip_prefix('#').and_then(|n| issue(n, true)) {
                    number = number.or(Some(n));
                    done = true;
                } else if let Some(v) = volume_tag(&lower) {
                    volume = volume.or(Some(v));
                    done = true;
                } else if ["vol", "vol.", "volume"].contains(&lower.as_str())
                    && let Some(v) = next_word.and_then(|n| n.parse().ok())
                {
                    volume = volume.or(Some(v));
                    done = true;
                    i += 1;
                } else if ["issue", "no", "no."].contains(&lower.as_str())
                    && let Some(n) = next_word.and_then(|n| issue(n.trim_start_matches('#'), true))
                {
                    number = number.or(Some(n));
                    done = true;
                    i += 1;
                } else if let Some(n) = issue(w, false) {
                    if done {
                        match (&number, as_year(w)) {
                            (None, _) => number = Some(n),
                            (Some(_), Some(y)) => year = year.or(Some(y)),
                            _ => {}
                        }
                    } else if series_word(series.is_empty(), next) {
                        series.push(w);
                    } else {
                        number = Some(n);
                        done = true;
                    }
                } else if !done {
                    series.push(w);
                }
            }
        }
        i += 1;
    }
    let series = series.join(" ").trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | ':' | ',')).to_owned();
    ParsedComic { series, volume, number, year, external_ids }
}

/// An issue's number as a file's metadata writes it (ComicInfo's `013`,
/// `1.5`, `1AU`), as a name's is read: none if it isn't one (`Annual 1`).
pub fn number(written: &str) -> Option<String> {
    issue(written.trim().trim_start_matches('#'), true)
}

/// The catalogue ids a comic's link names (ComicInfo's `Web`): a
/// ComicVine volume's, the series it's an issue of; a MangaDex title's.
pub fn web_ids(web: &str) -> BTreeMap<String, String> {
    let lower = web.to_ascii_lowercase();
    let mut ids = BTreeMap::new();
    if lower.contains("comicvine")
        && let Some(at) = lower.find("/4050-")
    {
        let digits: String = lower[at + 6..].chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            ids.insert(scheme::COMICVINE.to_owned(), digits);
        }
    }
    if let Some(at) = lower.find("mangadex.org/title/") {
        let id: String = lower[at + 19..].chars().take_while(|c| c.is_ascii_hexdigit() || *c == '-').collect();
        let groups: Vec<usize> = id.split('-').map(str::len).collect();
        if groups == [8, 4, 4, 4, 12] {
            ids.insert(scheme::MANGADEX.to_owned(), id);
        }
    }
    ids
}

/// A name's words and its bracketed groups, in order.
#[derive(Debug)]
enum Tok {
    Word(String),
    Group(String),
}

impl Tok {
    fn word(&self) -> Option<&str> {
        match self {
            Tok::Word(w) => Some(w),
            Tok::Group(_) => None,
        }
    }
}

fn tokens(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut chars = s.chars();
    let flush = |word: &mut String, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok::Word(std::mem::take(word)));
        }
    };
    while let Some(c) = chars.next() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            // A bracket closing nothing separates words.
            c if c.is_whitespace() || matches!(c, ')' | ']' | '}') => {
                flush(&mut word, &mut out);
                continue;
            }
            c => {
                word.push(c);
                continue;
            }
        };
        flush(&mut word, &mut out);
        let group: String = chars.by_ref().take_while(|g| *g != close).collect();
        out.push(Tok::Group(group.trim().to_owned()));
    }
    flush(&mut word, &mut out);
    out
}

/// Whether a bare number is still the series' (`2000 AD`, `Spider-Man
/// 2099 001`): the first word, with more words to come, or followed by
/// the issue's (`#1`) or another number that isn't a year.
fn series_word(first: bool, next: Option<&Tok>) -> bool {
    match next {
        Some(Tok::Word(n)) if n.strip_prefix('#').is_some_and(|n| issue(n, true).is_some()) => true,
        Some(Tok::Word(n)) if issue(n, false).is_some() => as_year(n).is_none(),
        Some(Tok::Word(_)) => first,
        _ => false,
    }
}

/// An issue's number, its leading zeros dropped: digits, a decimal part,
/// and (when `marked`, after `#` or `Issue`) a short suffix (`1AU`).
fn issue(s: &str, marked: bool) -> Option<String> {
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let (int, rest) = s.split_at(digits);
    let (frac, suffix) = match rest.strip_prefix('.') {
        Some(after) => {
            let n = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if n == 0 {
                return None;
            }
            (&after[..n], &after[n..])
        }
        None => ("", rest),
    };
    let suffix_ok = suffix.is_empty() || (marked && suffix.len() <= 3 && suffix.chars().all(char::is_alphabetic));
    if !suffix_ok {
        return None;
    }
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let frac = if frac.is_empty() { String::new() } else { format!(".{frac}") };
    Some(format!("{int}{frac}{}", suffix.to_lowercase()))
}

/// `v02`, `vol2`, `vol.2`.
fn volume_tag(lower: &str) -> Option<u32> {
    let n = lower.strip_prefix("vol.").or_else(|| lower.strip_prefix("vol")).or_else(|| lower.strip_prefix('v'))?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok()).flatten()
}

/// A plausible year: four digits, 1900 to 2099.
fn as_year(s: &str) -> Option<i32> {
    (s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
        .filter(|y| (1900..=2099).contains(y))
}

/// A group that's a year, or starts with one (`1939-06`).
fn group_year(g: &str) -> Option<i32> {
    let head = g.get(..4)?;
    let rest = &g[4..];
    (rest.is_empty() || rest.starts_with(['-', ' ', '/'])).then(|| as_year(head)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comicvine_volume_link_names_its_series() {
        let ids = web_ids("https://comicvine.gamespot.com/saga/4050-49901/");
        assert_eq!(ids.get(scheme::COMICVINE).map(String::as_str), Some("49901"));
        // An issue's link names the issue, not its series.
        assert!(web_ids("https://comicvine.gamespot.com/saga-1/4000-325403/").is_empty());
        assert!(web_ids("https://example.com/4050-1").is_empty());
    }

    #[test]
    fn a_mangadex_title_link_names_its_title() {
        let id = "a1c7c817-4e59-43b7-9365-09675a149a6f";
        let ids = web_ids(&format!("https://mangadex.org/title/{id}/one-piece"));
        assert_eq!(ids.get(scheme::MANGADEX).map(String::as_str), Some(id));
        assert_eq!(
            web_ids(&format!("https://MangaDex.org/title/{}", id.to_uppercase()))
                .get(scheme::MANGADEX)
                .map(String::as_str),
            Some(id)
        );
        // A chapter's link names the chapter, not its title.
        assert!(web_ids(&format!("https://mangadex.org/chapter/{id}")).is_empty());
        assert!(web_ids("https://mangadex.org/title/not-an-id").is_empty());
    }

    #[test]
    fn a_number_as_metadata_writes_it_is_read_as_a_names() {
        assert_eq!(number("013").as_deref(), Some("13"));
        assert_eq!(number(" #1.50 ").as_deref(), Some("1.50"));
        assert_eq!(number("1AU").as_deref(), Some("1au"));
        assert_eq!(number("Annual 1"), None);
        assert_eq!(number(""), None);
    }

    #[test]
    fn a_comic_file_is_known_by_its_extension() {
        assert!(is_comic_file(std::path::Path::new("Saga 001.CBZ")));
        assert!(is_comic_file(std::path::Path::new("a/b.cbr")));
        assert!(!is_comic_file(std::path::Path::new("Saga 001.mkv")));
        assert!(!is_comic_file(std::path::Path::new("Saga")));
    }
}
