//! The media type ids plugins share: a manager, its integrations and
//! catalogues name the same kind of title alike, so the core merges them.
//! The core holds a media type opaque; one only one plugin names is that
//! plugin's own constant, and moves here when a second needs it.

pub const MOVIE: &str = "movie";
pub const SERIES: &str = "series";
pub const BOOK: &str = "book";
pub const AUDIOBOOK: &str = "audiobook";
pub const COMIC: &str = "comic";
pub const MANGA: &str = "manga";
pub const GAME: &str = "game";
pub const MUSIC: &str = "music";

/// The kind of search an indexer runs for `media_type` (in any case, its
/// other names too), as indexers' APIs call them: `movie`, `tvsearch`, `book` or `music`; none for any other.
pub fn search_kind(media_type: &str) -> Option<&'static str> {
    match media_type.trim().to_ascii_lowercase().as_str() {
        MOVIE | "film" => Some("movie"),
        SERIES | "tv" | "show" | "anime" => Some("tvsearch"),
        BOOK | "ebook" | AUDIOBOOK | COMIC | MANGA => Some("book"),
        MUSIC | "album" | "audio" => Some("music"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_media_type_is_searched_for_as_its_kind() {
        for (media, want) in [
            ("movie", Some("movie")),
            (" Film ", Some("movie")),
            ("anime", Some("tvsearch")),
            ("series", Some("tvsearch")),
            ("comic", Some("book")),
            ("audiobook", Some("book")),
            ("album", Some("music")),
            ("game", None),
            ("", None),
        ] {
            assert_eq!(search_kind(media), want, "{media:?}");
        }
    }
}
