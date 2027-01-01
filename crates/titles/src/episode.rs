//! An episode's file or release name (a series, its season and episodes, a
//! daily show's date or a season pack), and a series folder's name.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::{
    ids, is_video_extension,
    quality::{ParsedQuality, parse_quality},
    release,
};

/// Episode / season identification extracted from a filename or release title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EpisodeMatch {
    /// One or more numbered episodes within a season (e.g. `S01E02`, `S01E01-E02`, `1x04`).
    Standard { season: u32, episodes: Vec<u32> },
    /// Daily show identified by air date (`YYYY-MM-DD`).
    Daily { air_date: String },
    /// Complete season or multi-season pack (e.g. `S01`, `Season 02`, `S01-S03`).
    SeasonPack { seasons: Vec<u32> },
    /// An episode numbered with no season (`Ep.1`, `Episode 12`, `E05`):
    /// which season it's in, or whether it counts across them, is the
    /// series' to say.
    Numbered { episode: u32 },
}

/// Complete parse result for a TV episode file or release name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEpisode {
    pub series_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_match: Option<EpisodeMatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_title: Option<String>,
    pub quality: ParsedQuality,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

/// Metadata extracted from a series root folder name such as
/// `"Breaking Bad (2008) {tvdb-81189} {tmdb-1396}"`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedSeriesFolder {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
}

/// Parses a series folder name (e.g. `"The Expanse (2015) {tvdb-280619}"`) into title, year, and external IDs.
pub fn parse_series_folder(folder_name: &str) -> ParsedSeriesFolder {
    let (external_ids, without_ids) = ids::extract(folder_name);
    let (title, year) = extract_trailing_year(&without_ids);
    ParsedSeriesFolder { title: clean_title(&title), year, external_ids }
}

/// Parses a TV episode filename or release name (optionally with an extension).
pub fn parse(raw: &str) -> ParsedEpisode {
    let trimmed = raw.trim();
    // Strip leading directory path if present.
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);

    // Strip known video extension if present.
    let (stem, extension) = match base.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && is_video_extension(ext) => (s, Some(ext.to_ascii_lowercase())),
        _ => (base, None),
    };

    let (external_ids, without_ids) = ids::extract(stem);

    // Strip leading bracketed subgroup tags such as `[SubGroup]` for cleaner title parsing.
    let without_lead_group = strip_leading_brackets(&without_ids);

    // Locate episode marker in priority order: SxxExx -> NxNN -> YYYY-MM-DD
    // -> ` - 13` -> Season pack -> Ep.N -> Part N.
    let found = find_sxxexx_marker(&without_lead_group)
        .or_else(|| find_nxnn_marker(&without_lead_group))
        .or_else(|| find_daily_date_marker(&without_lead_group))
        .or_else(|| find_dash_number_marker(&without_lead_group))
        .or_else(|| find_season_pack_marker(&without_lead_group))
        .or_else(|| find_numbered_marker(&without_lead_group))
        .or_else(|| find_part_marker(&without_lead_group));

    let quality = parse_quality(&without_lead_group);

    let (series_raw, episode_match, tail_raw) = match found {
        Some((start, end, ep_match)) => (&without_lead_group[..start], Some(ep_match), &without_lead_group[end..]),
        None => (without_lead_group.as_str(), None, ""),
    };

    let (series_clean_raw, year) = extract_trailing_year(&clean_title(series_raw));
    let series_title = clean_title(&series_clean_raw);
    let episode_title = extract_episode_title(tail_raw);

    ParsedEpisode { series_title, year, episode_match, episode_title, quality, extension, external_ids }
}

/// The one season a folder's name holds (`Season 1`, `S01`, a season
/// pack's folder; `Specials`, season 0); none for none or several.
pub fn season_folder(name: &str) -> Option<u32> {
    let plain = name.trim().to_ascii_lowercase().replace(['.', '_', '-'], " ");
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if matches!(plain.as_str(), "specials" | "special") {
        return Some(0);
    }
    let number = plain.strip_prefix("season").or_else(|| plain.strip_prefix('s')).map(str::trim_start);
    if number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b == b'0')) {
        return Some(0);
    }
    match parse(name).episode_match {
        Some(EpisodeMatch::SeasonPack { seasons }) if seasons.len() == 1 => Some(seasons[0]),
        _ => None,
    }
}

