//! A film or series as a server holds it, and what palantarr shows of it:
//! its item, calendar entry, Home list line and `discover` and `progress`
//! entries.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_ratings::min_age;
use palantarr_sdk::{
    ArtworkRole, CalendarEntry, ContentRating, DiscoverItem, Field, FieldKind, Item, ListItem, Manifest, ProgressItem,
    events::MEDIA_AVAILABLE, icon, service,
};
use palantarr_titles::media_type::{MOVIE, SERIES};
use palantarr_titles::scheme;
use serde_json::json;

use palantarr_sdk::integration::recent_fill;

use crate::{media_types, offers, suggests, upstream_check};

/// Both.
pub const TYPES: [&str; 2] = [MOVIE, SERIES];

/// The fields a film's or series' item has: those every server fills,
/// then the `tags` this one's listing gives ([`Title::tags`]).
pub fn fields(tags: &[Field]) -> Vec<Field> {
    let all = [Field::year(), Field::genre(), Field::rating(), Field::runtime(), Field::studio()];
    all.into_iter()
        .chain(tags.iter().cloned())
        .chain([Field::new("certification", "Certification", FieldKind::Enum)])
        .collect()
}

/// A film-and-series server's manifest: its library, lookup, calendar, search,
/// artwork in `roles` by catalogue id, assets, `discover` and `progress`,
/// and what it suggests its account of the types `suggested`;
/// its newest on Home (at `order`), a title that arrived picked up, and a
/// check that `name` answers; its items' fields with the `tags` its
/// listing gives ([`fields`]). Its settings, datasets and docs are its own.
pub fn manifest(
    id: &str,
    name: &str,
    version: &str,
    order: i32,
    roles: Vec<ArtworkRole>,
    tags: &[Field],
    suggested: &[&str],
) -> Manifest {
    let types = [(MOVIE, "Movies", icon::FILM, Field::genre()), (SERIES, "Series", icon::TV, Field::genre())];
    Manifest {
        media_types: media_types(&types, &fields(tags)),
        offers: [
            offers(
                &[
                    service::LIBRARY,
                    service::LOOKUP,
                    service::CALENDAR,
                    service::SEARCH,
                    service::ARTWORK,
                    service::ASSETS,
                ],
                &TYPES,
            ),
            vec![suggests(suggested)],
        ]
        .concat(),
        artwork_roles: roles,
        artwork_schemes: vec![scheme::TMDB.into(), scheme::TVDB.into(), scheme::IMDB.into()],
        fills: vec![recent_fill(&format!("Recently added ({name})"), order)],
        subscriptions: vec![MEDIA_AVAILABLE.into()],
        checks: vec![upstream_check(name)],
        ..crate::manifest(id, name, version)
    }
}

/// A film or series on a server, as it says: blank or zero values are
/// unknown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Title {
    /// The server's id for it.
    pub id: String,
    /// [`MOVIE`] or [`SERIES`].
    pub media_type: &'static str,
    pub title: String,
    pub year: Option<i32>,
    pub overview: Option<String>,
    /// Its poster, as an image reference.
    pub image: Option<String>,
    /// Where to watch it on the server.
    pub link: Option<String>,
    /// When the server added it.
    pub added: Option<DateTime<Utc>>,
    pub genres: Vec<String>,
    /// Out of 10.
    pub rating: Option<f64>,
    /// In minutes.
    pub runtime: Option<i64>,
    /// Its studios, a `studio` tag each.
    pub studios: Vec<String>,
    /// Who it's by, and its collections, as the server's listing names
    /// them: by prefix (`director`, `author`, `cast`, `collection`).
    pub tags: BTreeMap<&'static str, Vec<String>>,
    pub certification: Option<String>,
    pub external_ids: BTreeMap<String, String>,
}

impl Title {
    fn year(&self) -> Option<i32> {
        self.year.filter(|y| *y > 0)
    }

    fn certification(&self) -> Option<&str> {
        self.certification.as_deref().map(str::trim).filter(|c| !c.is_empty())
    }

