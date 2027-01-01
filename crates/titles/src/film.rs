//! A film's file or release name: its title, year, edition, catalogue ids
//! and quality.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    ids, is_video_extension,
    quality::{ParsedQuality, parse_quality},
    release,
};

/// What a film's file or release name says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedFilm {
    pub title: String,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub quality: ParsedQuality,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

/// A film's file name (a path's last part, its video extension dropped; a
/// disc's folder by the one it's in) or release name, parsed.
pub fn parse(input: &str) -> ParsedFilm {
    let trimmed = crate::disc::named(input.trim());
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let stem = strip_video_extension(base);
    let (external_ids, without_tags) = ids::extract(stem);

    // Separators are spaces; brackets stay, as tokens, to find the year by.
    let normalized = split_joined(&normalize_separators(&without_tags));
    let edition = detect_edition(&normalized);
    let quality = parse_quality(&without_tags);

    // Tokenize to locate year and title boundary cleanly.
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    let (year, year_idx) = detect_year(&tokens);
    let tech_idx = first_technical_index(&tokens, year_idx);

    let title_end = match (year_idx, tech_idx) {
        (Some(y), Some(t)) => y.min(t),
        (Some(y), None) => y,
        (None, Some(t)) => t,
        (None, None) => tokens.len(),
    };
    // Tags before the year (`GERMAN.2026`, `Extended.Cut.2012`) aren't the
    // title's; its first word always is.
    let title_end = title_end - release::trailing_tags(&tokens[..title_end]).min(title_end.saturating_sub(1));

    let raw_title = if title_end > 0 {
        tokens[..title_end].join(" ")
    } else {
        // Fallback when year is at index 0 (e.g. "1917 (2019)" -> year_idx=1, but "1917.1080p" -> year_idx=0)
        tokens.first().copied().unwrap_or(stem).to_owned()
    };
    let title = clean_title(&raw_title);

    ParsedFilm { title, year, edition, quality, external_ids }
}

fn strip_video_extension(name: &str) -> &str {
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && is_video_extension(ext)
    {
        return stem;
    }
    name
}

fn normalize_separators(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '.' | '_' => out.push(' '),
            '(' | ')' | '[' | ']' | '{' | '}' => {
                out.push(' ');
                out.push(ch);
                out.push(' ');
            }
            _ => out.push(ch),
        }
    }
    out
}

/// `Title-1922` is `Title 1922`, and `trailer-1080p` `trailer 1080p`: a
/// year or a technical term joined to the title by a hyphen.
fn split_joined(s: &str) -> String {
    s.split_whitespace()
        .map(|tok| match tok.rsplit_once('-') {
            Some((head, tail)) if !head.is_empty() && (as_year(tail).is_some() || is_technical(tail)) => {
                format!("{head} {tail}")
            }
            _ => tok.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A plausible release year, alone or ending a list (`1926,`, `1922;`).
fn as_year(tok: &str) -> Option<i32> {
    let digits = tok.trim_end_matches([',', ';']);
    (digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
        .filter(|y| (1900..=2099).contains(y))
}

/// The bracket group around `idx`, if any: where it opens.
fn group_opening(tokens: &[&str], idx: usize) -> Option<usize> {
    let open = tokens[..idx].iter().rposition(|t| matches!(*t, "(" | "["))?;
    if tokens[open + 1..idx].iter().any(|t| matches!(*t, ")" | "]")) {
        return None;
    }
    tokens[idx + 1..].iter().any(|t| matches!(*t, ")" | "]")).then_some(open)
}

fn detect_edition(s: &str) -> Option<String> {
    let lower = s.to_ascii_lowercase();
    release::EDITIONS
        .iter()
        .find(|(_, phrases)| phrases.iter().any(|phrase| contains_phrase(&lower, phrase)))
        .map(|(edition, _)| (*edition).to_owned())
}

fn contains_phrase(haystack: &str, phrase: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(phrase) {
        let abs = start + pos;
        let before_ok = abs == 0 || !haystack[..abs].chars().next_back().is_some_and(char::is_alphanumeric);
        let after_idx = abs + phrase.len();
        let after_ok =
            after_idx >= haystack.len() || !haystack[after_idx..].chars().next().is_some_and(char::is_alphanumeric);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

/// Finds the release year token and its index in `tokens`.
/// Prefers the last valid 4-digit year (`1900..=2099`) that is not at index 0
/// (so `"2001 A Space Odyssey (1968)"` picks `1968`, and `"Blade Runner 2049 (2017)"` picks `2017`).
fn detect_year(tokens: &[&str]) -> (Option<i32>, Option<usize>) {
    let mut best: Option<(i32, usize, bool)> = None;
    for (idx, tok) in tokens.iter().enumerate() {
        if let Some(y) = as_year(tok) {
            let group = group_opening(tokens, idx);
            let in_parens = group.is_some();
            // Skip index 0 unless it's the only year we see later.
            if idx == 0 {
                continue;
            }
            // Prefer parenthesized years or later years before technical markers.
            let replace = match best {
                None => true,
                Some((_, _, prev_parens)) => in_parens || !prev_parens,
            };
            if replace {
                let boundary = group.unwrap_or(idx);
                best = Some((y, boundary, in_parens));
            }
        }
    }
    match best {
        Some((y, idx, _)) => (Some(y), Some(idx)),
        None => (None, None),
    }
}

fn first_technical_index(tokens: &[&str], year_idx: Option<usize>) -> Option<usize> {
    let limit = year_idx.unwrap_or(tokens.len());
    for (idx, tok) in tokens.iter().enumerate().take(limit) {
        if idx == 0 {
            continue;
        }
        if is_technical(tok) {
            // If preceded by an opening bracket/paren, cut before the bracket.
            if idx > 0 && matches!(tokens[idx - 1], "(" | "[" | "{") {
                return Some(idx - 1);
            }
            return Some(idx);
        }
    }
    None
}

/// Whether `tok` is a resolution, source, codec or audio term, which ends
/// a title.
fn is_technical(tok: &str) -> bool {
    matches!(
        tok.to_ascii_lowercase().as_str(),
        "2160p"
            | "1080p"
            | "1080i"
            | "720p"
            | "576p"
            | "480p"
            | "4k"
            | "uhd"
            | "remux"
            | "bluray"
            | "blu-ray"
            | "bdrip"
            | "brrip"
            | "web-dl"
            | "webdl"
            | "webrip"
            | "hdtv"
            | "dvdrip"
            | "x265"
            | "x264"
            | "hevc"
            | "av1"
            | "hdr"
            | "hdr10"
            | "dv"
            | "atmos"
            | "dts-hd"
            | "truehd"
    )
}

fn clean_title(raw: &str) -> String {
    let mut s = raw.replace(['(', ')', '[', ']', '{', '}'], " ");
    // Strip trailing hyphen/dash separators.
    s = s.trim().trim_end_matches(['-', '–', '—', ':']).trim().to_owned();
    // A title in quotes is the title without them.
    s = s.trim_matches(['"', '“', '”']).trim().to_owned();
    palantarr_sdk::collapse_whitespace(&s)
}
