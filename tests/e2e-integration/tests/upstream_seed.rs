//! Seeds each upstream the integrations wrap (`palantarr_e2e_integration::seed`)
//! and leaves it running for its plugin's corpus to be recorded from (see
//! `tools/record-upstream.sh`, which runs these and removes the containers
//! after).
//!
//! Each writes `<PALANTARR_SEED_OUT>/<service>.env`: the containers, the
//! folders they were given, and the `PALANTARR_RECORD_UPSTREAM` its plugin's
//! corpus test records from. Ignored: they're the recorder's first step, not
//! a test of their own.

#![allow(clippy::unwrap_used)] // Test support: a panic is the failure report.

use std::path::PathBuf;

use palantarr_e2e_integration::{
    seed::{self, Seeded},
    usenet,
};

/// Writes `<service>.env` and leaves its containers running.
fn hand_over(service: &str, seeded: Seeded) {
    let dir = std::env::var_os("PALANTARR_SEED_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/upstream-seed"));
    std::fs::create_dir_all(&dir).unwrap();
    let url = seeded.url().to_owned();
    let record: String = std::iter::once(seeded.secret)
        .chain(seeded.named.iter().map(|(n, v)| format!("{n}={v}")))
        .collect::<Vec<_>>()
        .join(" ");
    let (mut ids, mut given) = (String::new(), String::new());
    for c in seeded.containers {
        let (id, dir) = c.keep();
        ids += &format!(" {id}");
        given += &dir.map(|d| format!(" '{}'", d.display())).unwrap_or_default();
    }
    let env = format!("CONTAINERS=({ids} )\nCONTAINER_DIRS=({given} )\nPALANTARR_RECORD_UPSTREAM='{url} {record}'\n");
    std::fs::write(dir.join(format!("{service}.env")), env).unwrap();
    println!("{service}: {url} (containers{ids})");
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn radarr() {
    hand_over("radarr", seed::radarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn sonarr() {
    hand_over("sonarr", seed::sonarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn lidarr() {
    hand_over("lidarr", seed::lidarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn chaptarr() {
    hand_over("chaptarr", seed::chaptarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn prowlarr() {
    hand_over("prowlarr", seed::prowlarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn qbittorrent() {
    hand_over("qbittorrent", seed::qbittorrent().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn sabnzbd() {
    hand_over("sabnzbd", usenet::seeded().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn jellyfin() {
    hand_over("jellyfin", seed::jellyfin().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn emby() {
    hand_over("emby", seed::emby().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn komga() {
    hand_over("komga", seed::komga().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn comicarr() {
    hand_over("comicarr", seed::comicarr().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn kavita() {
    hand_over("kavita", seed::kavita().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn docker() {
    hand_over("docker", seed::docker().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn kubernetes() {
    hand_over("kubernetes", seed::kubernetes().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn audiobookshelf() {
    hand_over("audiobookshelf", seed::audiobookshelf().await);
}

#[tokio::test]
#[ignore = "the recorder's first step: tools/record-upstream.sh"]
async fn seerr() {
    hand_over("seerr", seed::seerr().await);
}
