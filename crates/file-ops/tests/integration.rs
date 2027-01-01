//! External integration tests exercising the full public API of
//! `palantarr-file-ops` from a media manager / sidecar downloader perspective.

use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{Arc, Barrier},
    thread,
};

use palantarr_file_ops::{
    FileOpsError, ImportMethod, TemplateContext, atomic_move, atomic_write, check_same_filesystem, hardlink_or_copy,
    recycle_file, render_template, safe_join, same_filesystem, sanitize_segment,
};

use palantarr_sdk::testing::TempDir as TempWorkspace;

#[test]
fn full_media_manager_import_sidecar_upgrade_and_recycle_workflow() {
    let ws = TempWorkspace::new("manager-workflow");
    let downloads = ws.path().join("downloads");
    let library = ws.path().join("library");
    let recycle = ws.path().join("recycle");
    fs::create_dir_all(&downloads).unwrap();
    fs::create_dir_all(&library).unwrap();

    // 1. Pre-flight Doctor-style same-filesystem check on non-existent nested targets.
    let dl_file = downloads.join("completed").join("release-1080p.mkv");
    fs::create_dir_all(dl_file.parent().unwrap()).unwrap();
    // > 1 MiB payload to exercise multi-chunk buffered streaming.
    let v1_bytes: Vec<u8> = (0..1_200_000usize).map(|i| (i % 251) as u8).collect();
    fs::write(&dl_file, &v1_bytes).unwrap();

    let ctx = TemplateContext::new()
        .with("title", "Star Wars: Episode IV - A New Hope?")
        .with("year", "1977")
        .with("ext", ".mkv");
    let rel_video = render_template("{title} ({year})/{title} ({year}).{ext}", &ctx).unwrap();
    let dest_video = safe_join(&library, &rel_video).unwrap();

    let report = check_same_filesystem(&dl_file, &dest_video).unwrap();
    assert!(report.same_filesystem);
    assert!(same_filesystem(&dl_file, &dest_video).unwrap());

    // 2. Import primary media file via hardlink_or_copy.
    let method = hardlink_or_copy(&dl_file, &dest_video).unwrap();
    assert_eq!(method, ImportMethod::Hardlink);
    assert_eq!(fs::read(&dest_video).unwrap(), v1_bytes);

    // Verify genuine hardlink sharing: mutating one byte through an existing
    // handle reflects on the other path (same inode/file object).
    {
        let mut f = fs::OpenOptions::new().write(true).open(&dest_video).unwrap();
        f.write_all(b"Z").unwrap();
        f.sync_all().unwrap();
    }
    assert_eq!(fs::read(&dl_file).unwrap()[0], b'Z', "hardlink must share underlying file storage");

    // 3. Write canonical sidecar artwork & NFO atomically beside the video.
    let movie_dir = dest_video.parent().unwrap();
    let poster = movie_dir.join("poster.jpg");
    let nfo = movie_dir.join("movie.nfo");
    atomic_write(&poster, b"\xff\xd8\xff\xe0fake-jpeg", false).unwrap();
    atomic_write(&nfo, b"<movie><title>Star Wars</title></movie>", false).unwrap();
    assert_eq!(fs::read(&poster).unwrap(), b"\xff\xd8\xff\xe0fake-jpeg");

    // Refuses overwriting existing sidecar unless overwrite=true.
    assert!(matches!(atomic_write(&poster, b"new", false), Err(FileOpsError::AlreadyExists { .. })));

    // 4. Upgrade release: recycle old video first, then atomic_move new release in.
    let recycled = recycle_file(&library, &dest_video, &recycle).unwrap();
    assert!(!dest_video.exists());
    assert!(recycled.starts_with(fs::canonicalize(&recycle).unwrap()));
    assert!(recycled.ends_with(&rel_video));
    assert_eq!(fs::read(&recycled).unwrap()[0], b'Z');

    let dl_v2 = downloads.join("completed").join("release-4k.mkv");
    fs::write(&dl_v2, b"4k-hdr-upgrade").unwrap();
    let move_method = atomic_move(&dl_v2, &dest_video).unwrap();
    assert_eq!(move_method, ImportMethod::Rename);
    assert!(!dl_v2.exists());
    assert_eq!(fs::read(&dest_video).unwrap(), b"4k-hdr-upgrade");
}

#[test]
fn atomic_move_never_overwrites_and_rejects_directories() {
    let ws = TempWorkspace::new("move-overwrite");
    let src = ws.path().join("src.mkv");
    let dest = ws.path().join("dest.mkv");
    let subdir = ws.path().join("subdir");
    fs::create_dir_all(&subdir).unwrap();
    fs::write(&src, b"new-content").unwrap();
    fs::write(&dest, b"old-content").unwrap();

    // Reject moving a directory as source.
    assert!(matches!(atomic_move(&subdir, &dest), Err(FileOpsError::InvalidSource { .. })));

    // Both stay untouched.
    assert!(matches!(atomic_move(&src, &dest), Err(FileOpsError::AlreadyExists { .. })));
    assert_eq!(fs::read(&src).unwrap(), b"new-content");
    assert_eq!(fs::read(&dest).unwrap(), b"old-content");
}

