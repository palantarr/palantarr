//! `catalogue.export`: the films, as another manager takes them on.

use std::collections::BTreeMap;

use palantarr_arr_client::brokered::Arr;
use palantarr_arr_client::{Labels, Titled, poster_url};
use palantarr_sdk::runtime::PluginError;
use serde_json::{Value, json};

use crate::{Config, MOVIE, Radarr, upstream::Movie};

impl Radarr {
    /// `catalogue.export`: its films, as another manager takes them on.
    pub(crate) async fn catalogue(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: palantarr_sdk::CatalogueExportRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad catalogue.export payload: {e}")))?;
        if !req.wants_media(MOVIE) {
            return Ok(json!(palantarr_sdk::CatalogueExport::default()));
        }
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[]).await?;
        let labels = Labels::of(&self.client(c)).await?;
        let titles = movies
            .into_iter()
            .filter(|m| !m.title.trim().is_empty())
            .map(|m| {
                let external_ids = m.external_ids();
                let file = m.movie_file.as_ref().and_then(|f| {
                    Some(palantarr_sdk::ExportedFile {
                        path: f.file.item_file(&[])?.name,
                        size_bytes: f.file.size().or(u64::try_from(m.size_on_disk).ok().filter(|s| *s > 0)),
                        quality: f.file.quality_name(),
                        resolution: f.file.resolution(),
                        edition: f.edition.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
                    })
                });
                palantarr_sdk::ExportedTitle {
                    year: m.year,
                    overview: m.overview,
                    genres: m.genres,
                    rating: m.ratings.tmdb.as_ref().or(m.ratings.imdb.as_ref()).map(|r| r.value),
                    image: poster_url(&m.images),
                    released: m
                        .digital_release
                        .or(m.physical_release)
                        .or(m.in_cinemas)
                        .map(|d| d.format("%Y-%m-%d").to_string()),
                    external_ids,
                    monitored: m.monitored,
                    tags: labels.tags(&m.tags),
                    profile: labels.profile(m.quality_profile_id),
                    status: None,
                    folder: None,
                    fields: BTreeMap::new(),
                    file,
                    parts: vec![],
                    title: m.title,
                }
            })
            .collect();
        Ok(json!(palantarr_sdk::CatalogueExport { titles }))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_arr_client::testing::answering;

    use super::*;
    use crate::tests::config;
    use palantarr_arr_client::integration::Managed;
    use palantarr_sdk::integration::Brokered;

    #[tokio::test]
    async fn its_films_export_as_another_manager_takes_them_on() {
        let url = answering(vec![
            ("/api/v3/movie", json!([
                { "id": 1, "tmdbId": 603, "imdbId": "tt0133093", "title": "The Matrix", "year": 1999,
                  "overview": "A hacker learns the truth.", "monitored": true, "hasFile": true, "sizeOnDisk": 900,
                  "qualityProfileId": 4, "tags": [2], "genres": ["Action"],
                  "ratings": { "tmdb": { "value": 8.2 } },
                  "images": [{ "coverType": "poster", "remoteUrl": "https://img.example/603.jpg" }],
                  "digitalRelease": "1999-09-21T00:00:00Z",
                  "movieFile": { "relativePath": "The Matrix (1999)/The.Matrix.1999.1080p.mkv", "size": 900,
                                 "edition": "", "quality": { "quality": { "name": "Bluray-1080p", "resolution": 1080 } } } },
                { "id": 2, "tmdbId": 0, "title": "Unreleased", "monitored": false }
            ])),
            ("/api/v3/qualityprofile", json!([{ "id": 4, "name": "HD-1080p" }])),
            ("/api/v3/tag", json!([{ "id": 2, "label": "kids" }])),
        ])
        .await;
        let cfg = config(&url);
        let out = Managed(Radarr::default())
            .capability(&cfg, "catalogue.export", json!({ "media_type": "movie" }))
            .await
            .unwrap();
        let export: palantarr_sdk::CatalogueExport = serde_json::from_value(out).unwrap();
        let film = &export.titles[0];
        assert_eq!((film.title.as_str(), film.year, film.monitored), ("The Matrix", Some(1999), true));
        assert_eq!(film.external_ids.get("tmdb").map(String::as_str), Some("603"));
        assert_eq!(film.external_ids.get("imdb").map(String::as_str), Some("tt0133093"));
        assert_eq!((film.profile.as_deref(), film.tags.as_slice()), (Some("HD-1080p"), &["kids".to_owned()][..]));
        assert_eq!((film.rating, film.released.as_deref()), (Some(8.2), Some("1999-09-21")));
        assert_eq!(film.image.as_deref(), Some("https://img.example/603.jpg"));
        let file = film.file.as_ref().unwrap();
        assert_eq!(file.path, "The Matrix (1999)/The.Matrix.1999.1080p.mkv");
        assert_eq!((file.quality.as_deref(), file.resolution.as_deref()), (Some("Bluray-1080p"), Some("1080p")));
        assert_eq!((file.size_bytes, file.edition.as_deref()), (Some(900), None));
        // No file, no tmdb id: just what it has.
        assert!(export.titles[1].file.is_none() && export.titles[1].external_ids.is_empty());
        // Another media type: nothing.
        let other = Managed(Radarr::default())
            .capability(&cfg, "catalogue.export", json!({ "media_type": "book" }))
            .await
            .unwrap();
        assert_eq!(other, json!({ "titles": [] }));
    }
}