/// The season a title's part names (`s2`, `S03`, as a report or request
/// gives it), if it names one.
pub fn season_part(part: &str) -> Option<u32> {
    let n: u32 = part.trim().strip_prefix(['s', 'S'])?.parse().ok()?;
    (n > 0).then_some(n)
}

/// An episode's part id (`s1e3`): its season (0, the specials') and number.
pub fn episode_id(season: u32, episode: u32) -> String {
    format!("s{season}e{episode}")
}

/// An episode as a series' part ([`episode_id`]): `E03 · Its Title`, or
/// `Episode 03` untitled, marked when it isn't monitored; on hand or not,
/// and the day it aired (`YYYY-MM-DD`).
pub fn episode_item_part(
    season: u32,
    episode: u32,
    title: Option<&str>,
    monitored: bool,
    on_hand: bool,
    aired: Option<String>,
) -> palantarr_sdk::ItemPart {
    let named = match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("E{episode:02} · {t}"),
        None => format!("Episode {episode:02}"),
    };
    palantarr_sdk::ItemPart {
        id: episode_id(season, episode),
        label: if monitored { named } else { format!("{named} (unmonitored)") },
        kind: Some("episode".into()),
        number: Some(episode),
        available: on_hand,
        released: aired,
        ..Default::default()
    }
}

/// A season as a series' part (`s2`, `Season 2 (3/7)`): `have` of its
/// `total` episodes on hand (no count when `total` is 0), holding
/// `episodes`. On hand when all of them are.
pub fn season_item_part(
    season: u32,
    have: usize,
    total: usize,
    episodes: Vec<palantarr_sdk::ItemPart>,
) -> palantarr_sdk::ItemPart {
    palantarr_sdk::ItemPart {
        id: format!("s{season}"),
        label: match total {
            0 => format!("Season {season}"),
            _ => format!("Season {season} ({have}/{total})"),
        },
        kind: Some("season".into()),
        number: Some(season),
        available: total > 0 && have >= total,
        parts: episodes,
        ..Default::default()
    }
}

/// A series' counts, as its fields: its seasons, its episodes on disk, of
/// how many, and how many are missing. Its item and its row in a dataset
/// alike: see [`Counts`].
pub fn count_fields() -> [palantarr_sdk::Field; 4] {
    use palantarr_sdk::{Field, FieldKind};
    [
        Field::new("seasons", "Seasons", FieldKind::Number),
        Field::new("episodes_have", "Episodes on disk", FieldKind::Number),
        Field::new("episodes_total", "Total episodes", FieldKind::Number),
        Field::new("missing_episodes", "Missing episodes", FieldKind::Number),
    ]
}

/// A series' counts, as whoever keeps it counts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub seasons: u64,
    /// Episodes on disk.
    pub have: u64,
    /// Episodes, all told.
    pub total: u64,
    /// Episodes wanted and not on disk.
    pub missing: u64,
}

impl Counts {
    /// As [`count_fields`] names them.
    pub fn fields(&self) -> [(String, serde_json::Value); 4] {
        [
            ("seasons".into(), self.seasons.into()),
            ("episodes_have".into(), self.have.into()),
            ("episodes_total".into(), self.total.into()),
            ("missing_episodes".into(), self.missing.into()),
        ]
    }
}