#[test]
fn concurrent_atomic_writes_never_expose_torn_or_partial_files() {
    let ws = TempWorkspace::new("concurrent-write");
    let target = Arc::new(ws.path().join("shared.nfo"));
    let payload_a: Arc<Vec<u8>> = Arc::new(vec![b'A'; 64 * 1024]);
    let payload_b: Arc<Vec<u8>> = Arc::new(vec![b'B'; 64 * 1024]);
    atomic_write(&target, &payload_a, true).unwrap();

    let barrier = Arc::new(Barrier::new(3));
    let t1 = {
        let target = target.clone();
        let bytes = payload_a.clone();
        let b = barrier.clone();
        thread::spawn(move || {
            b.wait();
            for _ in 0..25 {
                let _ = atomic_write(&target, &bytes, true);
            }
        })
    };
    let t2 = {
        let target = target.clone();
        let bytes = payload_b.clone();
        let b = barrier.clone();
        thread::spawn(move || {
            b.wait();
            for _ in 0..25 {
                let _ = atomic_write(&target, &bytes, true);
            }
        })
    };

    barrier.wait();
    for _ in 0..50 {
        if let Ok(data) = fs::read(target.as_ref()) {
            assert!(data == *payload_a || data == *payload_b, "observed torn/partial file of {} bytes", data.len());
        }
    }
    t1.join().unwrap();
    t2.join().unwrap();

    let final_bytes = fs::read(target.as_ref()).unwrap();
    assert!(final_bytes == *payload_a || final_bytes == *payload_b);
}

#[test]
fn recycle_blocks_existing_and_nonexistent_traversal_without_probing_outside() {
    let ws = TempWorkspace::new("recycle-security");
    let library = ws.path().join("library");
    let recycle = ws.path().join("recycle");
    fs::create_dir_all(&library).unwrap();

    // Non-existent path escaping base_dir must report PathTraversal, not InvalidSource.
    let escaped_missing = library.join("..").join("never-existed.txt");
    let err = recycle_file(&library, &escaped_missing, &recycle).unwrap_err();
    assert!(matches!(err, FileOpsError::PathTraversal { .. }), "expected PathTraversal, got {err:?}");

    // Non-existent path genuinely inside base_dir reports InvalidSource.
    let inside_missing = library.join("Movies").join("missing.mkv");
    let err = recycle_file(&library, &inside_missing, &recycle).unwrap_err();
    assert!(matches!(err, FileOpsError::InvalidSource { .. }), "expected InvalidSource, got {err:?}");

    // Directory inside base_dir cannot be recycled as a file.
    let dir_target = library.join("Movies");
    fs::create_dir_all(&dir_target).unwrap();
    assert!(matches!(recycle_file(&library, &dir_target, &recycle), Err(FileOpsError::InvalidSource { .. })));

    // Symlink inside base_dir pointing outside base_dir must be refused.
    let outside = ws.path().join("outside-secret.txt");
    fs::write(&outside, b"secret").unwrap();
    let link = library.join("escape-link.txt");
    let link_created = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, &link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(&outside, &link).is_ok()
        }
    };
    if link_created {
        let err = recycle_file(&library, &link, &recycle).unwrap_err();
        assert!(matches!(err, FileOpsError::PathTraversal { .. }), "symlink escape must fail: {err:?}");
        assert!(outside.exists(), "outside target must not be moved");

        let err2 = safe_join(&library, Path::new("escape-link.txt")).unwrap_err();
        assert!(matches!(err2, FileOpsError::PathTraversal { .. }), "safe_join must reject symlink escape: {err2:?}");
    }
}

#[test]
fn template_handles_padding_escaped_braces_reserved_names_and_hostile_metadata() {
    // Escaped literal braces + zero-padding across widths.
    let ctx =
        TemplateContext::new().with("series", "CON").with("season", "7").with("episode", "105").with("ext", "en.srt");
    let rendered =
        render_template("{series}/Season {season:02}/{{edition}} - S{season:02}E{episode:02}.{ext}", &ctx).unwrap();
    assert_eq!(rendered, PathBuf::from("CON_").join("Season 07").join("{edition} - S07E105.en.srt"));

    // Reserved Windows device name with compound extension.
    assert_eq!(sanitize_segment("aux.en.forced.srt"), "aux_.en.forced.srt");
    assert_eq!(sanitize_segment("  PRN... "), "PRN_");

    // Hostile metadata with null bytes, Windows drive letters, and traversal attempts.
    let hostile = TemplateContext::new()
        .with("title", "C:\\Windows\\System32\\..\\..\\evil\0name")
        .with("year", "2025")
        .with("ext", "../mkv");
    let path = render_template("{title} ({year})/{title}.{ext}", &hostile).unwrap();
    assert!(!path.is_absolute());
    assert!(path.components().all(|c| matches!(c, Component::Normal(_))));
    assert_eq!(path.components().count(), 2);

    // Non-numeric value with zero-pad spec fails cleanly with InvalidTemplate.
    let bad = TemplateContext::new().with("season", "Specials");
    assert!(matches!(render_template("Season {season:02}", &bad), Err(FileOpsError::InvalidTemplate(_))));
}
