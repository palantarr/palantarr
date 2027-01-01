//! The books dataset.

use chrono::Datelike;
use palantarr_arr_client::prelude::*;
use palantarr_sdk::Dataset;

use crate::{Config, Readarr, format::Format};

#[async_trait]
impl Datasets for Readarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "books" {
            return Err(PluginError::Unsupported);
        }
        let (books, authors) = self.books(c, None).await?;
        let rows = books
            .iter()
            .map(|b| {
                let format = b.format_in(c.held).map(Format::upstream).unwrap_or("unknown");
                let mut row = dataset_row(&b.title, b.available(), b.statistics.size_on_disk);
                row.extend([
                    ("author".into(), json!([b.author_name(&authors).unwrap_or("Unknown")])),
                    ("format".into(), json!(format)),
                    ("pages".into(), json!(b.page_count)),
                    ("runtime".into(), json!(b.duration_minutes)),
                    ("series".into(), json!(b.series_title.as_deref().unwrap_or(""))),
                ]);
                let year = b.release_date.map(|d| d.year()).filter(|y| *y > 1);
                put_year_and_rating(&mut row, year, b.ratings.as_ref().map(|r| r.value));
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

/// The books, for reports and exports.
pub(crate) fn books_dataset(name: &str) -> Dataset {
    Dataset {
        id: "books".into(),
        label: format!("{name} books"),
        description: Some(format!("Books in {name} with format, authors, disk size and availability.")),
        fields: [
            dataset_fields("Title").to_vec(),
            vec![
                Field::author(),
                Field::new("format", "Format", FieldKind::Enum),
                Field::year(),
                Field::pages(),
                Field::runtime(),
                Field::rating(),
                Field::new("series", "Series", FieldKind::Text),
            ],
        ]
        .concat(),
        ..Default::default()
    }
}
