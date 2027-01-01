//! The `external_ids` schemes plugins share: which catalogue an id is
//! from, so items from different plugins merge and a plugin can look one
//! up. The contract holds a scheme opaque; a scheme only one plugin names
//! is that plugin's own constant, and moves here when a second needs it.

pub const TMDB: &str = "tmdb";
pub const IMDB: &str = "imdb";
pub const TVDB: &str = "tvdb";
pub const IGDB: &str = "igdb";
pub const COMICVINE: &str = "comicvine";
pub const MANGADEX: &str = "mangadex";
pub const ISBN: &str = "isbn";
/// An Amazon ASIN: an audiobook's is its Audible one.
pub const ASIN: &str = "asin";
pub const HARDCOVER: &str = "hardcover";
pub const ANILIST: &str = "anilist";
pub const MYANIMELIST: &str = "myanimelist";
/// An Internet Archive item's identifier (`archive.org/details/<id>`).
pub const IARCHIVE: &str = "iarchive";
/// A MusicBrainz release's id (a UUID): an album as one edition of it.
pub const MUSICBRAINZ_RELEASE: &str = "musicbrainz_release";
