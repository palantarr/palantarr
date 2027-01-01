//! The logs other programs import, for the media types that have one: what
//! someone watched, what they read. The headings are the ones the widely
//! read layouts have: a film diary's (`imdbID`, `WatchedDate`), and the
//! shelves of a reading site's export (`Exclusive Shelf`, `Date Read`).

use palantarr_sdk::{CellFrom, Field, MediaType, UserTable};

use crate::{
    media_type::{AUDIOBOOK, BOOK, MOVIE},
    scheme::{IMDB, ISBN, TMDB},
};

/// `of` with the logs its kind of title has.
pub fn logged(of: MediaType) -> MediaType {
    match of.id.as_str() {
        MOVIE => of.table(watched("Movies (watch log)")),
        BOOK => of.table(read("Books (reading log)")),
        AUDIOBOOK => of.table(read("Audiobooks (reading log)")),
        _ => of,
    }
}

/// Finished alone: a row is a film watched, dated or not.
fn watched(file: &str) -> UserTable {
    UserTable::new(file)
        .finished()
        .column("Title", CellFrom::Title)
        .column("Year", CellFrom::field(Field::year().id))
        .column("Directors", CellFrom::field(Field::director().id))
        .column("imdbID", CellFrom::id(IMDB))
        .column("tmdbID", CellFrom::id(TMDB))
        .column("WatchedDate", CellFrom::FinishedAt { slashes: false })
        .column("Tags", CellFrom::Tags)
}

fn read(file: &str) -> UserTable {
    let isbn = |length| CellFrom::Id { scheme: ISBN.into(), length: Some(length) };
    let state = |finished: &str, started: &str| CellFrom::State { finished: finished.into(), started: started.into() };
    UserTable::new(file)
        .column("Title", CellFrom::Title)
        .column("Author", CellFrom::field(Field::author().id))
        .column("ISBN", isbn(10))
        .column("ISBN13", isbn(13))
        .column("Exclusive Shelf", state("read", "currently-reading"))
        .column("Date Read", CellFrom::FinishedAt { slashes: true })
        .column("Read Count", state("1", "0"))
        .column("Bookshelves", CellFrom::Tags)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::Manifest;

    use super::*;
    use crate::media_type::GAME;

    #[test]
    fn a_film_and_a_book_have_a_log_and_a_game_none() {
        let of = |id: &str| logged(MediaType::new(id, "Titles"));
        assert!(of(GAME).tables.is_empty());
        let media_types = [MOVIE, BOOK, AUDIOBOOK].map(of).to_vec();
        let files: Vec<_> = media_types.iter().flat_map(|t| &t.tables).map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["Movies (watch log)", "Books (reading log)", "Audiobooks (reading log)"]);
        let m = Manifest { media_types, ..Manifest::new("p", "P", "1") };
        assert_eq!(m.problems(), Vec::<String>::new());
    }
}
