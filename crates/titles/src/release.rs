//! What else a release's name says: the group that made it, its
//! languages, its edition, and the tags where its title ends.

use crate::{is_video_extension, quality::parse_quality};

/// Extensions a release's name may end in besides a video's.
const OTHER_EXTENSIONS: &[&str] = &["nzb", "torrent", "zip", "rar", "7z", "cbz", "cbr", "epub"];

/// The pieces of `WEB-DL`, `WEB-Rip` and `Blu-Ray` after their hyphen.
const NOT_GROUPS: &[&str] = &["dl", "rip", "ray"];

/// Editions as release names say them: each one's name, and the phrases
/// (lowercase, their words spaced) that say it, the longer first.
pub(crate) const EDITIONS: &[(&str, &[&str])] = &[
    ("Director's Cut", &["director's cut", "directors cut", "director s cut"]),
    ("Extended", &["extended cut", "extended edition", "extended"]),
    ("Final Cut", &["final cut"]),
    ("IMAX", &["imax edition", "imax"]),
    ("Unrated", &["unrated"]),
    ("Theatrical", &["theatrical cut", "theatrical edition", "theatrical"]),
    ("Collector's Edition", &["collector's edition", "collectors edition"]),
    ("Special Edition", &["special edition"]),
    ("Ultimate Edition", &["ultimate edition"]),
    ("Remastered", &["remastered"]),
    ("Uncut", &["uncut"]),
];

/// An edition that's a title as often (`The.Final.Cut.2004`): never taken
/// for a tag.
const TITLE_EDITIONS: &[&str] = &["Final Cut"];

/// What else a release tags itself with (lowercase): dubbing and
/// subtitles, a documentary or an anime, the frame, a scene fix.
const TAGS: &[&str] = &[
    "dl",
    "ml",
    "dual",
    "dubbed",
    "subbed",
    "subfrench",
    "vostfr",
    "doku",
    "docu",
    "anime",
    "fs",
    "ws",
    "internal",
    "dirfix",
    "nfofix",
    "readnfo",
    "proper",
    "repack",
    "rerip",
];

/// The group that made a release, as its name says it: in brackets in
/// front (`[Group] Show - 01`), else after its last hyphen
/// (`…x264-GRP`), its extension and an indexer's trailing `[tag]` aside.
/// None when the name says no quality: a hyphen in a plain title
/// (`Spider-Man`) isn't a group's.
pub fn group(name: &str) -> Option<String> {
    let name = without_extension(name.trim());
    if let Some(rest) = name.strip_prefix('[')
        && let Some((inside, _)) = rest.split_once(']')
        && !inside.trim().is_empty()
    {
        return Some(inside.trim().to_owned());
    }
    let q = parse_quality(name);
    if q.named().is_none() && q.codec.is_none() {
        return None;
    }
    let mut stem = name.trim_end();
    while let Some(open) = stem.strip_suffix(']').and_then(|s| s.rfind('[')) {
        stem = stem[..open].trim_end();
    }
    let (_, tail) = stem.rsplit_once('-')?;
    let ok = !tail.is_empty()
        && tail.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !tail.chars().all(|c| c.is_ascii_digit())
        && !NOT_GROUPS.contains(&tail.to_ascii_lowercase().as_str());
    ok.then(|| tail.to_owned())
}

/// `name` without a file extension, if it ends in one.
fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if is_video_extension(ext) || OTHER_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) =>
        {
            stem
        }
        _ => name,
    }
}

/// Languages as release names tag them: each one's name, and the tags
/// (lowercase) that say it.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("English", &["english", "eng"]),
    ("French", &["french", "truefrench", "vff", "vfq", "vfi", "fre", "fra"]),
    ("German", &["german", "deutsch", "ger"]),
    ("Spanish", &["spanish", "espanol", "castellano", "latino", "spa", "esp"]),
    ("Italian", &["italian", "ita"]),
    ("Dutch", &["dutch", "flemish", "nld"]),
    ("Portuguese", &["portuguese"]),
    ("Russian", &["russian", "rus"]),
    ("Polish", &["polish"]),
    ("Swedish", &["swedish", "swe"]),
    ("Norwegian", &["norwegian"]),
    ("Danish", &["danish"]),
    ("Finnish", &["finnish"]),
    ("Japanese", &["japanese", "jpn"]),
    ("Korean", &["korean", "kor"]),
    ("Chinese", &["chinese", "mandarin", "cantonese"]),
    ("Hindi", &["hindi"]),
    ("Multi", &["multi", "multilang"]),
];

/// The languages a release's name can tag, by name; not `Multi`, which is
/// none of them.
pub fn known_languages() -> impl Iterator<Item = &'static str> {
    LANGUAGES.iter().map(|(name, _)| *name).filter(|name| *name != "Multi")
}

/// The languages a release's name tags, in its order, each once (`Multi`
/// for several unnamed): those among the tags before its year, episode or
/// quality (`GERMAN.2026`) and after it, a title word (`The French
/// Dispatch`) not counted; with none of those, any. None tagged says
/// nothing: most releases tag only another language.
pub fn languages(name: &str) -> Vec<&'static str> {
    let lower = name.to_lowercase();
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let after = tokens
        .iter()
        .position(|t| marks_the_title_end(t))
        .map_or(0, |i| i - trailing_tags(&tokens[..i]).min(i.saturating_sub(1)));
    let mut out = vec![];
    for t in &tokens[after..] {
        if let Some((language, _)) = LANGUAGES.iter().find(|(_, tags)| tags.contains(t))
            && !out.contains(language)
        {
            out.push(*language);
        }
    }
    out
}

/// How many of `words`' last are a release's tags, not its title's: its
/// languages, an edition, dubbing and the like, as a name puts them
/// before its year or quality (`Die.Bucht.German.DL.2009`,
/// `96.Hours.Taken.2.Extended.Cut.2012`).
pub fn trailing_tags(words: &[&str]) -> usize {
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut end = lower.len();
    'trim: while end > 0 {
        for (_, phrases) in EDITIONS.iter().filter(|(edition, _)| !TITLE_EDITIONS.contains(edition)) {
            for phrase in *phrases {
                let n = phrase.split(' ').count();
                if n <= end && lower[end - n..].join(" ") == *phrase {
                    end -= n;
                    continue 'trim;
                }
            }
        }
        let word = lower[end - 1].as_str();
        if !TAGS.contains(&word) && !LANGUAGES.iter().any(|(_, tags)| tags.contains(&word)) {
            break;
        }
        end -= 1;
    }
    words.len() - end
}

/// A year, a season's or its episodes' numbers (`s01`, `s02e01e02`), a
/// season-less episode's (`e06`, `ep12`), or a quality: what a release
/// name puts after its title.
fn marks_the_title_end(token: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let year = token.len() == 4 && digits(token) && (token.starts_with("19") || token.starts_with("20"));
    let episode = token.strip_prefix('s').is_some_and(|rest| rest.split('e').all(digits));
    let numbered = token
        .strip_prefix("ep")
        .or_else(|| token.strip_prefix('e'))
        .is_some_and(|n| (2..=3).contains(&n.len()) && digits(n));
    year || episode || numbered || parse_quality(token).named().is_some()
}
