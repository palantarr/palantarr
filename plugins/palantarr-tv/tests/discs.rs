//! An episode downloaded as a disc's folder.
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::testing::{replacing::Shelf, with_quality};
use palantarr_manager::{Described, Scans};
use palantarr_plugin_palantarr_tv::{SeriesRecord, Tv, TvConfig};

#[tokio::test]
async fn an_episodes_disc_is_that_episode_whole_in_a_folder_named_for_it() {
    with_quality(async {
        let shelf = Shelf::new("tv-disc");
        let cfg = TvConfig {
            library_root: shelf.library(),
            downloads_root: shelf.downloads(),
            recycle_dir: shelf.recycle(),
            ..TvConfig::default()
        };
        let plugin = Tv::default();
        let about = Described { title: "Kestrel".into(), year: Some(1998), ..Default::default() };
        let series = SeriesRecord { id: "a".into(), about, monitored: true, ..Default::default() };
        plugin.series.put(&series).await.unwrap();
        let download = std::path::Path::new(&cfg.downloads_root).join("Kestrel.S01E02.1080p.BluRay.AVC-ONE");
        for (file, bytes) in [("index.bdmv", "INDX"), ("STREAM/00000.m2ts", "0123456789"), ("STREAM/00001.m2ts", "01")]
        {
            let file = download.join("BDMV").join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }

        let done = plugin.import_download_with(&cfg, &download, Some("a")).await.unwrap();
        assert_eq!(done.imported_episodes, ["S01E02"]);
        let [at] = &done.destination_paths[..] else { panic!("{done:?}") };
        let folder = at.strip_suffix("/BDMV/index.bdmv").unwrap();
        assert!(folder.contains("Season 01/") && folder.contains("S01E02"), "{at}");
        assert!(std::path::Path::new(&cfg.library_root).join(folder).join("BDMV/STREAM/00001.m2ts").is_file());

        // A scan finds the same one there.
        plugin.scan_library_with(&cfg).await.unwrap();
        let kept = plugin.series.get("a").await.unwrap().unwrap();
        let episodes: Vec<_> = kept.seasons.iter().flat_map(|s| &s.episodes).collect();
        assert_eq!(episodes.len(), 1, "{episodes:?}");
        assert_eq!((episodes[0].file_path.as_ref(), episodes[0].size_bytes), (Some(at), Some(16)));
    })
    .await;
}
