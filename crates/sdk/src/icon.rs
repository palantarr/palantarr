//! Line glyphs for [`MediaType::icon`](crate::MediaType::icon) and the like,
//! as `data:` URLs, named for what they draw: grey strokes on a 24 px
//! square, like the app's own.

/// A 24 px glyph of `$shapes` (URL-encoded SVG elements).
macro_rules! glyph {
    ($shapes:literal) => {
        concat!(
            "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' ",
            "stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E",
            $shapes,
            "%3C/svg%3E"
        )
    };
}

/// A closed book.
pub const BOOK: &str = glyph!(
    "%3Cpath d='M4 19.5A2.5 2.5 0 0 1 6.5 17H20V3H6.5A2.5 2.5 0 0 0 4 5.5z'/%3E%3Cpath d='M4 19.5A2.5 2.5 0 0 0 6.5 22H20v-5'/%3E"
);
/// A strip of film.
pub const FILM: &str = glyph!(
    "%3Crect x='2' y='2' width='20' height='20' rx='2.2'/%3E%3Cpath d='M7 2v20M17 2v20M2 12h20M2 7h5M2 17h5M17 17h5M17 7h5'/%3E"
);
/// A speech bubble.
pub const SPEECH: &str = glyph!(
    "%3Cpath d='M21 11.5a8.4 8.4 0 0 1-9 8.4 8.6 8.6 0 0 1-3.8-.9L3 21l1.9-5.7A8.4 8.4 0 0 1 12 3a8.4 8.4 0 0 1 9 8.5z'/%3E"
);
/// A television.
pub const TV: &str = glyph!("%3Crect x='2' y='7' width='20' height='14' rx='2'/%3E%3Cpath d='m17 2-5 5-5-5'/%3E");
/// Headphones.
pub const HEADPHONES: &str = glyph!(
    "%3Cpath d='M3 18v-6a9 9 0 0 1 18 0v6'/%3E%3Cpath d='M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z'/%3E"
);
/// A page of panels.
pub const PANELS: &str = glyph!(
    "%3Crect x='3' y='3' width='8' height='8' rx='1'/%3E%3Crect x='13' y='3' width='8' height='12' rx='1'/%3E%3Crect x='3' y='13' width='8' height='8' rx='1'/%3E%3Crect x='13' y='17' width='8' height='4' rx='1'/%3E"
);
/// A pair of notes.
pub const NOTES: &str =
    glyph!("%3Cpath d='M9 18V5l12-2v13'/%3E%3Ccircle cx='6' cy='18' r='3'/%3E%3Ccircle cx='18' cy='16' r='3'/%3E");

#[cfg(test)]
mod tests {
    #[test]
    fn each_glyph_is_one_whole_svg() {
        for glyph in
            [super::BOOK, super::FILM, super::SPEECH, super::TV, super::HEADPHONES, super::PANELS, super::NOTES]
        {
            assert!(glyph.starts_with("data:image/svg+xml,%3Csvg ") && glyph.ends_with("%3C/svg%3E"), "{glyph}");
            assert_eq!(glyph.matches("%3Csvg").count(), 1, "{glyph}");
        }
    }
}