/// The episode a file named by its number alone is (`02.mkv`, `E02`,
/// `Episode 2`, `02 - Its Title.mkv`), its season left to its folder.
pub fn bare_episode(name: &str) -> Option<u32> {
    let parsed = parse(name);
    match parsed.episode_match {
        Some(EpisodeMatch::Numbered { episode }) if parsed.series_title.is_empty() => Some(episode),
        // No marker: a number leading the name (its title may follow).
        None => {
            let rest = parsed.series_title.as_str();
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let after = rest[digits..].chars().next();
            ((1..=3).contains(&digits) && after.is_none_or(|c| matches!(c, ' ' | '-')))
                .then(|| rest[..digits].parse().ok())
                .flatten()
        }
        _ => None,
    }
}

fn strip_leading_brackets(s: &str) -> String {
    let mut rest = s.trim();
    while rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            rest = rest[end + 1..].trim_start();
        } else {
            break;
        }
    }
    rest.to_owned()
}

/// Reads the extensions after a marker's first episode, from `end`: `E02`,
/// `-E02`, `-02`, `&E02`, `.E02`. Adds their episodes; returns where they
/// end.
fn extend_episodes(s: &str, mut end: usize, episodes: &mut Vec<u32>) -> usize {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let first_ep = episodes[0];
    loop {
        let cur = end;
        // Case 1: consecutive `E02` (e.g. S01E01E02)
        if cur < len && (bytes[cur] == b'E' || bytes[cur] == b'e') {
            let d_start = cur + 1;
            let d_end = digits_to(bytes, d_start, 4);
            if d_end > d_start
                && let Ok(ep) = s[d_start..d_end].parse::<u32>()
            {
                if !episodes.contains(&ep) {
                    episodes.push(ep);
                }
                end = d_end;
                continue;
            }
        }
        // Case 2: `-E03` or `-03` range
        if cur < len && matches!(bytes[cur], b'-' | b'&' | b'+') {
            let mut q = cur + 1;
            let explicit_e = if q < len && (bytes[q] == b'E' || bytes[q] == b'e') {
                q += 1;
                true
            } else {
                false
            };
            let d_start = q;
            let d_end = digits_to(bytes, d_start, 4);
            if d_end > d_start
                && is_boundary_after(bytes, d_end)
                && let Ok(last_ep) = s[d_start..d_end].parse::<u32>()
            {
                let prev = *episodes.last().unwrap_or(&first_ep);
                // Avoid eating a 4-digit year like `-2024` unless prefixed with E
                if (explicit_e || (d_end - d_start <= 3 && last_ep <= 200)) && last_ep > prev && last_ep - prev <= 24 {
                    if bytes[cur] == b'-' {
                        for ep in (prev + 1)..=last_ep {
                            if !episodes.contains(&ep) {
                                episodes.push(ep);
                            }
                        }
                    } else if !episodes.contains(&last_ep) {
                        episodes.push(last_ep);
                    }
                    end = d_end;
                    continue;
                }
            }
        }
        // Case 3: `.E02` after a dotted marker (`S01.E01.E02`)
        if let Some((ep, d_end)) = dotted_number(s, cur, b'E')
            && episodes.last().is_some_and(|last| ep > *last)
        {
            episodes.push(ep);
            end = d_end;
            continue;
        }
        break;
    }
    end
}

/// Finds standard `S01E02`, `S01E01-E02`, `S01E01-02`, `S01E01E02`, `S01.E02` markers.
fn find_sxxexx_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i + 3 < len {
        if (bytes[i] == b'S' || bytes[i] == b's') && is_boundary_before(bytes, i) {
            let mut p = i + 1;
            let s_start = p;
            p = digits_to(bytes, s_start, 4);
            if p > s_start {
                let season_str = &s[s_start..p];
                // Optional separator between Sxx and Exx
                let sep_p = p;
                if p < len && matches!(bytes[p], b'.' | b'_' | b' ' | b'-') {
                    p += 1;
                }
                if p < len && (bytes[p] == b'E' || bytes[p] == b'e') {
                    p += 1;
                    let e_start = p;
                    p = digits_to(bytes, e_start, 4);
                    if p > e_start {
                        let Ok(season) = season_str.parse::<u32>() else {
                            i += 1;
                            continue;
                        };
                        let Ok(first_ep) = s[e_start..p].parse::<u32>() else {
                            i += 1;
                            continue;
                        };
                        let mut episodes = vec![first_ep];
                        let end = extend_episodes(s, p, &mut episodes);
                        let end = version_end(bytes, end);

                        if is_boundary_after(bytes, end) {
                            return Some((i, end, EpisodeMatch::Standard { season, episodes }));
                        }
                    }
                } else {
                    let _ = sep_p;
                }
            }
        }
        i += 1;
    }

    None
}