    fn content_rating(&self) -> Option<ContentRating> {
        let cert = self.certification();
        ContentRating::of(cert.map(str::to_owned), cert.and_then(min_age))
    }

    /// Its item, in the library.
    pub fn item(&self) -> Item {
        let mut f = BTreeMap::new();
        if let Some(y) = self.year() {
            f.insert("year".into(), json!(y));
        }
        if !self.genres.is_empty() {
            f.insert("genre".into(), json!(self.genres));
        }
        if let Some(r) = self.rating.filter(|r| *r > 0.0) {
            f.insert("rating".into(), json!(palantarr_sdk::rounded(r, 1)));
        }
        if let Some(mins) = self.runtime.filter(|m| *m > 0) {
            f.insert("runtime".into(), json!(mins));
        }
        let studios = std::iter::once(("studio", &self.studios)).chain(self.tags.iter().map(|(p, names)| (*p, names)));
        for (prefix, names) in studios {
            let names: Vec<&str> = names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()).collect();
            if !names.is_empty() {
                f.insert(prefix.into(), json!(names));
            }
        }
        if let Some(c) = self.certification() {
            f.insert("certification".into(), json!(c));
        }
        Item {
            id: self.id.clone(),
            media_type: self.media_type.into(),
            title: self.title.clone(),
            subtitle: self.year().map(|y| y.to_string()),
            overview: self.overview.clone().filter(|o| !o.is_empty()),
            image: self.image.clone(),
            link: self.link.clone(),
            available: true,
            added_at: self.added,
            asset_types: vec!["video/*".into()],
            content_rating: self.content_rating(),
            fields: f,
            external_ids: self.external_ids.clone(),
            ..Default::default()
        }
    }

    /// Its being added to `server`, if that was from `start` to `end`.
    pub fn added_entry(&self, start: NaiveDate, end: NaiveDate, server: &str) -> Option<CalendarEntry> {
        let at = self.added?;
        if !(start..=end).contains(&at.date_naive()) {
            return None;
        }
        Some(CalendarEntry {
            id: format!("added:{}", self.id),
            media_type: self.media_type.into(),
            title: self.title.clone(),
            subtitle: self.year().map(|y| y.to_string()),
            label: format!("Added to {server}"),
            at,
            all_day: true,
            available: true,
            image: self.image.clone(),
            link: self.link.clone(),
            content_rating: self.content_rating(),
            external_ids: self.external_ids.clone(),
        })
    }

    /// Its line in the Home widget of what was added: what it is, and its year.
    pub fn list_item(&self) -> ListItem {
        let kind = if self.media_type == SERIES { "Series" } else { "Movie" };
        ListItem {
            title: self.title.clone(),
            subtitle: Some(match self.year() {
                Some(y) => format!("{kind} · {y}"),
                None => kind.into(),
            }),
            image: self.image.clone(),
            link: self.link.clone(),
            at: self.added,
            item: Some(self.item().into()),
        }
    }

    /// Its entry in a `discover` list: on the server, so in the library.
    pub fn discover_item(&self) -> DiscoverItem {
        let year = self.year();
        DiscoverItem {
            id: self.id.clone(),
            media_type: self.media_type.into(),
            title: self.title.clone(),
            subtitle: year.map(|y| y.to_string()),
            year,
            overview: self.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned),
            image: self.image.clone(),
            external_ids: self.external_ids.clone(),
            in_library: true,
            content_rating: self.content_rating(),
            link: self.link.clone(),
        }
    }

    /// Its `progress` entry: whether it's `finished`, how far into it
    /// (`position`), how often and last when, and the size of its files
    /// (none for `0`).
    pub fn progress(
        &self,
        finished: bool,
        position: Option<f64>,
        count: u64,
        last_at: Option<DateTime<Utc>>,
        size: u64,
    ) -> ProgressItem {
        ProgressItem {
            item_id: self.id.clone(),
            media_type: self.media_type.into(),
            title: self.title.clone(),
            finished,
            position,
            count,
            last_at,
            size_bytes: (size > 0).then_some(size),
            external_ids: self.external_ids.clone(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dune() -> Title {
        Title {
            id: "42".into(),
            media_type: MOVIE,
            title: "Dune".into(),
            year: Some(2021),
            overview: Some(" Desert planet. ".into()),
            added: DateTime::from_timestamp(1_795_132_800, 0),
            genres: vec!["Sci-Fi".into()],
            rating: Some(8.04),
            runtime: Some(155),
            studios: vec![" ".into()],
            tags: BTreeMap::from([("director", vec!["Ada Vance".into()]), ("cast", vec![])]),
            certification: Some(" PG-13 ".into()),
            external_ids: BTreeMap::from([("tmdb".into(), "438631".into())]),
            ..Default::default()
        }
    }

    #[test]
    fn a_servers_manifest_offers_discover_and_progress_for_films_and_series() {
        let m = manifest("shelf", "Shelf", "0.1.0", 20, vec![ArtworkRole::Cover], &[Field::director()], &TYPES);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        let scoped: Vec<_> = m.offers.iter().filter(|o| !o.media_types.is_empty()).collect();
        assert_eq!(
            scoped.iter().map(|o| o.capability.as_str()).collect::<Vec<_>>(),
            ["discover", "progress", "discover.personal"]
        );
        assert_eq!(scoped.iter().map(|o| o.personal).collect::<Vec<_>>(), [false, false, true]);
        assert!(scoped.iter().all(|o| o.media_types == vec!["movie", "series"]));
        assert_eq!(m.fills[0].label, "Recently added (Shelf)");
    }

    #[test]
    fn an_item_has_the_fields_it_knows_and_its_age() {
        let i = dune().item();
        assert_eq!(i.subtitle.as_deref(), Some("2021"));
        assert_eq!(i.arrived(), dune().added);
        assert_eq!((i.fields["rating"].clone(), i.fields["runtime"].clone()), (json!(8.0), json!(155)));
        assert_eq!(i.fields["certification"], "PG-13");
        assert!(!i.fields.contains_key("studio"), "blank is unknown");
        assert_eq!((i.fields.get("director"), i.fields.get("cast")), (Some(&json!(["Ada Vance"])), None));
        assert_eq!(i.content_rating.and_then(|r| r.min_age), Some(13));
        let declared: Vec<String> = fields(&[Field::director(), Field::cast()]).into_iter().map(|f| f.id).collect();
        assert!(i.fields.keys().all(|k| declared.contains(k)));
        assert!(Title { year: Some(0), ..dune() }.item().subtitle.is_none());
    }

    #[test]
    fn its_arrival_is_on_the_calendar_in_its_range() {
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap_or_default();
        let e = dune().added_entry(d(11, 1), d(11, 30), "Shelfserver").expect("in range");
        assert_eq!((e.id.as_str(), e.label.as_str()), ("added:42", "Added to Shelfserver"));
        assert!(dune().added_entry(d(12, 1), d(12, 31), "Shelfserver").is_none());
        assert!(Title { added: None, ..dune() }.added_entry(d(11, 1), d(11, 30), "Shelfserver").is_none());
    }

    #[test]
    fn its_list_line_discover_and_progress_entries_say_which_it_is() {
        assert_eq!(dune().list_item().subtitle.as_deref(), Some("Movie · 2021"));
        let silo = Title { media_type: SERIES, year: None, ..dune() };
        assert_eq!(silo.list_item().subtitle.as_deref(), Some("Series"));
        let d = dune().discover_item();
        assert_eq!(d.content_rating, dune().content_rating());
        assert!(d.content_rating.is_some());
        assert_eq!((d.overview.as_deref(), d.in_library), (Some("Desert planet."), true));
        let p = dune().progress(false, Some(0.5), 1, None, 0);
        assert_eq!((p.item_id.as_str(), p.media_type.as_str(), p.external_ids.len()), ("42", "movie", 1));
        assert_eq!((p.position, p.size_bytes), (Some(0.5), None));
    }
}
