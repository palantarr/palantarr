//! Comics' stored record: a comic book file, as the store keeps it, the
//! library shows it and its profile grades it.

use chrono::{DateTime, Utc};
use palantarr_manager::Described;
use palantarr_sdk::{ContentRating, Item, Release};
use palantarr_titles::comic;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::scan::Issue;
use crate::{Comics, MEDIA_TYPE};

/// A comic book kept (`comics` collection): one file, an issue of a series
/// (or a collected volume, or a one-shot).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ComicRecord {
    pub id: String,
    /// What it is; its title is its series' and number ([`title_of`]).
    #[serde(flatten)]
    pub about: Described,
    pub series: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// Its issue's number, as a name writes it (`13`, `1.5`); none for a
    /// collected volume or a one-shot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// How many pages its file holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    /// Whom its file's ComicInfo says it's for, in its words; empty where
    /// it doesn't say, none until its file is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_rating: Option<String>,
    /// The ids requests asked for it by (a catalogue's), besides its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked_as: Vec<String>,
    /// One of `"owned"`, `"wanted"`, `"downloading"`, `"cutoff_unmet"`,
    /// `"missing"`.
    pub status: String,
    #[serde(default)]
    pub monitored: bool,
    /// Its quality profile's id, as the quality plugin names it; empty
    /// until it's asked, the media type's default.
    #[serde(default)]
    pub quality_profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc32: Option<String>,
    /// Its file's SHA-1: the same file, moved, is the same comic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    /// What tells its file's bytes from another's without reading them all
    /// ([`palantarr_manager::file_tags::FileRecord::content`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Relative path inside `libraryRoot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// When its file was last changed, as it was hashed: while the file
    /// keeps this and its size, its hash stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_modified: Option<DateTime<Utc>>,
    /// Its file, gone from the library: where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<palantarr_manager::Missing>,
    /// What it's being fetched from, and never will be again.
    #[serde(flatten)]
    pub grabs: palantarr_manager::Grabs,
    pub updated_at: String,
}

palantarr_manager::of_bytes!(ComicRecord);
palantarr_manager::graded_record!(ComicRecord {
    collection: "comics",
    media_type: MEDIA_TYPE,
    words: ["title", "series", "publisher"],
    item: ComicRecord::item,
    refuses: ComicRecord::refuses,
    imports: "comics" as Comics, by crate::import::import_id, from crate::import::record,
});

impl ComicRecord {
    /// What names it as a file is identified: its series, as identify
    /// names a comic, its year and ids.
    pub(crate) fn named(&self) -> palantarr_manager::Named {
        palantarr_manager::Named { title: self.series.clone(), ..self.about.named() }
    }

    /// As the library shows it.
    fn item(&self) -> Item {
        let mut item = self.about.item(&self.id, MEDIA_TYPE);
        let fields = &mut item.fields;
        fields.insert("collection".into(), json!([self.series]));
        fields.insert("status".into(), json!(self.status));
        fields.insert("monitored".into(), palantarr_sdk::monitored_field(self.monitored));
        if let Some(v) = self.volume {
            fields.insert("volume".into(), json!(v));
        }
        if let Some(n) = &self.number {
            fields.insert("number".into(), json!(n));
        }
        if let Some(p) = &self.publisher {
            fields.insert("publisher".into(), json!([p]));
        }
        if let Some(p) = self.pages {
            fields.insert("pages".into(), json!(p));
        }
        palantarr_manager::with_file(
            &mut item,
            self.file_path.as_deref(),
            self.size_bytes,
            self.grabs.imported.as_ref(),
        );
        let said: Vec<String> = self.publisher.iter().cloned().chain(self.about.year.map(|y| y.to_string())).collect();
        item.subtitle = Some(said.join(" · ")).filter(|s| !s.is_empty());
        item.available = self.is_owned();
        // Its file's own, before its catalogue's; one of no age (`Rating
        // Pending`) is no rating.
        let min_age = self.age_rating.as_deref().and_then(palantarr_ratings::min_age);
        let files = min_age.and_then(|age| ContentRating::of(self.age_rating.clone(), Some(age)));
        item.content_rating = files.or(item.content_rating);
        item
    }

    /// With what its file's archive ([`crate::identify::archives`]) says
    /// beyond its name: its pages, publisher and age rating. One that can't
    /// be read says nothing.
    pub(crate) fn with_archive(mut self, archive: Option<&palantarr_probe::Archive>) -> Self {
        let Some(a) = archive else { return self };
        let said = a.comic_info.as_ref();
        self.pages = Some(crate::identify::pages(a));
        self.publisher = said.and_then(|i| i.publisher.clone()).or(self.publisher);
        self.age_rating = Some(said.and_then(|i| i.age_rating.clone()).unwrap_or_default());
        self
    }

    /// Why `release` isn't this comic, if it isn't: its series and issue.
    fn refuses(&self, release: &Release) -> Option<String> {
        (!names_comic(&release.title)(self)).then(|| "not this comic".to_owned())
    }

    /// Whether this is `series`' issue `number` (of `volume`, where both
    /// say).
    pub fn is_issue(&self, series: &str, volume: Option<u32>, number: Option<&str>) -> bool {
        let volume_ok = !matches!((self.volume, volume), (Some(a), Some(b)) if a != b);
        volume_ok && self.number.as_deref() == number && palantarr_titles::same_title(&self.series, series)
    }

    /// Whether this is `issue`, whatever its year: no id both carry saying
    /// otherwise.
    pub(crate) fn is(&self, issue: &Issue) -> bool {
        self.is_issue(&issue.series, issue.volume, issue.number.as_deref())
            && palantarr_titles::ids::agree(&self.about.external_ids, &issue.external_ids) != Some(false)
    }
}

