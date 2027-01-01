//! `catalogue.export`: the series, with their seasons and episodes, as
//! another manager takes them on.

use std::collections::BTreeMap;

use palantarr_arr_client::brokered::Arr;
use palantarr_arr_client::{Image, Labels, poster_url};
use palantarr_sdk::runtime::PluginError;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Config, SERIES, Sonarr,
    upstream::{Rating, day, series_ids},
};

impl Sonarr {
    /// `catalogue.export`: the series, with their seasons and episodes, as
    /// another manager takes them on. Specials (season 0) are left out.
    pub(crate) async fn catalogue(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        use palantarr_sdk::{CatalogueExport, CatalogueExportRequest, ExportedTitle};
        let req: CatalogueExportRequest = serde_json::from_value(payload)
            .map_err(|e| PluginError::BadRequest(format!("bad catalogue.export payload: {e}")))?;
        if !req.wants_media(SERIES) {
            return Ok(json!(CatalogueExport::default()));
        }
        let series: Vec<ExportSeries> = self.client(c).get_json("series", &[]).await?;
        let labels = Labels::of(&self.client(c)).await?;
        let mut titles = Vec::with_capacity(series.len());
        for dto in series.into_iter().filter(|s| !s.title.trim().is_empty()) {
            let q = [("seriesId", dto.id.to_string())];
            let episodes: Vec<ExportEpisode> = self.client(c).get_json("episode", &q).await?;
            let files: Vec<ExportEpisodeFile> = self.client(c).get_json("episodefile", &q).await?;
            let external_ids = series_ids(dto.tvdb_id, dto.tmdb_id, dto.imdb_id.as_deref());
            let seasons = exported_seasons(&dto, episodes, &files);
            let mut fields = BTreeMap::new();
            for (name, value) in [("network", dto.network), ("certification", dto.certification)] {
                if let Some(v) = value.filter(|v| !v.trim().is_empty()) {
                    fields.insert(name.to_owned(), json!(v));
                }
            }
            titles.push(ExportedTitle {
                year: dto.year.filter(|y| *y > 0),
                overview: dto.overview.filter(|s| !s.trim().is_empty()),
                genres: dto.genres,
                rating: dto
                    .ratings
                    .map(|r| r.value)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| palantarr_sdk::rounded(v, 1)),
                image: poster_url(&dto.images),
                released: None,
                external_ids,
                monitored: dto.monitored,
                tags: labels.tags(&dto.tags),
                profile: labels.profile(dto.quality_profile_id),
                status: dto.status.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()),
                folder: dto.path.map(|p| p.replace('\\', "/")),
                fields,
                file: None,
                parts: seasons,
                title: dto.title,
            });
        }
        Ok(json!(CatalogueExport { titles }))
    }
}

