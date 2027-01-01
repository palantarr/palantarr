//! The calendar, library, search and item views, and covers: a Readarr's
//! books as palantarr's items and entries.

use chrono::{Datelike, NaiveDate};
use palantarr_arr_client::files::{ArrFile, item_files};
use palantarr_arr_client::prelude::*;
use std::collections::BTreeMap;

use crate::{
    Config, Readarr,
    format::{Flavour, Format, formats},
    upstream::{Author, BOOKS, Book},
};

impl Readarr {
    /// The library, with the authors its rows name. Chaptarr includes them,
    /// and answers with only `format`'s rows when asked; Readarr's rows name
    /// only their author's id, so its authors are read at the same time.
    pub(crate) async fn books(
        &self,
        c: &Config,
        format: Option<Format>,
    ) -> Result<(Vec<Book>, Vec<Author>), PluginError> {
        match c.flavour {
            Flavour::Chaptarr => {
                let mut q = vec![("include", "author".to_owned())];
                if let Some(f) = format {
                    q.push(("mediaType", f.upstream().into()));
                }
                Ok((self.client(c).get_json("book", &q).await?, vec![]))
            }
            Flavour::Readarr => {
                let client = self.client(c);
                Ok(futures::try_join!(client.get_json("book", &[]), client.get_json("author", &[]))?)
            }
        }
    }

    /// The library's book of `format` this item id names, with the authors
    /// its row names. Readarr's slug for a book is its foreign id: the one
    /// book is read by it, then its author.
    pub(crate) async fn library_book(
        &self,
        c: &Config,
        format: Format,
        item_id: &str,
    ) -> Result<Option<(Book, Vec<Author>)>, PluginError> {
        let foreign_book = item_id.split('|').next().unwrap_or(item_id);
        let named =
            |b: &Book| b.in_library() && b.foreign_book_id == foreign_book && b.format_in(c.held) == Some(format);
        let book = match c.flavour {
            Flavour::Chaptarr => self.books(c, Some(format)).await?.0.into_iter().find(named),
            Flavour::Readarr => {
                let rows: Vec<Book> =
                    self.client(c).get_json("book", &[("titleSlug", foreign_book.to_owned())]).await?;
                rows.into_iter().find(named)
            }
        };
        let Some(book) = book else { return Ok(None) };
        let authors = match c.flavour {
            Flavour::Readarr if book.author_id > 0 => {
                vec![self.client(c).get_json(&format!("author/{}", book.author_id), &[]).await?]
            }
            _ => vec![],
        };
        Ok(Some((book, authors)))
    }
}

#[async_trait]
impl Views for Readarr {
    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let public_url = c.up.public_url.as_deref();
        if c.calendar_from_library() {
            let (books, _) = self.books(c, None).await?;
            let mut entries: Vec<CalendarEntry> = books
                .iter()
                .filter(|b| b.monitored)
                .filter_map(|b| entry(b, c.held, q.start, q.end, public_url))
                .collect();
            entries.sort_by_key(|e| e.at);
            return Ok(entries);
        }
        let books: Vec<Book> = self
            .client(c)
            .get_json(
                "calendar",
                &[
                    ("start", q.start.to_string()),
                    ("end", (q.end + chrono::Days::new(1)).to_string()),
                    ("unmonitored", "false".into()),
                    ("includeAuthor", "true".into()),
                ],
            )
            .await?;
        Ok(books.iter().filter_map(|b| entry(b, c.held, q.start, q.end, public_url)).collect())
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let wanted = formats(q.media_type.as_deref(), c.held);
        if wanted.is_empty() {
            return Ok(vec![]);
        }
        let one = (wanted.len() == 1).then(|| wanted[0]);
        let (books, authors) = self.books(c, one).await?;
        Ok(books
            .iter()
            .filter_map(|b| {
                let f = b.format_in(c.held).filter(|f| wanted.contains(f))?;
                item(b, f, &authors, c.up.public_url.as_deref())
            })
            .collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let wanted = formats(q.media_type.as_deref(), c.held);
        if wanted.is_empty() {
            return Ok(vec![]);
        }
        let found: Vec<Book> = self.client(c).get_json("book/lookup", &[("term", q.q.clone())]).await?;
        // A row in a format is that format; a remote result in none can be
        // asked for in any held.
        Ok(found
            .iter()
            .flat_map(|b| {
                let fs = b.format_in(c.held).map_or_else(|| c.held.to_vec(), |f| vec![f]);
                fs.into_iter().filter(|f| wanted.contains(f)).filter_map(|f| {
                    item(b, f, &[], c.up.public_url.as_deref())
                        .map(|item| SearchResult { item, in_library: b.in_library() })
                })
            })
            .collect())
    }

