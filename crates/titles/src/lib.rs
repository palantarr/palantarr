//! Release and file names: a film's ([`film`]), an episode's
//! ([`episode`]) or a comic's ([`comic`]) parsed, a title's extras
//! ([`extra`]), the catalogue ids they carry ([`ids`], by the shared
//! [`scheme`]s), their quality ([`quality`]), the platforms games are for
//! ([`platform`]), the logs other programs import ([`table`]), and whether
//! two titles
//! name the same thing: as release names write them, separators,
//! punctuation, case and accents don't count, and `&` is `and`. A different
//! word does: "Dune" isn't "Dune Part Two".

pub mod comic;
pub mod disc;
pub mod episode;
pub mod extra;
pub mod film;
pub mod ids;
pub mod media_type;
pub mod platform;
pub mod quality;
pub mod release;
pub mod scheme;
pub mod sheet;
pub mod table;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// `title` as compared: lowercased, without accents or punctuation, its
/// words run together.
pub fn key(title: &str) -> String {
    title
        .replace('&', " and ")
        .nfkd()
        .filter(|c| c.is_alphanumeric() && !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `a` and `b` are the same title.
pub fn same_title(a: &str, b: &str) -> bool {
    let a = key(a);
    !a.is_empty() && a == key(b)
}

/// Video file extensions, as a library or download holds them: a disc's
/// image is one.
pub const VIDEO_EXTENSIONS: &[&str] =
    &["mkv", "mp4", "m4v", "avi", "mov", "wmv", "ts", "m2ts", "webm", "mpg", "mpeg", "flv", "ogm", "iso"];

/// Whether `ext` (any case, with or without its `.`) is a video file's.
pub fn is_video_extension(ext: &str) -> bool {
    let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    VIDEO_EXTENSIONS.contains(&ext.as_str())
}

/// Whether `path` names a video file, by its extension.
pub fn is_video_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(is_video_extension)
}

/// Whether `text` names `title`: its words, in order, among text's.
pub fn names(text: &str, title: &str) -> bool {
    let words = |t: &str| {
        t.split(|c: char| !c.is_alphanumeric() && c != '&').map(key).filter(|w| !w.is_empty()).collect::<Vec<_>>()
    };
    let (text, title) = (words(text), words(title));
    !title.is_empty() && text.windows(title.len()).any(|w| w == title.as_slice())
}

/// Whether `name` matches `pattern` whole, in any case: `*` is any run of
/// characters, `?` any one.
pub fn wildcard_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// Whether a file or folder name (its video extension dropped) says
/// nothing of what it holds: a generic name (`movie`, `disc1`,
/// `title_t00`, `BDMV`), a library's or a download client's folder
/// (`Films`, `TV Shows`, `complete`), a season's alone, a bare number or
/// resolution, or an obfuscated release's run of letters and digits.
pub fn says_nothing(name: &str) -> bool {
    let plain = plain(name);
    let numbered = plain.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let digits = plain.len() - plain.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    plain.is_empty()
        || (plain.bytes().all(|b| b.is_ascii_digit()) && plain.len() <= 3)
        || GENERIC_NAMES.contains(&plain.as_str())
        || extra::says_nothing(&plain)
        || LIBRARY_FOLDERS.contains(&plain.as_str())
        || (digits > 0 && NUMBERED_NAMES.contains(&numbered))
        || is_resolution(&plain)
        || is_obfuscated(&plain)
}

/// Whether a folder's name is a library's or a download client's
/// (`Films`, `TV Shows`, `complete`): what's above it says nothing of
/// what's below.
pub fn is_library_folder(name: &str) -> bool {
    LIBRARY_FOLDERS.contains(&plain(name).as_str())
}

/// `name` lowercased, its separators spaces.
fn plain(name: &str) -> String {
    let plain = name.to_lowercase().replace(['.', '_', '-'], " ");
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Names that hold a title without naming one; what extras are called is
/// [`extra`]'s.
const GENERIC_NAMES: &[&str] = &[
    "movie",
    "film",
    "video",
    "feature",
    "main",
    "main feature",
    "title",
    "untitled",
    "bdmv",
    "stream",
    "video ts",
    "audio ts",
    "certificate",
    "subs",
    "subtitles",
    "specials",
    "special",
    "game",
    "rom",
    "image",
    "images",
    "page",
    "pages",
    "scan",
    "scans",
];

/// Folders a library or a download client keeps titles in.
const LIBRARY_FOLDERS: &[&str] = &[
    "movies",
    "films",
    "videos",
    "tv",
    "tv shows",
    "shows",
    "series",
    "anime",
    "media",
    "library",
    "downloads",
    "download",
    "complete",
    "completed",
    "incoming",
    "games",
    "roms",
    "books",
    "comics",
    "music",
    "new",
    "unsorted",
    "misc",
];

/// Names that, with a number after them, hold a title without naming one.
const NUMBERED_NAMES: &[&str] =
    &["disc", "disk", "cd", "dvd", "part", "pt", "vol", "title", "title t", "episode", "ep", "e", "season", "s"];

/// `720p`, `1080i`, `4k`.
fn is_resolution(plain: &str) -> bool {
    plain.strip_suffix(['p', 'i', 'k']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// One long run of letters and digits mixed, as an obfuscated release is
/// named.
fn is_obfuscated(plain: &str) -> bool {
    plain.len() >= 16
        && plain.bytes().all(|b| b.is_ascii_alphanumeric())
        && plain.bytes().any(|b| b.is_ascii_digit())
        && plain.bytes().any(|b| b.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wildcard_pattern_matches_a_whole_name_in_any_case() {
        for (pattern, name, matches) in [
            ("*.iso", "debian-12.0.0-amd64-netinst.ISO", true),
            ("*.iso", "debian.iso.sig", false),
            ("rfc1.txt", "rfc1.txt", true),
            ("rfc1.txt", "rfc10.txt", false),
            ("rfc?.txt", "rfc9.txt", true),
            ("rfc?.txt", "rfc10.txt", false),
            ("*netinst*", "debian-netinst.iso", true),
            ("a*b*c", "aXbYbZc", true),
            ("a*b*c", "aXcYb", false),
            ("*", "", true),
        ] {
            assert_eq!(wildcard_match(pattern, name), matches, "{pattern} ~ {name}");
        }
    }

    #[test]
    fn a_text_names_a_title_by_its_whole_words() {
        assert!(names("Heat (1995)", "Heat"));
        assert!(names("Andor.S01E02.Narkina.5-GRP", "Andor"));
        assert!(names("Les Misérables (2012)", "les miserables"));
        assert!(!names("Heat Italy", "It"), "not inside a word");
        assert!(!names("Heat", ""));
        assert!(!names("The Heat", "Heat Wave"));
    }

    #[test]
    fn same_title_ignores_how_a_release_writes_it() {
        assert!(same_title(
            "Mission: Impossible - Dead Reckoning Part One",
            "Mission Impossible Dead Reckoning Part One"
        ));
        assert!(same_title("Amélie", "Amelie"));
        assert!(same_title("Fast & Furious", "Fast and Furious"));
        assert!(same_title("Fast&Furious", "Fast and Furious"));
        assert!(same_title("Schindler's List", "Schindlers List"));
        assert!(same_title("WALL·E", "WALL E"));
    }

    #[test]
    fn a_different_word_is_a_different_title() {
        assert!(!same_title("Dune", "Dune Part Two"));
        assert!(!same_title("Alien", "Aliens"));
        assert!(!same_title("", ""));
    }
}
