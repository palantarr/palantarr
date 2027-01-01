//! An item's files: where each came from, when that's known.

use palantarr_sdk::{FileRelease, Item, ItemFile};
use serde_json::json;

#[test]
fn a_file_says_the_release_it_came_from_and_none_when_that_isnt_known() {
    let item: Item = serde_json::from_value(json!({
        "id": "4031", "media_type": "movie", "title": "Alpha",
        "files": [
            { "name": "Alpha (1999)/Alpha.mkv", "release": {
                "name": "Alpha.1999.1080p.WEB-DL-GRP", "indexer": "Example",
                "quality": "WEB-DL 1080p", "grabbed_at": "2026-12-01T10:00:00Z",
                "imported_at": "2026-12-01T11:00:00Z" } },
            { "name": "Alpha (1999)/Alpha.srt" }
        ]
    }))
    .unwrap();
    let from = item.files[0].release.as_ref().unwrap();
    assert_eq!(from.name, "Alpha.1999.1080p.WEB-DL-GRP");
    assert_eq!((from.indexer.as_deref(), from.quality.as_deref()), (Some("Example"), Some("WEB-DL 1080p")));
    assert_eq!(from.grabbed_at.as_deref(), Some("2026-12-01T10:00:00Z"));
    assert_eq!(from.imported_at.as_deref(), Some("2026-12-01T11:00:00Z"));
    assert_eq!(item.files[1].release, None);

    // Only its name needed; what isn't known is left out.
    let named: FileRelease = serde_json::from_value(json!({ "name": "Alpha.1999.720p-GRP" })).unwrap();
    assert_eq!(named, FileRelease::named("Alpha.1999.720p-GRP"));
    assert_eq!(serde_json::to_value(&named).unwrap(), json!({ "name": "Alpha.1999.720p-GRP" }));
    assert!(serde_json::to_value(ItemFile::new("a.mkv", None)).unwrap().get("release").is_none());
}