/// Finds `1x02`, `01x02`, `1x01-02`, `1x01x02` markers.
fn find_nxnn_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i + 2 < len {
        if bytes[i].is_ascii_digit() && is_boundary_before(bytes, i) {
            let s_start = i;
            let p = digits_to(bytes, s_start, 3);
            if p > s_start && p < len && (bytes[p] == b'x' || bytes[p] == b'X') {
                let e_start = p + 1;
                let q = digits_to(bytes, e_start, 3);
                // Guard against resolutions like `1920x1080`
                let s_len = p - s_start;
                let e_len = q - e_start;
                if e_len > 0 && s_len <= 2 && e_len <= 3 {
                    let Ok(season) = s[s_start..p].parse::<u32>() else {
                        i += 1;
                        continue;
                    };
                    let Ok(first_ep) = s[e_start..q].parse::<u32>() else {
                        i += 1;
                        continue;
                    };
                    if season <= 99 && first_ep <= 200 {
                        let mut episodes = vec![first_ep];
                        let mut end = q;
                        // Multi-episode `-02` or `x02`
                        if end < len && matches!(bytes[end], b'-' | b'x' | b'X') {
                            let sep = bytes[end];
                            let d_start = end + 1;
                            let d_end = digits_to(bytes, d_start, 3);
                            if d_end > d_start
                                && is_boundary_after(bytes, d_end)
                                && let Ok(second_ep) = s[d_start..d_end].parse::<u32>()
                                && second_ep > first_ep
                                && second_ep - first_ep <= 24
                            {
                                if sep == b'-' {
                                    for ep in (first_ep + 1)..=second_ep {
                                        episodes.push(ep);
                                    }
                                } else {
                                    episodes.push(second_ep);
                                }
                                end = d_end;
                            }
                        }
                        if is_boundary_after(bytes, end) {
                            return Some((s_start, end, EpisodeMatch::Standard { season, episodes }));
                        }
                    }
                }
            }
        }
        i += 1;
    }

    None
}

/// Finds daily show air dates like `2026-11-27`, `2026.11.27`, or `2026_11_27`.
fn find_daily_date_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    if len < 10 {
        return None;
    }

    for i in 0..=(len - 10) {
        if !is_boundary_before(bytes, i) || !is_boundary_after(bytes, i + 10) {
            continue;
        }
        let sep1 = bytes[i + 4];
        let sep2 = bytes[i + 7];
        if sep1 != sep2 || !matches!(sep1, b'-' | b'.' | b'_' | b' ') {
            continue;
        }
        // Digits checked as bytes first: a slice must not cut a character.
        let digits = |r: std::ops::Range<usize>| bytes[r].iter().all(u8::is_ascii_digit);
        if digits(i..i + 4) && digits(i + 5..i + 7) && digits(i + 8..i + 10) {
            let (y, m, d) = (&s[i..i + 4], &s[i + 5..i + 7], &s[i + 8..i + 10]);
            let Ok(year) = y.parse::<i32>() else { continue };
            let Ok(month) = m.parse::<u32>() else { continue };
            let Ok(day) = d.parse::<u32>() else { continue };
            if (1950..=2100).contains(&year) && NaiveDate::from_ymd_opt(year, month, day).is_some() {
                return Some((i, i + 10, EpisodeMatch::Daily { air_date: format!("{year:04}-{month:02}-{day:02}") }));
            }
        }
    }

    None
}

