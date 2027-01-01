//! The series dataset and the reports over it.

use palantarr_arr_client::prelude::*;
use palantarr_sdk::PluginReport;

use crate::{Config, Sonarr, upstream::Series};

#[async_trait]
impl Datasets for Sonarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "series" {
            return Err(PluginError::Unsupported);
        }
        let series: Vec<Series> = self.client(c).get_json("series", &[]).await?;
        let rows = series
            .iter()
            .map(|s| {
                let mut row = dataset_row(&s.title, s.available(), s.statistics.size_on_disk);
                row.extend(s.statistics.counts().fields());
                row.extend([
                    ("status".into(), json!(s.status.as_deref().unwrap_or("unknown"))),
                    ("network".into(), json!(s.network.as_deref().filter(|n| !n.is_empty()).unwrap_or("Unknown"))),
                    (
                        "certification".into(),
                        json!(s.certification.as_deref().filter(|c| !c.is_empty()).unwrap_or("Unrated")),
                    ),
                    ("genre".into(), json!(s.genres)),
                ]);
                put_year_and_rating(&mut row, s.year.filter(|y| *y > 0), s.ratings.as_ref().map(|r| r.value));
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

/// Reports over the series dataset.
pub(crate) fn reports() -> Vec<PluginReport> {
    vec![
        PluginReport {
            id: "sonarr-storage-by-network".into(),
            name: "TV storage by network".into(),
            description: Some("Total disk usage of Sonarr series grouped by network.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Size",
                    "source": "dataset:sonarr-integration:series",
                    "metric": { "kind": "sum", "field": "size_bytes" },
                    "group_by": "network",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "sonarr-missing-episodes".into(),
            name: "Missing episodes by series".into(),
            description: Some("Series with aired episodes not yet on disk in Sonarr.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Missing episodes",
                    "source": "dataset:sonarr-integration:series",
                    "metric": { "kind": "sum", "field": "missing_episodes" },
                    "group_by": "title",
                    "filters": [{ "field": "missing_episodes", "op": "gt", "value": "0" }]
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "sonarr-by-status".into(),
            name: "TV series by status".into(),
            description: Some("Continuing, ended and upcoming series in Sonarr.".into()),
            spec: json!({
                "render": "pie",
                "series": [{
                    "label": "Series",
                    "source": "dataset:sonarr-integration:series",
                    "metric": { "kind": "count" },
                    "group_by": "status",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use palantarr_arr_client::integration::Managed;

    #[tokio::test]
    async fn health_check_and_series_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            Answer::text(
                "application/json",
                if asked.is("GET", "/api/v3/health") {
                    r#"[]"#
                } else {
                    r#"[{"id":12,"tvdbId":81189,"title":"Breaking Bad","year":2008,"network":"AMC","status":"ended","statistics":{"seasonCount":5,"episodeFileCount":40,"episodeCount":62,"sizeOnDisk":21474836480}}]"#
                },
            )
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Managed(Sonarr::default());
        let cfg = crate::tests::config(&url);
        let h = plugin.client(&cfg).check_health().await;
        assert!(h.ok, "{h:?}");
        let ds = plugin.dataset(&cfg, "series").await.unwrap();
        assert_eq!(ds.rows.len(), 1);
        assert_eq!(ds.rows[0]["missing_episodes"], 22);
        assert_eq!((&ds.rows[0]["size_bytes"], &ds.rows[0]["available"]), (&json!(21474836480u64), &json!("yes")));
        assert!(matches!(plugin.dataset(&cfg, "other").await, Err(PluginError::Unsupported)));
    }
}