/// A series as `catalogue.export` reads it from the library.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportSeries {
    id: i64,
    #[serde(default)]
    tvdb_id: i64,
    #[serde(default)]
    tmdb_id: Option<i64>,
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    certification: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    ratings: Option<Rating>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    quality_profile_id: i64,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    tags: Vec<i64>,
    #[serde(default)]
    seasons: Vec<ExportSeason>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportSeason {
    #[serde(default)]
    season_number: i64,
    #[serde(default)]
    monitored: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportEpisode {
    #[serde(default)]
    season_number: i64,
    #[serde(default)]
    episode_number: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    air_date_utc: Option<String>,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    episode_file_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportEpisodeFile {
    id: i64,
    #[serde(default)]
    relative_path: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    quality: Option<ExportQuality>,
}

#[derive(Deserialize)]
struct ExportQuality {
    #[serde(default)]
    quality: Option<QualityName>,
}

#[derive(Deserialize)]
struct QualityName {
    #[serde(default)]
    name: String,
}

/// A series' seasons, each with its episodes and their files, in order.
/// Specials (season 0) are left out.
fn exported_seasons(
    dto: &ExportSeries,
    episodes: Vec<ExportEpisode>,
    files: &[ExportEpisodeFile],
) -> Vec<palantarr_sdk::ExportedPart> {
    let mut seasons: BTreeMap<u32, palantarr_sdk::ExportedPart> = BTreeMap::new();
    let season = |n: u32, monitored: bool| palantarr_sdk::ExportedPart {
        kind: Some("season".into()),
        number: Some(n),
        monitored,
        ..Default::default()
    };
    for s in dto.seasons.iter().filter(|s| s.season_number > 0) {
        seasons.insert(s.season_number as u32, season(s.season_number as u32, s.monitored));
    }
    for ep in episodes.into_iter().filter(|e| e.season_number > 0 && e.episode_number > 0) {
        let n = ep.season_number as u32;
        let file = files.iter().find(|f| ep.episode_file_id > 0 && f.id == ep.episode_file_id).and_then(|f| {
            Some(palantarr_sdk::ExportedFile {
                path: f.relative_path.clone().or_else(|| f.path.clone())?.replace('\\', "/"),
                size_bytes: Some(f.size).filter(|s| *s > 0),
                quality: f
                    .quality
                    .as_ref()
                    .and_then(|q| q.quality.as_ref())
                    .map(|q| q.name.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                ..Default::default()
            })
        });
        seasons.entry(n).or_insert_with(|| season(n, dto.monitored)).parts.push(palantarr_sdk::ExportedPart {
            kind: Some("episode".into()),
            number: Some(ep.episode_number as u32),
            title: ep.title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()),
            monitored: ep.monitored,
            released: day(ep.air_date.as_deref()).or_else(|| day(ep.air_date_utc.as_deref())),
            file,
            parts: vec![],
        });
    }
    for s in seasons.values_mut() {
        s.parts.sort_by_key(|e| e.number);
    }
    seasons.into_values().collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use palantarr_arr_client::integration::Managed;
    use palantarr_arr_client::testing::answering;
    use palantarr_sdk::integration::Brokered;

    #[tokio::test]
    async fn its_series_export_with_their_seasons_and_episodes() {
        let url = answering(vec![
            ("/api/v3/series", json!([
                { "id": 7, "tvdbId": 81189, "tmdbId": 1396, "imdbId": "tt0903747", "title": "Breaking Bad",
                  "year": 2008, "status": "ended", "network": "AMC", "certification": "TV-MA",
                  "genres": ["Drama"], "ratings": { "value": 9.46 }, "monitored": true, "qualityProfileId": 3,
                  "path": "/tv/Breaking Bad", "tags": [1],
                  "images": [{ "coverType": "poster", "remoteUrl": "https://img.example/bb.jpg" }],
                  "seasons": [{ "seasonNumber": 0, "monitored": false }, { "seasonNumber": 1, "monitored": true }] }
            ])),
            ("/api/v3/qualityprofile", json!([{ "id": 3, "name": "HD-1080p" }])),
            ("/api/v3/tag", json!([{ "id": 1, "label": "favorites" }])),
            ("/api/v3/episodefile", json!([
                { "id": 40, "relativePath": "Season 01\\S01E01.mkv", "size": 700, "quality": { "quality": { "name": "WEBDL-1080p" } } }
            ])),
            ("/api/v3/episode", json!([
                { "seasonNumber": 1, "episodeNumber": 2, "title": "Cat's in the Bag", "airDate": "2008-01-27",
                  "monitored": true, "hasFile": false, "episodeFileId": 0 },
                { "seasonNumber": 1, "episodeNumber": 1, "title": "Pilot", "airDate": "2008-01-20",
                  "monitored": true, "hasFile": true, "episodeFileId": 40 },
                { "seasonNumber": 0, "episodeNumber": 1, "title": "A special", "monitored": false }
            ])),
        ])
        .await;
        let cfg = crate::tests::config(&url);
        let out = Managed(Sonarr::default())
            .capability(&cfg, "catalogue.export", json!({ "media_type": "series" }))
            .await
            .unwrap();
        let export: palantarr_sdk::CatalogueExport = serde_json::from_value(out).unwrap();
        let show = &export.titles[0];
        assert_eq!(
            (show.title.as_str(), show.year, show.status.as_deref()),
            ("Breaking Bad", Some(2008), Some("ended"))
        );
        assert_eq!(show.external_ids.get("tvdb").map(String::as_str), Some("81189"));
        assert_eq!(show.external_ids.get("tmdb").map(String::as_str), Some("1396"));
        assert_eq!((show.profile.as_deref(), show.tags.as_slice()), (Some("HD-1080p"), &["favorites".to_owned()][..]));
        assert_eq!((show.folder.as_deref(), show.rating), (Some("/tv/Breaking Bad"), Some(9.5)));
        assert_eq!(show.fields.get("network"), Some(&json!("AMC")));
        assert_eq!(show.fields.get("certification"), Some(&json!("TV-MA")));
        // Seasons from one, specials left out; their episodes in order, each with its file.
        assert_eq!(show.parts.len(), 1);
        let season = &show.parts[0];
        assert_eq!((season.kind.as_deref(), season.number, season.monitored), (Some("season"), Some(1), true));
        let numbers: Vec<Option<u32>> = season.parts.iter().map(|e| e.number).collect();
        assert_eq!(numbers, [Some(1), Some(2)]);
        let pilot = &season.parts[0];
        assert_eq!((pilot.title.as_deref(), pilot.released.as_deref()), (Some("Pilot"), Some("2008-01-20")));
        let file = pilot.file.as_ref().unwrap();
        assert_eq!(
            (file.path.as_str(), file.quality.as_deref(), file.size_bytes),
            ("Season 01/S01E01.mkv", Some("WEBDL-1080p"), Some(700))
        );
        assert!(season.parts[1].file.is_none());
        let other = Managed(Sonarr::default())
            .capability(&cfg, "catalogue.export", json!({ "media_type": "film" }))
            .await
            .unwrap();
        assert_eq!(other, json!({ "titles": [] }));
    }
}