    /// A book in the library, by its item id, with its files.
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Some(format) = Format::from_media_type(media_type).filter(|f| c.held.contains(f)) else {
            return Ok(None);
        };
        let Some((book, authors)) = self.library_book(c, format, id.trim()).await? else {
            return Ok(None);
        };
        let Some(mut it) = item(&book, format, &authors, c.up.public_url.as_deref()) else {
            return Ok(None);
        };
        let files: Vec<ArrFile> = self.client(c).get_json("bookfile", &[("bookId", book.id.to_string())]).await?;
        it.files = book_files(&book.author_folders(&authors), &files);
        Ok(Some(it))
    }

    /// A book's or author's artwork, by its path under `/MediaCover/`:
    /// `None` for another ref or one the upstream hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        Ok(self.client(c).media_cover_file(reference, BOOKS).await?)
    }
}

pub(crate) fn fields(format: Format) -> Vec<Field> {
    let mut f = vec![Field::author(), Field::year(), Field::genre(), Field::rating(), Field::collection()];
    match format {
        Format::Ebook => f.push(Field::pages()),
        Format::Audiobook => {
            f.push(Field::narrator());
            f.push(Field::runtime());
        }
    }
    f
}

/// A book as an item of `format`, with the fields above where the upstream
/// has them.
pub(crate) fn item(b: &Book, format: Format, authors: &[Author], public_url: Option<&str>) -> Option<Item> {
    let id = b.item_id(authors)?;
    let mut fields = BTreeMap::new();
    let mut put = |k: &str, v: Value| {
        fields.insert(k.to_owned(), v);
    };
    let author = b.author_name(authors);
    if let Some(a) = author {
        put("author", json!([a]));
    }
    let year = b.release_date.map(|d| d.year()).filter(|y| *y > 1);
    if let Some(y) = year {
        put("year", json!(y));
    }
    if !b.genres.is_empty() {
        put("genre", json!(b.genres));
    }
    if let Some(r) = b.ratings.as_ref().filter(|r| r.value > 0.0) {
        put("rating", json!(palantarr_sdk::rounded(r.value, 1)));
    }
    let series = series_of(b.series_title.as_deref().unwrap_or_default());
    if !series.is_empty() {
        put("collection", json!(series));
    }
    match format {
        Format::Ebook if b.page_count > 0 => put("pages", json!(b.page_count)),
        Format::Audiobook => {
            let narrators = palantarr_sdk::listed(b.narrator.as_deref().unwrap_or_default());
            if !narrators.is_empty() {
                put("narrator", json!(narrators));
            }
            if b.duration_minutes > 0 {
                put("runtime", json!(b.duration_minutes));
            }
        }
        _ => {}
    }
    let subtitle = match (author, year) {
        (Some(a), Some(y)) => Some(format!("{a} · {y}")),
        (Some(a), None) => Some(a.to_owned()),
        (None, Some(y)) => Some(y.to_string()),
        (None, None) => None,
    };
    Some(Item {
        content_rating: None,
        id,
        media_type: format.media_type().into(),
        title: b.title.clone(),
        subtitle,
        overview: b.overview.clone().filter(|o| !o.is_empty()),
        image: b.cover(),
        link: b.link(public_url),
        available: b.available(),
        fields,
        external_ids: b.external_ids(format),
        ..Default::default()
    })
}

/// Each series a book is in, without its place there: the upstream joins
/// them as `Name #2; Other`.
fn series_of(joined: &str) -> Vec<&str> {
    joined
        .split(';')
        .map(|s| s.rsplit_once(" #").map_or(s, |(name, _)| name).trim())
        .filter(|s| !s.is_empty())
        .collect()
}

/// A book's files, named within whichever of its author's folders holds
/// each.
pub(crate) fn book_files(folders: &[&str], files: &[ArrFile]) -> Vec<palantarr_sdk::ItemFile> {
    item_files(files, folders, |_| vec![])
}

/// A book's release as a calendar entry, if it's of a held format and falls
/// within `[start, end]`.
pub(crate) fn entry(
    b: &Book,
    held: &[Format],
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Option<CalendarEntry> {
    let at = b.release_date?;
    let format = b.format_in(held)?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    Some(CalendarEntry {
        content_rating: None,
        id: b.id.to_string(),
        media_type: format.media_type().into(),
        title: b.title.clone(),
        subtitle: b.author_name(&[]).map(str::to_owned),
        label: match format {
            Format::Ebook => "Published",
            Format::Audiobook => "Audiobook release",
        }
        .into(),
        at,
        all_day: true,
        available: b.available(),
        image: b.cover(),
        link: b.link(public_url),
        ..Default::default()
    })
}
