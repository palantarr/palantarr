//! A Movies instance with a variant (`4k`): every film it holds is that
//! variant, and a call naming another isn't its to answer.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use chrono::NaiveDate;
use palantarr_manager::{Described, Keeper, Manager};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies, MoviesConfig};
use palantarr_sdk::{CalendarQuery, ItemRef, LibraryQuery, runtime::PluginError, testing::FakeServer};

/// A film, owned with its file or wanted.
fn film(id: &str, title: &str, owned: bool) -> MovieRecord {
    MovieRecord {
        id: id.into(),
        about: Described {
            title: title.into(),
            year: Some(1999),
            release_date: Some("2026-12-20".into()),
            ..Default::default()
        },
        status: if owned { "owned" } else { "wanted" }.into(),
        monitored: true,
        file_path: owned.then(|| format!("{title} (1999)/{title}.mkv")),
        ..Default::default()
    }
}

fn four_k() -> MoviesConfig {
    MoviesConfig { variant: Some("4k".into()), ..MoviesConfig::default() }
}

/// A request for `tmdb-603`, naming `variant`.
fn asked(variant: Option<&str>) -> ItemRef {
    ItemRef { variant: variant.map(Into::into), ..ItemRef::new("movie", "tmdb-603") }
}

#[tokio::test]
async fn a_manager_with_a_variant_holds_each_film_as_that_variant_on_hand_only_when_it_is() {
    FakeServer::serving(async {
        let plugin = Movies::default();
        plugin.movies.put(&film("tmdb-550", "Fight Club", false)).await.unwrap();
        plugin.movies.put(&film("tmdb-603", "The Matrix", true)).await.unwrap();

        let items = plugin.library_with(&four_k(), LibraryQuery::default()).await.unwrap();
        let (wanted, owned) = (&items[0], &items[1]);
        assert_eq!((wanted.variants.as_slice(), wanted.available_variants.is_empty()), (&["4k".to_owned()][..], true));
        assert_eq!(
            (owned.variants.as_slice(), owned.available_variants.as_slice()),
            (&["4k".to_owned()][..], &["4k".to_owned()][..])
        );
        assert_eq!(owned.files[0].variant.as_deref(), Some("4k"), "its file is that variant");
        assert_eq!(owned.fields["variant"], "4k");
        let one = plugin.item_with(&four_k(), "movie", "tmdb-603").await.unwrap().unwrap();
        assert_eq!(one.available_variants, ["4k"]);
        let rows = plugin.rows(&four_k(), "movies").await.unwrap().rows;
        assert!(rows.iter().all(|r| r["variant"] == "4k"), "{rows:?}");
        let december = CalendarQuery {
            start: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
        };
        let dated = plugin.calendar_with(&four_k(), december).await.unwrap();
        assert!(dated.iter().all(|e| e.subtitle.as_deref() == Some("1999 · 4k")), "{dated:?}");

        // Without one, nothing changes.
        let plain = MoviesConfig::default();
        let items = plugin.library_with(&plain, LibraryQuery::default()).await.unwrap();
        assert!(items.iter().all(|i| i.variants.is_empty() && i.available_variants.is_empty()));
        assert!(!items[1].fields.contains_key("variant") && items[1].files[0].variant.is_none());
        let rows = plugin.rows(&plain, "movies").await.unwrap().rows;
        assert!(rows.iter().all(|r| !r.contains_key("variant")));
        let dated = plugin.calendar_with(&plain, december).await.unwrap();
        assert!(dated.iter().all(|e| e.subtitle.as_deref() == Some("1999")), "{dated:?}");
    })
    .await;
}

#[tokio::test]
async fn a_request_naming_another_variant_is_refused_and_its_own_is_no_profile() {
    FakeServer::serving(async {
        let plugin = Movies::default();
        let refused = plugin.request_with(&four_k(), asked(Some("hd"))).await.unwrap_err();
        assert!(matches!(&refused, PluginError::BadRequest(m) if m.contains("\"hd\"")), "{refused}");
        assert!(plugin.movies.get("tmdb-603").await.unwrap().is_none(), "nothing kept");

        // Its own names the instance, not a quality profile.
        plugin.request_with(&four_k(), asked(Some("4K"))).await.unwrap();
        assert_eq!(plugin.movies.get("tmdb-603").await.unwrap().unwrap().quality_profile, "");

        // Where things stand, only for its own variant.
        let statuses =
            plugin.statuses_with(&four_k(), vec![asked(Some("hd")), asked(Some("4k")), asked(None)]).await.unwrap();
        let said: Vec<_> = statuses.iter().map(|s| s.item.variant.as_deref()).collect();
        assert_eq!(said, [Some("4k"), None]);

        // Without the setting, a request's variant is still its profile.
        let plain = MoviesConfig::default();
        let other = ItemRef { variant: Some("hd-1080p".into()), ..ItemRef::new("movie", "tmdb-550") };
        plugin.request_with(&plain, other.clone()).await.unwrap();
        assert_eq!(plugin.movies.get("tmdb-550").await.unwrap().unwrap().quality_profile, "hd-1080p");
        assert_eq!(plugin.statuses_with(&plain, vec![other]).await.unwrap().len(), 1);
    })
    .await;
}
