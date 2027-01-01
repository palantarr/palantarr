//! The movies dataset.

use palantarr_arr_client::prelude::*;

use crate::{Config, Radarr, upstream::Movie};

#[async_trait]
impl Datasets for Radarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "movies" {
            return Err(PluginError::Unsupported);
        }
        let movies: Vec<Movie> = self.client(c).get_json("movie", &[]).await?;
        let rows = movies
            .iter()
            .map(|m| {
                let mut row = dataset_row(&m.title, m.has_file, m.size_on_disk);
                row.extend([
                    ("runtime".into(), json!(m.runtime)),
                    ("status".into(), json!(m.status.as_deref().unwrap_or("unknown"))),
                    ("studio".into(), json!(m.studio.as_deref().unwrap_or(""))),
                    (
                        "certification".into(),
                        json!(m.certification.as_deref().filter(|s| !s.is_empty()).unwrap_or("Unrated")),
                    ),
                    ("genre".into(), json!(m.genres)),
                ]);
                let rating = m.ratings.tmdb.as_ref().or(m.ratings.imdb.as_ref()).map(|r| r.value);
                put_year_and_rating(&mut row, m.year.filter(|y| *y > 0), rating);
                c.variant.put(&mut row);
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::tests::config;
    use palantarr_arr_client::integration::Managed;

    #[tokio::test]
    async fn health_check_and_movies_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            Answer::text(
                "application/json",
                if asked.is("GET", "/api/v3/health") {
                    r#"[{"type":"warning","message":"No download client enabled"}]"#
                } else {
                    r#"[{"id":1,"tmdbId":603,"title":"The Matrix","year":1999,"hasFile":true,"sizeOnDisk":10737418240,"runtime":136,"certification":"R"}]"#
                },
            )
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Managed(Radarr::default());
        let cfg = config(&url);
        let h = plugin.client(&cfg).check_health().await;
        assert!(!h.ok && h.message.contains("No download client enabled"), "{h:?}");
        let ds = plugin.dataset(&cfg, "movies").await.unwrap();
        assert_eq!(ds.rows.len(), 1);
        assert_eq!((&ds.rows[0]["size_bytes"], &ds.rows[0]["available"]), (&json!(10737418240u64), &json!("yes")));
        assert_eq!(ds.rows[0]["certification"], "R");
        assert!(matches!(plugin.dataset(&cfg, "other").await, Err(PluginError::Unsupported)));
    }
}
