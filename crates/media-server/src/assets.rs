//! An item's assets as a server lists them: its files, subtitles, cover
//! and metadata.

use palantarr_sdk::{AssetRole, AssetsResponse, MediaAsset, runtime::PluginError};

/// A server's id for something: letters, digits, `-` and `_`.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

/// `id`, if it's a server's id ([`is_id`]): else a bad request, `what` named.
pub fn checked_id<'a>(id: &'a str, what: &str) -> Result<&'a str, PluginError> {
    if is_id(id) { Ok(id) } else { Err(PluginError::BadRequest(format!("invalid {what}"))) }
}

/// The file name a path ends in, either kind of slash: `None` for none.
pub fn file_name(path: &str) -> Option<&str> {
    path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty())
}

/// A file of `role`, its type and size as known.
pub fn file(id: String, role: AssetRole, filename: String, content_type: &str, size: Option<u64>) -> MediaAsset {
    MediaAsset { size_bytes: size, ..MediaAsset::new(id, role, filename, content_type) }
}

/// A title's own file, `ext` its container: named as the server keeps it
/// at `path`, else after `title`.
pub fn video(id: String, path: Option<&str>, ext: &str, title: &str, size: Option<u64>) -> MediaAsset {
    let name = path.and_then(file_name).map_or_else(|| format!("{title}.{ext}"), str::to_owned);
    let content_type = palantarr_sdk::content_type_of(ext).unwrap_or("application/octet-stream");
    file(id, AssetRole::Primary, name, content_type, size)
}

/// The extension a subtitle in `codec` is served as: `ass`, `vtt`, or `srt`.
pub fn subtitle_ext(codec: Option<&str>) -> &'static str {
    match codec.map(str::to_ascii_lowercase).as_deref() {
        Some("ass" | "ssa") => "ass",
        Some("vtt" | "webvtt") => "vtt",
        _ => "srt",
    }
}

/// A subtitle of `title`'s, in `language` (blank is none), served as `ext`.
pub fn subtitle(id: String, title: &str, language: Option<String>, ext: &str) -> MediaAsset {
    let language = language.filter(|l| !l.trim().is_empty());
    let content_type = if ext == "vtt" { "text/vtt" } else { "text/plain; charset=utf-8" };
    let filename = format!("{title}.{}.{ext}", language.as_deref().unwrap_or("und"));
    MediaAsset { language, ..file(id, AssetRole::Subtitle, filename, content_type, None) }
}

/// Its cover or poster, a JPEG named `filename`.
pub fn artwork(id: String, filename: &str) -> MediaAsset {
    file(id, AssetRole::Artwork, filename.into(), "image/jpeg", None)
}

/// Item `item_id`'s `assets`, and last what the server says of it ([`metadata`]).
pub fn listed(mut assets: Vec<MediaAsset>, item_id: &str) -> AssetsResponse {
    assets.push(metadata(item_id));
    AssetsResponse { assets }
}

/// Item `item_id`'s `assets`, plus `cover.jpg` under `cover_id` and its metadata.
pub fn listed_with_cover(mut assets: Vec<MediaAsset>, cover_id: String, item_id: &str) -> AssetsResponse {
    assets.push(artwork(cover_id, "cover.jpg"));
    listed(assets, item_id)
}

/// Item `item_id`'s `assets`, plus `poster.jpg` under `poster_id`, if it has
/// one, and its metadata.
pub fn listed_with_poster(mut assets: Vec<MediaAsset>, poster_id: Option<String>, item_id: &str) -> AssetsResponse {
    assets.extend(poster_id.map(|id| artwork(id, "poster.jpg")));
    listed(assets, item_id)
}

/// What the server says of item `item_id`, as `metadata.json` (`meta:<id>`).
pub fn metadata(item_id: &str) -> MediaAsset {
    file(format!("meta:{item_id}"), AssetRole::Metadata, "metadata.json".into(), "application/json", None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_plain() {
        assert!(is_id("jf-1_a") && !is_id("") && !is_id("../x") && !is_id("a b"));
        assert!(matches!(checked_id("../x", "item id"), Err(PluginError::BadRequest(m)) if m == "invalid item id"));
    }

    #[test]
    fn a_video_is_named_as_kept_or_after_its_title() {
        let kept = video("p".into(), Some("/media/Dune.2021.mkv"), "mkv", "Dune", Some(9));
        assert_eq!((kept.filename.as_str(), kept.size_bytes), ("Dune.2021.mkv", Some(9)));
        assert_eq!(kept.role, AssetRole::Primary);
        let named = video("p".into(), Some("C:\\films\\"), "mp4", "Dune", None);
        assert_eq!((named.filename.as_str(), named.content_type.as_str()), ("Dune.mp4", "video/mp4"));
    }

    #[test]
    fn a_subtitle_says_its_language_and_format() {
        assert_eq!(
            [subtitle_ext(Some("SSA")), subtitle_ext(Some("webvtt")), subtitle_ext(None)],
            ["ass", "vtt", "srt"]
        );
        let vtt = subtitle("s".into(), "Dune", Some(" ".into()), "vtt");
        assert_eq!(
            (vtt.filename.as_str(), vtt.content_type.as_str(), vtt.language),
            ("Dune.und.vtt", "text/vtt", None)
        );
        let srt = subtitle("s".into(), "Dune", Some("eng".into()), "srt");
        assert_eq!((srt.filename.as_str(), srt.language.as_deref()), ("Dune.eng.srt", Some("eng")));
    }

    #[test]
    fn covers_and_metadata_are_named_alike() {
        assert_eq!(artwork("cover:1".into(), "cover.jpg").content_type, "image/jpeg");
        let meta = metadata("1");
        assert_eq!((meta.id.as_str(), meta.filename.as_str()), ("meta:1", "metadata.json"));
        let all = listed(vec![artwork("cover:1".into(), "cover.jpg")], "1");
        assert_eq!(all.assets.iter().map(|a| a.role).collect::<Vec<_>>(), [AssetRole::Artwork, AssetRole::Metadata]);
    }
}
