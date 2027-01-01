//! The managers' long runs ([`palantarr_managers_tests::long_run`]) on open
//! media's real files: Blender's trailer in its three official
//! resolutions, VODO's episodes, a public-domain comic and an open-source
//! game's ROM, each under the runs' made-up titles.
//!
//! And with a real download client and media server beside the manager:
//! what it hands over fetched by qBittorrent, and its library read by
//! Jellyfin or Komga, which has each file the library has, under its title,
//! and no other after every scan.
//!
//! The first take as many runs as fit in half a minute, the others one of
//! fixed steps; `PALANTARR_LONG_RUN_SECS` and `PALANTARR_LONG_RUN_SEED` ask
//! both for seeded runs, as they do the ordinary ones.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

mod beside;

use std::{io::Read, sync::Arc};

use beside::{Films, Komga, Torrents};
use palantarr_e2e_integration::fixtures::{
    EXCITING_COMICS_10, PIONEER_ONE, SHOCK_LOBSTER_1, SINTEL_TRAILER, fetch, fetch_head,
};
use palantarr_managers_tests::long_run::{
    Header, Kind,
    beside::{Beside, Reader},
    hold, hold_to, kinds,
    steps::{Step, Which},
};
use palantarr_sdk::{runtime::Plugin, testing::TempDir};

fn now<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Runtime::new().unwrap().block_on(work)
}

/// The trailer, in the resolution a film's name says.
fn trailer() -> Header {
    let files = now(async {
        let mut files = vec![];
        for (name, f) in &SINTEL_TRAILER {
            let resolution = name.rsplit_once('-').unwrap().1.trim_end_matches(".mp4");
            files.push((resolution, std::fs::read(fetch(f).await).unwrap()));
        }
        files
    });
    Box::new(move |name| files.iter().find(|(r, _)| name.contains(r)).unwrap().1.clone())
}

/// The episode a name says.
fn episode() -> Header {
    let files = now(async {
        let mut files = vec![];
        for (_, h) in &PIONEER_ONE {
            files.push(std::fs::read(fetch_head(h).await).unwrap());
        }
        files
    });
    Box::new(move |name| {
        (1..=files.len()).find(|n| name.contains(&format!("E0{n}"))).map(|n| files[n - 1].clone()).unwrap()
    })
}

/// The comic, whatever's asked for.
fn comic() -> Header {
    let comic = now(async { std::fs::read(fetch(&EXCITING_COMICS_10).await).unwrap() });
    Box::new(move |_| comic.clone())
}

#[test]
fn movies_loses_no_real_film() {
    hold(&Kind { extension: "mp4", header: trailer(), ..kinds::movies() });
}

#[test]
fn tv_loses_no_real_episode() {
    hold(&Kind { header: episode(), ..kinds::tv() });
}

#[test]
fn comics_loses_no_real_comic() {
    hold(&Kind { extension: "cbr", header: comic(), ..kinds::comics() });
}

#[test]
fn games_loses_no_real_rom() {
    let zipped = now(async { std::fs::read(fetch(&SHOCK_LOBSTER_1).await).unwrap() });
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zipped)).unwrap();
    let name = zip.file_names().flatten().find(|n| n.ends_with(".gb")).unwrap().into_owned();
    let mut rom = vec![];
    zip.by_name(&name).unwrap().read_to_end(&mut rom).unwrap();
    let header: Header = Box::new(move |_| rom.clone());
    hold(&Kind { variant: Some("gb"), extension: "gb", folder: |_| "gb".into(), header, ..kinds::games() });
}

/// A title asked for, an upgrade, the same again, a worse copy, another
/// title and a download of its every part, a file renamed by hand, one put
/// there, a title removed with its files, a restart: how many files the
/// library has after each, of titles of `parts`.
fn everything(parts: usize) -> [(Step, usize); 10] {
    let file = |title, grade, copy| Which { title, part: 0, grade, copy };
    let finish = |file, folder| Step::Finish { file, named: true, folder };
    [
        (Step::Request(0), 1),
        (finish(file(0, 4, 0), true), 1),
        (Step::Again(0), 1),
        (finish(file(0, 1, 1), false), 1),
        (Step::Request(1), 2),
        (Step::Pack { file: file(1, 4, 0) }, 1 + parts),
        (Step::Rename(0, 0), 1 + parts),
        (Step::Put(file(2, 3, 0)), 2 + parts),
        (Step::Remove(0, true), 1 + parts),
        (Step::Restart, 1 + parts),
    ]
}

/// Takes `kind` through [`everything`], and through seeded runs if they're
/// asked for.
fn live<P: Plugin>(kind: &Kind<P>) {
    if std::env::var_os("PALANTARR_LONG_RUN_SEED").is_none() {
        hold_to(kind, &everything(kind.parts));
    }
    if ["PALANTARR_LONG_RUN_SECS", "PALANTARR_LONG_RUN_SEED"].iter().any(|v| std::env::var_os(v).is_some()) {
        hold(kind);
    }
}

/// qBittorrent beside a manager, its runs in `root`, and `reader`.
fn beside(root: &TempDir, reader: impl Reader + 'static) -> Beside {
    let client = now(Torrents::boot(root.path()));
    Beside { root: Some(root.path().into()), client: Some(Arc::new(client)), reader: Some(Arc::new(reader)) }
}

#[test]
fn films_fetched_by_qbittorrent_are_jellyfin_s_to_play() {
    let root = TempDir::new("live-films");
    let beside = beside(&root, now(Films::boot(root.path(), false)));
    live(&Kind { extension: "mp4", header: trailer(), beside, ..kinds::movies() });
}

#[test]
fn episodes_fetched_by_qbittorrent_are_jellyfin_s_to_play() {
    let root = TempDir::new("live-episodes");
    let beside = beside(&root, now(Films::boot(root.path(), true)));
    live(&Kind { header: episode(), beside, ..kinds::tv() });
}

#[test]
fn comics_fetched_by_qbittorrent_are_komga_s_to_read() {
    let root = TempDir::new("live-comics");
    let beside = beside(&root, now(Komga::boot(root.path())));
    live(&Kind { extension: "cbr", header: comic(), beside, ..kinds::comics() });
}
