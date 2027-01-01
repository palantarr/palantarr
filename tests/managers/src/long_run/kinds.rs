//! What a long run needs to know of each native manager. The files are
//! made up, headers of their quality's and no more: a live run gives real
//! ones ([`Kind::header`]).

use palantarr_plugin_palantarr_comics::Comics;
use palantarr_plugin_palantarr_games::Games;
use palantarr_plugin_palantarr_movies::Movies;
use palantarr_plugin_palantarr_tv::Tv;
use palantarr_probe::testing::{mkv, mkv_track};

use super::{Kind, TITLES, beside::Beside};

/// Qualities, the worst first: a film's or an episode's.
const VIDEO: [(&str, u16, u16); 5] = [
    ("480p.DVDRip", 720, 480),
    ("720p.HDTV", 1280, 720),
    ("720p.WEB-DL", 1280, 720),
    ("1080p.WEB-DL", 1920, 1080),
    ("1080p.BluRay", 1920, 1080),
];

/// The headers of a video of the quality `name` says.
fn video(name: &str) -> Vec<u8> {
    let (_, width, height) = VIDEO.into_iter().find(|(q, ..)| name.contains(q)).unwrap_or(VIDEO[0]);
    mkv(1000.0, &[mkv_track(1, "V_MPEG4/ISO/AVC", None, Some((width, height)))], false)
}

fn dotted(t: usize) -> String {
    TITLES[t].0.replace(' ', ".")
}

fn plain(t: usize) -> String {
    TITLES[t].0.to_owned()
}

fn with_year(t: usize) -> String {
    format!("{} ({})", TITLES[t].0, TITLES[t].1)
}

pub fn movies() -> Kind<Movies> {
    Kind {
        plugin: Movies::default,
        media_type: "movie",
        category: "movies",
        collection: "movies",
        title: plain,
        variant: None,
        release: |t, _, g| format!("{}.{}.{}.x264", dotted(t), TITLES[t].1, VIDEO[g].0),
        copies: ["-ONE", "-TWO"],
        picked: None,
        parts: 1,
        extension: "mkv",
        year_tells: true,
        folder: with_year,
        header: Box::new(video),
        beside: Beside::default(),
    }
}

pub fn tv() -> Kind<Tv> {
    Kind {
        plugin: Tv::default,
        media_type: "series",
        category: "tv",
        collection: "series",
        title: plain,
        variant: None,
        release: |t, p, g| {
            // A remake's releases carry its year.
            let year = if t == 2 { format!(".{}", TITLES[t].1) } else { String::new() };
            format!("{}{year}.S01E0{}.{}.x264", dotted(t), p + 1, VIDEO[g].0)
        },
        copies: ["-ONE", "-TWO"],
        picked: None,
        parts: 3,
        extension: "mkv",
        year_tells: true,
        folder: |t| format!("{}/Season 01", with_year(t)),
        header: Box::new(video),
        beside: Beside::default(),
    }
}

pub fn comics() -> Kind<Comics> {
    Kind {
        plugin: Comics::default,
        media_type: "comic",
        category: "comics",
        collection: "comics",
        title: |t| format!("{} #1", TITLES[t].0),
        variant: None,
        release: |t, _, g| {
            let scan = ["Scan", "c2c", "Digital", "Digital-HD", "webrip"][g];
            format!("{} 001 ({}) ({scan})", TITLES[t].0, TITLES[t].1)
        },
        copies: [" (ONE)", " (TWO)"],
        picked: Some(|t| (plain(t), "1".into())),
        parts: 1,
        extension: "cbz",
        year_tells: false,
        folder: plain,
        header: Box::new(|_| vec![]),
        beside: Beside::default(),
    }
}

pub fn games() -> Kind<Games> {
    Kind {
        plugin: Games::default,
        media_type: "game",
        category: "games",
        collection: "games",
        title: plain,
        variant: Some("gba"),
        release: |t, _, g| format!("{} ({})", TITLES[t].0, ["Japan", "Europe", "World", "USA", "USA, Rev 1"][g]),
        copies: [" (En)", " (En,Fr)"],
        picked: None,
        parts: 1,
        extension: "gba",
        year_tells: true,
        folder: |_| "gba".into(),
        header: Box::new(|_| vec![]),
        beside: Beside::default(),
    }
}
