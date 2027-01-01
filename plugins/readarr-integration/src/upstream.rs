//! Readarr's resources, as the plugin reads them.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_arr_client::{Image, cover_of};
use palantarr_sdk::RequestStatus;
use serde::Deserialize;

use crate::format::{Format, format_of};

/// The `external_ids` scheme of a work's id: only this plugin names it.
const GOODREADS: &str = "goodreads";

/// The upstream's folder under `/MediaCover/` for books' covers, beside its
/// authors' own.
pub(crate) const BOOKS: &str = "Books";

/// The parts of the book resource the plugin uses (from the library, the
/// calendar and lookups alike).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Book {
    /// The upstream's own id: 0 or absent for a lookup result not in the
    /// library.
    #[serde(default)]
    pub(crate) id: i64,
    #[serde(default)]
    pub(crate) author_id: i64,
    #[serde(default)]
    pub(crate) foreign_book_id: String,
    /// Chaptarr's catalogue ids, prefixed (`gr:`, `hc:`).
    goodreads_work_id: Option<String>,
    hardcover_book_id: Option<String>,
    /// Chaptarr's Audible ASIN, of the work's audiobook.
    #[serde(rename = "audibleASIN")]
    audible_asin: Option<String>,
    pub(crate) title: String,
    title_slug: Option<String>,
    pub(crate) overview: Option<String>,
    pub(crate) release_date: Option<DateTime<Utc>>,
    /// Chaptarr's `ebook` or `audiobook`; Readarr has none.
    media_type: Option<String>,
    /// In the calendar, lookups and Chaptarr's library; Readarr's library
    /// leaves it out.
    author: Option<Author>,
    pub(crate) series_title: Option<String>,
    #[serde(default)]
    pub(crate) genres: Vec<String>,
    pub(crate) ratings: Option<Rating>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    pub(crate) page_count: i64,
    #[serde(default)]
    pub(crate) duration_minutes: i64,
    pub(crate) narrator: Option<String>,
    #[serde(default)]
    has_files: bool,
    #[serde(default)]
    pub(crate) monitored: bool,
    #[serde(default)]
    pub(crate) statistics: Statistics,
}

impl Book {
    pub(crate) fn format_in(&self, held: &[Format]) -> Option<Format> {
        format_of(self.media_type.as_deref(), held)
    }

    /// Its author: as given, or from the authors read alongside the library.
    fn author_in<'a>(&'a self, authors: &'a [Author]) -> Option<&'a Author> {
        self.author.as_ref().or_else(|| authors.iter().find(|a| a.id > 0 && a.id == self.author_id))
    }

    /// Its item id: the work's, and its author's. `None` without both: it
    /// couldn't be requested or matched.
    pub(crate) fn item_id(&self, authors: &[Author]) -> Option<String> {
        let author = self.author_in(authors).map(|a| a.foreign_author_id.as_str()).filter(|a| !a.is_empty())?;
        (!self.foreign_book_id.is_empty()).then(|| format!("{}|{author}", self.foreign_book_id))
    }

    /// Its cover: the upstream's own copy, streamed through the plugin.
    pub(crate) fn cover(&self) -> Option<String> {
        cover_of(&self.images, BOOKS)
    }

    pub(crate) fn link(&self, public_url: Option<&str>) -> Option<String> {
        match (public_url, &self.title_slug) {
            (Some(base), Some(slug)) if self.id > 0 => Some(format!("{base}/book/{slug}")),
            _ => None,
        }
    }

    /// Its author's folders, where they're given: Chaptarr's author has one
    /// per format.
    pub(crate) fn author_folders<'a>(&'a self, authors: &'a [Author]) -> Vec<&'a str> {
        let Some(a) = self.author_in(authors) else { return vec![] };
        [&a.path, &a.ebook_folder, &a.audiobook_folder]
            .into_iter()
            .filter_map(|f| f.as_deref().filter(|f| !f.is_empty()))
            .collect()
    }

    pub(crate) fn author_name<'a>(&'a self, authors: &'a [Author]) -> Option<&'a str> {
        self.author_in(authors).and_then(|a| a.author_name.as_deref()).filter(|n| !n.is_empty())
    }

    pub(crate) fn in_library(&self) -> bool {
        self.id > 0
    }

    pub(crate) fn available(&self) -> bool {
        self.has_files || self.statistics.book_file_count > 0
    }

    /// Where a request for it stands: on hand, on its way, or not in the
    /// library.
    pub(crate) fn status(&self) -> RequestStatus {
        match (self.in_library(), self.available()) {
            (true, true) => RequestStatus::Available,
            (true, false) => RequestStatus::Approved,
            _ => RequestStatus::Requested,
        }
    }

    /// Its catalogue ids in `format`, by scheme: an audiobook's ASIN is
    /// its Audible one.
    pub(crate) fn external_ids(&self, format: Format) -> BTreeMap<String, String> {
        use palantarr_titles::scheme;
        let asin = match format {
            Format::Audiobook => &self.audible_asin,
            Format::Ebook => &None,
        };
        [
            (GOODREADS, &self.goodreads_work_id, "gr:"),
            (scheme::HARDCOVER, &self.hardcover_book_id, "hc:"),
            (scheme::ASIN, asin, ""),
        ]
        .into_iter()
        .filter_map(|(scheme, id, prefix)| {
            let id = id.as_deref()?.trim();
            let id = id.strip_prefix(prefix).unwrap_or(id);
            (!id.is_empty()).then(|| (scheme.to_owned(), id.to_owned()))
        })
        .collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Author {
    #[serde(default)]
    id: i64,
    author_name: Option<String>,
    #[serde(default)]
    foreign_author_id: String,
    /// Its folder, once it's in the library.
    path: Option<String>,
    /// Chaptarr's folder for its ebooks, and for its audiobooks: its `path`
    /// is one of them.
    ebook_folder: Option<String>,
    audiobook_folder: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Rating {
    #[serde(default)]
    pub(crate) value: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Statistics {
    #[serde(default)]
    book_file_count: i64,
    #[serde(default)]
    pub(crate) size_on_disk: i64,
}

#[cfg(test)]
mod catalogue_ids {

    #[test]
    fn a_books_catalogue_ids_lose_their_prefixes() {
        use crate::format::Format;
        // As Chaptarr gives them (tests/upstream/chaptarr).
        let b: super::Book = serde_json::from_value(serde_json::json!({
            "title": "Dracula", "foreignBookId": "hc:58472",
            "goodreadsWorkId": "gr:109103605", "hardcoverBookId": "hc:58472",
            "asin": "1603932666", "audibleASIN": "B0078PA1OA"
        }))
        .unwrap();
        let ids = b.external_ids(Format::Ebook);
        assert_eq!(ids["goodreads"], "109103605");
        assert_eq!(ids["hardcover"], "58472");
        assert!(!ids.contains_key("asin"), "an edition's ASIN, not the ebook's");
        assert_eq!(b.external_ids(Format::Audiobook)["asin"], "B0078PA1OA");
        let none: super::Book =
            serde_json::from_value(serde_json::json!({"title": "x", "hardcoverBookId": ""})).unwrap();
        assert!(none.external_ids(Format::Audiobook).is_empty());
    }
}