/// Where the digits from `start` end, reading at most `max` of them.
fn digits_to(bytes: &[u8], start: usize, max: usize) -> usize {
    bytes[start.min(bytes.len())..].iter().take(max).take_while(|b| b.is_ascii_digit()).count() + start.min(bytes.len())
}

/// Finds season pack markers like `S01`, `S01-S03`, `Season 01`, `Season.1`, `Complete Season 2`.
fn find_season_pack_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    let len = bytes.len();

    // Pass 1: `S01` or `S01-S03`
    let mut i = 0;
    while i + 1 < len {
        if (bytes[i] == b'S' || bytes[i] == b's') && is_boundary_before(bytes, i) {
            let p = digits_to(bytes, i + 1, 3);
            if p > i + 1
                && is_boundary_after(bytes, p)
                && let Ok(first_s) = s[i + 1..p].parse::<u32>()
                && (1..=99).contains(&first_s)
            {
                let mut seasons = vec![first_s];
                let mut end = p;
                // Optional range `-S03`
                if end + 2 < len && bytes[end] == b'-' && (bytes[end + 1] == b'S' || bytes[end + 1] == b's') {
                    let d_start = end + 2;
                    let d_end = digits_to(bytes, d_start, 3);
                    if d_end > d_start
                        && is_boundary_after(bytes, d_end)
                        && let Ok(last_s) = s[d_start..d_end].parse::<u32>()
                        && last_s > first_s
                        && last_s - first_s <= 40
                    {
                        seasons = (first_s..=last_s).collect();
                        end = d_end;
                    }
                }
                // Or listed one by one: `S01.S02.S03`
                while let Some((n, d_end)) =
                    dotted_number(s, end, b'S').filter(|(n, _)| seasons.last().is_some_and(|last| n > last))
                {
                    seasons.push(n);
                    end = d_end;
                }
                return Some((i, end, EpisodeMatch::SeasonPack { seasons }));
            }
        }
        i += 1;
    }

    // Pass 2: `Season 1` / `Season.02` / `Complete Season 1`
    let lower = s.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("season") {
        let start = search_from + rel;
        search_from = start + 6;
        if !is_boundary_before(bytes, start) {
            continue;
        }
        let mut p = start + 6;
        while p < len && matches!(bytes[p], b' ' | b'.' | b'_' | b'-') {
            p += 1;
        }
        let d_start = p;
        p = digits_to(bytes, d_start, 3);
        if p > d_start
            && is_boundary_after(bytes, p)
            && let Ok(n) = s[d_start..p].parse::<u32>()
            && (1..=99).contains(&n)
        {
            // Back up to include leading `"Complete "` if present.
            let mut effective_start = start;
            let prefix = lower[..start].trim_end_matches([' ', '.', '_', '-']);
            if let Some(comp_pos) = prefix.rfind("complete")
                && comp_pos + 8 == prefix.len()
                && is_boundary_before(bytes, comp_pos)
            {
                effective_start = comp_pos;
            }
            return Some((effective_start, p, EpisodeMatch::SeasonPack { seasons: vec![n] }));
        }
    }

    None
}

/// Finds a season-less episode number: `Ep.1`, `Ep 01`, `EP01`,
/// `Episode_12`, `E05`. A lone `E` takes two digits or three (`E3` is as
/// often a name), none takes four (`EP 1997` is a year); `Part 1` is
/// [`find_part_marker`]'s.
fn find_numbered_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    let lower = s.to_ascii_lowercase();
    lower.match_indices('e').find_map(|(i, _)| {
        if !is_boundary_before(bytes, i) {
            return None;
        }
        let word = ["episode", "ep"].into_iter().find(|w| lower[i..].starts_with(w));
        let mut p = i + word.map_or(1, str::len);
        if word.is_some() {
            while p < bytes.len() && matches!(bytes[p], b' ' | b'.' | b'_' | b'-') {
                p += 1;
            }
        }
        let start = p;
        p = digits_to(bytes, start, 4);
        let fewest = if word.is_some() { 1 } else { 2 };
        let episode = s[start..p].parse::<u32>().ok().filter(|e| *e > 0)?;
        ((fewest..=3).contains(&(p - start)) && is_boundary_after(bytes, p)).then_some((
            i,
            p,
            EpisodeMatch::Numbered { episode },
        ))
    })
}

