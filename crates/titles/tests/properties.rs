//! What holds for any release name, generated: from release-name parts, and
//! from arbitrary text.

use palantarr_sdk::testing::Gen;
use palantarr_titles::{comic, film, quality::parse_quality};

const WORDS: &[&str] =
    &["The", "General", "Night", "of", "Living", "Dead", "Nosferatu", "Spider-Man", "Heaven", "Kingdom", "A", "Ône"];
const TECH: &[&str] = &[
    "1080p", "2160p", "720p", "4K", "BluRay", "WEB-DL", "WEBRip", "Remux", "HDTV", "x264", "x265", "HEVC", "AV1",
    "Atmos", "PROPER", "REPACK",
];
const EXTRA: &[&str] = &["Director's Cut", "Extended", "Colorized", "Sub Ita", "35mm scan", "with music"];

/// A release name in the shape feeds use: a title, maybe a year (bare,
/// or in a group), technical parts and extras, joined by `sep`.
fn release(g: &mut Gen, sep: &str) -> (String, Option<i32>) {
    let mut parts: Vec<String> = (0..1 + g.below(4)).map(|_| g.pick(WORDS).to_owned()).collect();
    let year = (g.below(3) > 0).then(|| 1900 + g.below(200) as i32);
    if let Some(y) = year {
        parts.push(match g.below(3) {
            0 => y.to_string(),
            1 => format!("({y})"),
            _ => format!("({y}, {})", g.pick(WORDS)),
        });
    }
    for _ in 0..g.below(4) {
        parts.push(g.pick(TECH).to_owned());
    }
    if g.below(3) == 0 {
        parts.push(format!("[{}]", g.pick(EXTRA)));
    }
    (parts.join(sep), year)
}

#[test]
fn a_release_names_year_title_and_quality_hold_whatever_joins_it() {
    let mut g = Gen(0x05ee_d0ff_11e5);
    for _ in 0..3000 {
        let seed = g.0;
        let (spaced, year) = release(&mut g, " ");
        let p = film::parse(&spaced);
        let at = format!("{spaced:?} (seed {seed:#x})");

        assert_eq!(p.quality, parse_quality(&spaced), "{at}");
        assert_eq!(p.year, year, "{at}");
        assert!(!p.title.is_empty(), "{at}");
        assert!(!p.title.contains(['(', ')', '[', ']', '{', '}']), "{at}: {:?}", p.title);
        assert_eq!(p.title, p.title.split_whitespace().collect::<Vec<_>>().join(" "), "{at}");

        // Dots and underscores are spaces, and a video extension is no part
        // of the name.
        for other in [spaced.replace(' ', "."), spaced.replace(' ', "_"), format!("{spaced}.mkv")] {
            assert_eq!(film::parse(&other), p, "{other:?} against {at}");
        }
    }
}

#[test]
fn any_text_parses_the_same_twice_without_panicking() {
    const CHARS: &[char] = &[
        'a', 'Z', '0', '9', '1', ' ', '.', '_', '-', '(', ')', '[', ']', '{', '}', ',', ';', ':', '"', 'é', 'ß', '★',
        '“', '\u{0}', '/', '\\', 't',
    ];
    let mut g = Gen(0xdead_beef_cafe);
    for _ in 0..5000 {
        let text: String = (0..g.below(40)).map(|_| CHARS[g.below(CHARS.len())]).collect();
        let p = film::parse(&text);
        assert_eq!(film::parse(&text), p, "{text:?}");
        assert_eq!(p.quality, parse_quality(&text), "{text:?}");
        if let Some(y) = p.year {
            assert!((1900..=2099).contains(&y) && text.contains(&y.to_string()), "{text:?}: {y}");
        }
    }
}

const SERIES: &[&str] = &["Saga", "The", "Walking", "Dead", "All", "Top", "Comics", "X-Men", "Ms.", "Ône", "AD"];
const SCAN: &[&str] = &["(Digital)", "(c2c)", "(Zone-Empire)", "[Scan]", "(of 54)"];

/// A comic's name in the shape libraries and feeds use: a series, maybe a
/// volume, an issue number (zero-padded, or marked), a year in a group, scan
/// tags.
fn comic_name(g: &mut Gen) -> (String, String, Option<u32>, u32, Option<i32>) {
    let series: Vec<&str> = (0..1 + g.below(3)).map(|_| g.pick(SERIES)).collect();
    let series = series.join(" ");
    let volume = (g.below(3) == 0).then(|| 1 + g.below(9) as u32);
    let number = g.below(1000) as u32;
    let year = (g.below(3) > 0).then(|| 1900 + g.below(200) as i32);
    let mut parts = vec![series.clone()];
    if let Some(v) = volume {
        parts.push(format!("v{v:02}"));
    }
    parts.push(if g.below(2) == 0 { format!("{number:03}") } else { format!("#{number}") });
    if let Some(y) = year {
        parts.push(format!("({y})"));
    }
    for _ in 0..g.below(3) {
        parts.push(g.pick(SCAN).to_owned());
    }
    (parts.join(" "), series, volume, number, year)
}

#[test]
fn a_comics_series_volume_number_and_year_hold_whatever_tags_follow() {
    let mut g = Gen(0x000c_01c5);
    for _ in 0..3000 {
        let seed = g.0;
        let (name, series, volume, number, year) = comic_name(&mut g);
        let at = format!("{name:?} (seed {seed:#x})");
        let p = comic::parse(&format!("{name}.cbz"));
        assert_eq!(p.series, series, "{at}");
        assert_eq!(p.volume, volume, "{at}");
        assert_eq!(p.number, Some(number.to_string()), "{at}");
        assert_eq!(p.year, year, "{at}");
    }
}

#[test]
fn any_text_parses_as_a_comic_the_same_twice_without_panicking() {
    const CHARS: &[char] = &['a', 'v', '0', '9', '#', ' ', '.', '_', '-', '(', ')', '[', '{', 'é', '★', '/', 'V', 'o'];
    let mut g = Gen(0x00c0_1c5b_eef0);
    for _ in 0..5000 {
        let text: String = (0..g.below(40)).map(|_| CHARS[g.below(CHARS.len())]).collect();
        let p = comic::parse(&text);
        assert_eq!(comic::parse(&text), p, "{text:?}");
        assert!(!p.series.contains(['(', ')', '[', ']', '{', '}']), "{text:?}: {:?}", p.series);
        if let Some(y) = p.year {
            assert!((1900..=2099).contains(&y) && text.contains(&y.to_string()), "{text:?}: {y}");
        }
    }
}
