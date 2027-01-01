//! A game's file handed over: loose, in a zip or in another archive, whole or
//! a part, the same bytes whichever way it's asked for.
#![allow(clippy::unwrap_used)]

use palantarr_manager::Described;
use palantarr_manager::assets::{serve, serve_stream};
use palantarr_plugin_palantarr_games::{GameRecord, Games, GamesConfig};
use palantarr_probe::testing::{In, noise, rar5, zip};
use palantarr_sdk::plugin::AssetStream;
use palantarr_sdk::testing::{FakeServer, TempDir};

async fn read(mut stream: AssetStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.chunks.recv().await {
        bytes.extend(chunk.unwrap());
    }
    bytes
}

#[tokio::test]
async fn a_games_bytes_are_the_same_however_its_kept_and_asked_for() {
    FakeServer::serving(async {
        let tmp = TempDir::new("serving");
        let rom = noise(200_001);
        let inside = [In("Orbit Line.gba", &rom, true)];
        let plugin = Games::default();
        let cfg = GamesConfig { library_root: tmp.path().to_string_lossy().into_owned(), ..GamesConfig::default() };
        for (id, file, bytes, asset) in [
            ("loose", "loose.gba", rom.clone(), "loose:0"),
            ("zipped", "zipped.zip", zip(&inside), "zipped:0:entry:0"),
            ("packed", "packed.rar", rar5(&inside), "packed:0:entry:0"),
        ] {
            std::fs::write(tmp.path().join(file), bytes).unwrap();
            let game = GameRecord {
                id: id.into(),
                about: Described { title: "Orbit Line".into(), ..Default::default() },
                platform: "gba".into(),
                status: "owned".into(),
                file_path: Some(file.into()),
                ..Default::default()
            };
            plugin.games.put(&game).await.unwrap();

            let whole = serve_stream(&plugin, &cfg, asset, None).await.unwrap();
            assert_eq!((whole.total_size, whole.content_range.as_deref()), (Some(200_001), None), "{file}");
            assert_eq!(whole.content_type, "application/x-gba-rom", "{file}");
            assert!(read(whole).await == rom, "{file}, whole");
            assert!(serve(&plugin, &cfg, asset, None).await.unwrap().bytes == rom, "{file}, whole, held");
        }
        for asset in ["loose:0", "zipped:0:entry:0"] {
            let part = serve_stream(&plugin, &cfg, asset, Some("bytes=70000-150000")).await.unwrap();
            assert_eq!(part.content_range.as_deref(), Some("bytes 70000-150000/200001"), "{asset}");
            assert!(read(part).await == rom[70_000..=150_000], "{asset}, a part");
        }
        for asset in ["loose", "loose:9", "zipped:0:entry:9", "zipped:0:page:0", "zipped:0:entry:x", "none:0"] {
            assert!(serve_stream(&plugin, &cfg, asset, None).await.is_err(), "{asset} is nothing to hand over");
        }
    })
    .await;
}