/// Finds a fansub's number after a dash (`Title - 13`, `Title - 1087`,
/// `Title - 13v2`): an episode's absolute number, with no season; after a
/// season (`Title S2 - 04`), that season's episode. A year (`- 2019`)
/// isn't one.
fn find_dash_number_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    s.match_indices(" - ").find_map(|(dash, sep)| {
        let start = dash + sep.len();
        let digits_end = digits_to(bytes, start, 5);
        let width = digits_end - start;
        let episode = s[start..digits_end].parse::<u32>().ok().filter(|e| *e > 0)?;
        let end = version_end(bytes, digits_end);
        let year = width == 4 && (1900..=2099).contains(&episode);
        if !(1..=4).contains(&width) || year || !is_boundary_after(bytes, end) {
            return None;
        }
        Some(match season_before(s, dash) {
            Some((at, season)) => (at, end, EpisodeMatch::Standard { season, episodes: vec![episode] }),
            None => (dash, end, EpisodeMatch::Numbered { episode }),
        })
    })
}

/// The season the word that ends `s[..end]` names (`S2`, `s01`), and
/// where it starts.
fn season_before(s: &str, end: usize) -> Option<(usize, u32)> {
    let head = &s[..end];
    let at = head.rfind(' ').map_or(0, |i| i + 1);
    let n = head[at..].strip_prefix(['S', 's'])?;
    let digits = (1..=2).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    let season = n.parse::<u32>().ok().filter(|s| digits && *s > 0)?;
    Some((at, season))
}

/// Finds a miniseries' `Part 3` (`Part.3`, `Part_03`): an episode only in
/// a name with no year, as a film's part has one (`Part 2 (2019)`).
fn find_part_marker(s: &str) -> Option<(usize, usize, EpisodeMatch)> {
    let bytes = s.as_bytes();
    if has_year(bytes) {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    lower.match_indices("part").find_map(|(i, word)| {
        let after = i + word.len();
        let start = after + bytes[after..].iter().take_while(|b| matches!(b, b' ' | b'.' | b'_')).count();
        let end = digits_to(bytes, start, 3);
        let episode = s[start..end].parse::<u32>().ok().filter(|e| *e > 0)?;
        let marked = is_boundary_before(bytes, i) && start > after && (1..=2).contains(&(end - start));
        (marked && is_boundary_after(bytes, end)).then_some((i, end, EpisodeMatch::Numbered { episode }))
    })
}

/// Whether a word of `bytes` is a year (`1900` to `2099`).
fn has_year(bytes: &[u8]) -> bool {
    (0..bytes.len().saturating_sub(3)).any(|i| {
        let end = digits_to(bytes, i, 5);
        end - i == 4
            && is_boundary_before(bytes, i)
            && is_boundary_after(bytes, end)
            && matches!(&bytes[i..i + 2], b"19" | b"20")
    })
}

/// Where a release's version after its episode (`v2`, as in `S01E01v2` or
/// `- 13v2`) ends, if one starts at `at`; else `at`.
fn version_end(bytes: &[u8], at: usize) -> usize {
    let version = bytes.get(at).is_some_and(|b| b.eq_ignore_ascii_case(&b'v'))
        && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
        && is_boundary_after(bytes, at + 2);
    if version { at + 2 } else { at }
}

/// The number after `letter` (either case) at `at`, behind a separator
/// (`.E02`, `.S03`), and where it ends: two digits or three, then a
/// word's end.
fn dotted_number(s: &str, at: usize, letter: u8) -> Option<(u32, usize)> {
    let bytes = s.as_bytes();
    if !matches!(bytes.get(at), Some(b'.' | b'_' | b' '))
        || !bytes.get(at + 1).is_some_and(|b| b.eq_ignore_ascii_case(&letter))
    {
        return None;
    }
    let start = at + 2;
    let end = start + bytes[start..].iter().take(3).take_while(|b| b.is_ascii_digit()).count();
    if !(2..=3).contains(&(end - start)) || !is_boundary_after(bytes, end) {
        return None;
    }
    Some((s[start..end].parse().ok()?, end))
}

fn is_boundary_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric()
}

