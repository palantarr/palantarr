//! Which file extensions are video.

use palantarr_titles::is_video_extension;

#[test]
fn a_video_extension_is_known_in_any_case_with_or_without_its_dot() {
    for ext in ["mkv", ".MP4", " m2ts ", "mpeg", "webm", "ogm"] {
        assert!(is_video_extension(ext), "{ext}");
    }
    for ext in ["nfo", "srt", "", "mkv.part"] {
        assert!(!is_video_extension(ext), "{ext}");
    }
}

#[test]
fn a_video_file_is_one_with_a_video_extension() {
    use palantarr_titles::is_video_file;
    assert!(is_video_file(std::path::Path::new("Films/Alpha (2026)/Alpha.MKV")));
    assert!(!is_video_file(std::path::Path::new("Films/Alpha (2026)/Alpha.nfo")));
    assert!(!is_video_file(std::path::Path::new("Films/mkv")));
}