/// The one of `kept` that's `issue`: by an id both carry, else its series
/// and number ([`ComicRecord::is_issue`]) and, where both say one, its
/// year; of several, the one of that year.
pub(crate) fn issue_among<'a>(kept: &'a [ComicRecord], issue: &Issue) -> Option<&'a ComicRecord> {
    let mut is = kept.iter().filter(|c| c.is(issue) && issue.agrees(c));
    let first = is.next()?;
    let of_year = |c: &&ComicRecord| issue.year.is_some() && c.about.year == issue.year;
    Some(std::iter::once(first).chain(is).find(of_year).unwrap_or(first))
}

/// The one of `kept` that's `issue` but for its year: it may be that one,
/// or another series' of its name. None when one is it ([`issue_among`]).
pub(crate) fn issue_of_another_year<'a>(kept: &'a [ComicRecord], issue: &Issue) -> Option<&'a ComicRecord> {
    let another = || kept.iter().find(|c| c.is(issue) && !issue.agrees(c));
    issue_among(kept, issue).is_none().then(another).flatten()
}

/// A comic's title: its series, and its volume and number where it has
/// them (`Saga #13`, `Saga v2 #13`, `Saga v1`).
pub fn title_of(series: &str, volume: Option<u32>, number: Option<&str>) -> String {
    let volume = volume.map(|v| format!(" v{v}")).unwrap_or_default();
    let number = number.map(|n| format!(" #{n}")).unwrap_or_default();
    format!("{series}{volume}{number}")
}

/// A comic's id, the same whichever way it comes in: its series, volume,
/// number and year (`saga-v2-13-2019`).
pub fn comic_id(series: &str, volume: Option<u32>, number: Option<&str>, year: Option<i32>) -> String {
    let mut parts = vec![palantarr_manager::slug(series, 40, "comic")];
    parts.extend(volume.map(|v| format!("v{v}")));
    parts.extend(number.map(|n| palantarr_manager::slug(n, 8, "0")));
    parts.extend(year.map(|y| y.to_string()));
    parts.join("-")
}

/// Whether a release or download `name` is comic `c`: its series and
/// issue, and for one without a number, its year where both say.
pub(crate) fn names_comic(name: &str) -> impl Fn(&ComicRecord) -> bool + use<> {
    let p = comic::parse(name);
    move |c| {
        let year_ok = c.number.is_some() || !matches!((c.about.year, p.year), (Some(a), Some(b)) if a != b);
        year_ok && c.is_issue(&p.series, p.volume, p.number.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_comics_of_one_name_the_year_said_picks() {
        let of = |year: i32| ComicRecord {
            id: year.to_string(),
            series: "Kestrel".into(),
            number: Some("1".into()),
            about: Described { year: Some(year), ..Default::default() },
            ..Default::default()
        };
        let kept = [of(1998), of(2011)];
        let issue = |year| Issue { series: "Kestrel".into(), number: Some("1".into()), year, ..Default::default() };
        let among = |year| issue_among(&kept, &issue(year)).map(|c| c.id.as_str());
        assert_eq!(among(Some(2011)), Some("2011"));
        assert_eq!(among(Some(1998)), Some("1998"));
        assert_eq!(among(None), Some("1998"));
        assert_eq!(among(Some(2012)), None);
        let another = |year| issue_of_another_year(&kept, &issue(year)).map(|c| c.id.as_str());
        assert_eq!((another(Some(2012)), another(Some(2011)), another(None)), (Some("1998"), None, None));
    }

    #[test]
    fn a_comics_title_and_id_name_its_series_volume_and_number() {
        assert_eq!(title_of("Saga", None, Some("13")), "Saga #13");
        assert_eq!(title_of("Saga", Some(2), Some("13")), "Saga v2 #13");
        assert_eq!(title_of("Saga", Some(1), None), "Saga v1");
        assert_eq!(comic_id("Saga", Some(2), Some("1.5"), Some(2019)), "saga-v2-1-5-2019");
        assert_eq!(comic_id("Little Nemo", None, None, None), "little-nemo");
    }

    #[test]
    fn a_comics_series_and_publisher_are_its_tags() {
        let c = ComicRecord {
            series: "Lanterns".into(),
            number: Some("2".into()),
            publisher: Some("Hollow Press".into()),
            ..Default::default()
        };
        let f = c.item().fields;
        assert_eq!((&f["collection"], &f["publisher"]), (&json!(["Lanterns"]), &json!(["Hollow Press"])));
        let declared = crate::Comics::manifest_for().media_types.remove(0).fields;
        assert!(f.keys().all(|k| declared.iter().any(|d| d.id == *k)), "{f:?}");
        for tag in [palantarr_sdk::Field::collection(), palantarr_sdk::Field::publisher()] {
            assert!(declared.contains(&tag), "{tag:?}");
        }
    }

    #[test]
    fn a_release_is_the_comic_by_its_series_and_issue() {
        let c = ComicRecord { series: "Saga".into(), number: Some("13".into()), ..Default::default() };
        assert!(names_comic("Saga 013 (2013) (Digital) (Zone-Empire).cbz")(&c));
        assert!(!names_comic("Saga 014 (2013) (Digital)")(&c));
        assert!(!names_comic("Paper Girls 013 (2016)")(&c));
        let one_shot = ComicRecord {
            series: "Little Nemo".into(),
            about: Described { year: Some(1905), ..Default::default() },
            ..Default::default()
        };
        assert!(names_comic("Little Nemo (1905)")(&one_shot));
        assert!(!names_comic("Little Nemo (2014)")(&one_shot));
    }
}