fn is_boundary_after(bytes: &[u8], idx: usize) -> bool {
    idx >= bytes.len() || !bytes[idx].is_ascii_alphanumeric()
}

fn extract_trailing_year(s: &str) -> (String, Option<i32>) {
    let trimmed = s.trim();
    // Form 1: `Title (2015)`
    if let Some(open) = trimmed.rfind('(')
        && trimmed.ends_with(')')
    {
        let inner = trimmed[open + 1..trimmed.len() - 1].trim();
        if inner.len() == 4
            && inner.bytes().all(|b| b.is_ascii_digit())
            && let Ok(y) = inner.parse::<i32>()
            && (1930..=2100).contains(&y)
        {
            return (trimmed[..open].trim().to_owned(), Some(y));
        }
    }
    // Form 2: `Title 2015` at the very end when preceded by a space
    if let Some((head, tail)) = trimmed.rsplit_once(' ')
        && !head.trim().is_empty()
        && tail.len() == 4
        && tail.bytes().all(|b| b.is_ascii_digit())
        && let Ok(y) = tail.parse::<i32>()
        && (1930..=2100).contains(&y)
    {
        return (head.trim().to_owned(), Some(y));
    }
    (trimmed.to_owned(), None)
}

fn clean_title(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| match c {
            '.' | '_' => ' ',
            other => other,
        })
        .collect();
    let trimmed = replaced
        .trim()
        .trim_matches(|c: char| matches!(c, '-' | ':' | '|' | ' '))
        .trim_end_matches(['(', '[', '-', ':', '|', ' ']);
    palantarr_sdk::collapse_whitespace(trimmed)
}

fn extract_episode_title(tail: &str) -> Option<String> {
    let cleaned = tail.trim_start_matches([' ', '.', '_', '-', ':', ')', ']']);
    if cleaned.is_empty() {
        return None;
    }
    // Collect tokens up to the first known quality/release/group token.
    let mut words = Vec::new();
    let mut stopped = false;
    for raw_tok in cleaned.split(['.', '_', ' ']) {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        if tok == "-" {
            if !words.is_empty() {
                stopped = true;
                break;
            }
            continue;
        }
        let lower = tok.trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')')).to_ascii_lowercase();
        if is_release_stop_token(&lower) {
            stopped = true;
            break;
        }
        // Trailing `-GROUP` attached to the last word
        if let Some((head, group)) = tok.split_once('-')
            && !head.is_empty()
            && !group.is_empty()
            && group.chars().all(|c| c.is_ascii_alphanumeric())
            && is_likely_release_group(group)
        {
            words.push(head);
            stopped = true;
            break;
        }
        words.push(tok);
    }
    // Before the quality, its tags (`German.DL`, `DIRFIX`) aren't the
    // title's; a name that ends on its title keeps every word.
    if stopped {
        words.truncate(words.len() - release::trailing_tags(&words));
    }
    let joined = palantarr_sdk::collapse_whitespace(&words.join(" "));
    let joined = joined.trim_matches(|c: char| matches!(c, '-' | ':' | ' ')).to_owned();
    if joined.is_empty() { None } else { Some(joined) }
}

