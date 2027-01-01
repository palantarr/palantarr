//! What an item and a dataset row show of a title, alike across the *arrs.

use std::collections::BTreeMap;

use palantarr_sdk::{Field, FieldKind, variant};
use serde_json::{Value, json};

/// The fields an *arr's item declares: those [`item_fields`] puts, then
/// `own`, then its variant.
pub fn declared_fields(own: impl IntoIterator<Item = Field>) -> Vec<Field> {
    [Field::year(), Field::genre(), Field::rating()].into_iter().chain(own).chain([variant::field()]).collect()
}

/// An item's fields as an *arr knows them: its `year` (a positive one),
/// `genre` (if any), `rating` (as [`put_year_and_rating`] puts it), and
/// each of `texts` that's set.
pub fn item_fields(
    year: Option<i32>,
    genres: &[String],
    rating: Option<f64>,
    texts: &[(&str, &Option<String>)],
) -> BTreeMap<String, Value> {
    let mut fields = BTreeMap::new();
    put_year_and_rating(&mut fields, year.filter(|y| *y > 0), rating);
    if !genres.is_empty() {
        fields.insert("genre".into(), json!(genres));
    }
    for (k, v) in texts {
        if let Some(v) = v.as_ref().filter(|v| !v.is_empty()) {
            fields.insert((*k).to_owned(), json!(v));
        }
    }
    fields
}

/// Each of `tags` that names one (not blank) as its prefix's one tag
/// (`studio: ["Image Ten"]`), into an item's `fields`.
pub fn put_tags(fields: &mut BTreeMap<String, Value>, tags: &[(&str, Option<&str>)]) {
    for (prefix, name) in tags {
        if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) {
            fields.insert((*prefix).to_owned(), json!([name]));
        }
    }
}

/// The columns an *arr's dataset starts with: its title (as `title` calls
/// it), whether it's on disk, and its size on disk.
pub fn dataset_fields(title: &str) -> [Field; 3] {
    [Field::new("title", title, FieldKind::Text), Field::new("available", "On disk", FieldKind::Enum), Field::size()]
}

/// A dataset row's first columns (see [`dataset_fields`]): a size the
/// *arr says is negative is none.
pub fn dataset_row(title: &str, available: bool, size_on_disk: i64) -> BTreeMap<String, Value> {
    BTreeMap::from([
        ("title".into(), json!(title)),
        ("available".into(), json!(if available { "yes" } else { "no" })),
        ("size_bytes".into(), json!(size_on_disk.max(0))),
    ])
}

/// A dataset row's `year`, if it has one, and `rating` (to a decimal
/// place), if it's rated.
pub fn put_year_and_rating(row: &mut BTreeMap<String, Value>, year: Option<i32>, rating: Option<f64>) {
    if let Some(y) = year {
        row.insert("year".into(), y.into());
    }
    if let Some(r) = rating.filter(|r| *r > 0.0) {
        row.insert("rating".into(), palantarr_sdk::rounded(r, 1).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_declares_the_shared_fields_its_own_and_its_variant() {
        let ids: Vec<String> = declared_fields([Field::status()]).into_iter().map(|f| f.id).collect();
        assert_eq!(ids, ["year", "genre", "rating", "status", variant::FIELD]);
    }

    #[test]
    fn an_items_fields_are_those_it_has() {
        let none = item_fields(Some(0), &[], Some(0.0), &[("status", &None), ("studio", &Some(String::new()))]);
        assert!(none.is_empty());
        let genres = ["Drama".to_owned()];
        let all = item_fields(Some(1999), &genres, Some(8.25), &[("status", &Some("ended".into()))]);
        assert_eq!(
            all,
            BTreeMap::from([
                ("year".into(), json!(1999)),
                ("genre".into(), json!(["Drama"])),
                ("rating".into(), json!(8.3)),
                ("status".into(), json!("ended")),
            ])
        );
    }

    #[test]
    fn a_named_tag_is_its_prefixs_one_and_a_blank_one_none() {
        let mut fields = BTreeMap::new();
        put_tags(&mut fields, &[("studio", Some(" Image Ten ")), ("collection", Some(" ")), ("author", None)]);
        assert_eq!(fields, BTreeMap::from([("studio".into(), json!(["Image Ten"]))]));
    }

    #[test]
    fn a_row_starts_with_its_title_whether_its_on_disk_and_its_size_in_bytes() {
        let ids: Vec<String> = dataset_fields("Artist").into_iter().map(|f| f.id).collect();
        assert_eq!(ids, ["title", "available", "size_bytes"]);
        let row = dataset_row("Discovery", true, 1_073_741_824);
        assert_eq!(row.keys().collect::<Vec<_>>(), ["available", "size_bytes", "title"]);
        assert_eq!((row["available"].clone(), row["size_bytes"].clone()), (json!("yes"), json!(1_073_741_824u64)));
        let wanted = dataset_row("Wanted", false, -1);
        assert_eq!((wanted["available"].clone(), wanted["size_bytes"].clone()), (json!("no"), json!(0)));
    }

    #[test]
    fn a_rows_year_and_rating_are_put_when_it_has_them() {
        let mut row = BTreeMap::new();
        put_year_and_rating(&mut row, None, Some(0.0));
        assert!(row.is_empty());
        put_year_and_rating(&mut row, Some(1999), Some(8.25));
        assert_eq!((row["year"].clone(), row["rating"].clone()), (json!(1999), json!(8.3)));
    }
}