/// A word a name's quality says (its resolution, source or codec, as
/// [`parse_quality`] reads them), or one of its other tags: where an
/// episode's title has ended.
fn is_release_stop_token(lower: &str) -> bool {
    let quality = parse_quality(lower);
    quality.named().is_some()
        || quality.codec.is_some()
        || matches!(
            lower,
            "aac"
                | "aac2"
                | "ac3"
                | "ddp5"
                | "dd5"
                | "ddp"
                | "eac3"
                | "dts"
                | "truehd"
                | "atmos"
                | "flac"
                | "10bit"
                | "hdr"
                | "hdr10"
                | "dv"
                | "proper"
                | "repack"
                | "internal"
                | "complete"
                | "multi"
                | "amzn"
                | "nf"
                | "dsnp"
                | "hmax"
                | "atvp"
        )
}

fn is_likely_release_group(s: &str) -> bool {
    s.len() >= 2 && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::{Resolution, Source};

    #[test]
    fn counts_are_named_as_their_fields_declare_them() {
        let counts = Counts { seasons: 2, have: 5, total: 8, missing: 3 }.fields();
        let named: Vec<&str> = counts.iter().map(|(id, _)| id.as_str()).collect();
        let declared: Vec<String> = count_fields().into_iter().map(|f| f.id).collect();
        assert_eq!(named, declared);
        let values: Vec<serde_json::Value> = counts.into_iter().map(|(_, v)| v).collect();
        assert_eq!(values, [2, 5, 8, 3]);
    }

    #[test]
    fn parses_folder_with_external_ids() {
        let parsed = parse_series_folder("Breaking Bad (2008) {tvdb-81189} {tmdb-1396} {imdb-tt0903747}");
        assert_eq!(parsed.title, "Breaking Bad");
        assert_eq!(parsed.year, Some(2008));
        assert_eq!(parsed.external_ids.get("tvdb").map(String::as_str), Some("81189"));
        assert_eq!(parsed.external_ids.get("tmdb").map(String::as_str), Some("1396"));
        assert_eq!(parsed.external_ids.get("imdb").map(String::as_str), Some("tt0903747"));
    }

    #[test]
    fn parses_standard_and_multi_episodes() {
        let ep = parse("Severance.S01E01-E02.Good.News.About.Hell.2160p.ATVP.WEB-DL.H265-NTb.mkv");
        assert_eq!(ep.series_title, "Severance");
        assert_eq!(ep.episode_match, Some(EpisodeMatch::Standard { season: 1, episodes: vec![1, 2] }));
        assert_eq!(ep.episode_title.as_deref(), Some("Good News About Hell"));
        assert_eq!(ep.quality.resolution, Some(Resolution::P2160));
        assert_eq!(ep.quality.source, Some(Source::WebDl));
        assert_eq!(ep.quality.codec.as_deref(), Some("HEVC"));
        assert_eq!(ep.extension.as_deref(), Some("mkv"));
    }

    #[test]
    fn parses_daily_and_season_pack() {
        let daily = parse("The.Daily.Show.2026-11-27.1080p.WEB-DL.x264.mkv");
        assert_eq!(daily.series_title, "The Daily Show");
        assert_eq!(daily.episode_match, Some(EpisodeMatch::Daily { air_date: "2026-11-27".into() }));

        // A date's place reaching into a character of several bytes (found by fuzzing).
        let broken = parse("Bjeakixg.Ba0E02.Cats.in.p\u{23d}");
        assert_eq!(broken.episode_match, None);

        let pack = parse("Andor.S01.Complete.1080p.Bluray.HEVC-GRP");
        assert_eq!(pack.series_title, "Andor");
        assert_eq!(pack.episode_match, Some(EpisodeMatch::SeasonPack { seasons: vec![1] }));
        assert_eq!(pack.quality.label(), "Bluray 1080p");
    }

    #[test]
    fn parses_parenthesized_season_episode_marker_after_year() {
        let ep = parse("The Lone Ranger  1949 (S01 E01) Enter the Lone Ranger.mp4");
        assert_eq!(ep.series_title, "The Lone Ranger");
        assert_eq!(ep.year, Some(1949));
        assert_eq!(ep.episode_match, Some(EpisodeMatch::Standard { season: 1, episodes: vec![1] }));
        assert_eq!(ep.episode_title.as_deref(), Some("Enter the Lone Ranger"));
    }
}
