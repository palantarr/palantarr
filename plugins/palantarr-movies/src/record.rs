//! Movies' stored record: a film, as the store keeps it, the library shows
//! it and its profile grades it.

use std::collections::BTreeMap;

use palantarr_manager::{Described, Extra, Grabs, releases};
use palantarr_sdk::{Item, Release};
use palantarr_titles::film::{self, ParsedFilm};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{MEDIA_TYPE, Movies};

/// Persisted movie record in the plugin store (`movies` collection).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MovieRecord {
    pub id: String,
    /// What it is.
    #[serde(flatten)]
    pub about: Described,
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
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The ids requests asked for it by (a catalogue's), besides its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked_as: Vec<String>,
    /// Relative path inside `libraryRoot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The languages of its file's subtitle tracks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtitles: Vec<String>,
    /// Its file's subtitle sidecars, relative inside `libraryRoot`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidecars: Vec<String>,
    /// Its trailers, featurettes and other extras, as the last scan found
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<Extra>,
    /// Its file, gone from the library: where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<palantarr_manager::Missing>,
    /// What it's being fetched from, and never will be again.
    #[serde(flatten)]
    pub grabs: Grabs,
    pub updated_at: String,
}

palantarr_manager::graded_record!(MovieRecord {
    collection: "movies",
    media_type: MEDIA_TYPE,
    words: ["title", "genres", "tags"],
    item: MovieRecord::item,
    refuses: MovieRecord::refuses,
    beside: MovieRecord::beside, respelled by MovieRecord::respell,
    imports: "films" as Movies, by crate::import::import_id, from crate::import::record,
});

impl MovieRecord {
    /// As the library shows it.
    fn item(&self) -> Item {
        let mut item = self.about.item(&self.id, MEDIA_TYPE);
        let fields = &mut item.fields;
        fields.insert("status".into(), Value::String(self.status.clone()));
        fields.insert("monitored".into(), palantarr_sdk::monitored_field(self.monitored));
        fields.insert("quality_profile".into(), Value::String(self.quality_profile.clone()));
        if let Some(q) = &self.quality {
            fields.insert("quality".into(), Value::String(q.clone()));
        }
        if let Some(r) = &self.resolution {
            fields.insert("resolution".into(), Value::String(r.clone()));
        }
        if !self.tags.is_empty() {
            fields.insert("tag".into(), json!(self.tags));
        }
        if let Some(ed) = &self.edition {
            fields.insert("edition".into(), Value::String(ed.clone()));
        }
        palantarr_manager::with_file(
            &mut item,
            self.file_path.as_deref(),
            self.size_bytes,
            self.grabs.imported.as_ref(),
        );
        palantarr_manager::with_subtitles(&mut item, &self.subtitles, &self.sidecars);
        item.files = palantarr_manager::with_extras(item.files, &self.extras);
        item.subtitle = match (self.about.year, self.quality.as_deref()) {
            (Some(y), Some(q)) if q != "Unknown" => Some(format!("{y} · {q}")),
            (Some(y), _) => Some(y.to_string()),
            (None, Some(q)) if q != "Unknown" => Some(q.to_owned()),
            _ => None,
        };
        item.available = self.is_owned();
        palantarr_manager::assets::with_discs(item)
    }

    /// Its extras' files.
    fn beside(&self) -> Vec<String> {
        self.extras.iter().map(|e| e.path.clone()).collect()
    }

    /// Its extra at `from` is called `to` now.
    fn respell(&mut self, from: &str, to: &str) {
        for e in self.extras.iter_mut().filter(|e| e.path == from) {
            e.path = to.to_owned();
        }
    }

    /// Whether a scan made it, of a file it found, and nobody has had a hand
    /// in it since: asked for it, monitors it, tagged it, or filed it.
    pub(crate) fn is_a_scans(&self) -> bool {
        !self.monitored && self.asked_as.is_empty() && self.tags.is_empty() && self.grabs == Grabs::default()
    }

    /// Why `release` isn't this film, if it isn't: by the indexer's ids,
    /// else its name's ([`releases::by_ids`]), else its name.
    fn refuses(&self, release: &Release) -> Option<String> {
        let parsed = film::parse(&release.title);
        let ours = releases::by_ids(&self.about.external_ids, release, &parsed.external_ids)
            .unwrap_or_else(|| named_as(self, &parsed));
        (!ours).then(|| "not this film".to_owned())
    }
}

/// A film's id: by its TMDB id, else its IMDb id, else its title and year
/// ([`palantarr_manager::title_id`]).
pub fn film_id(ids: &BTreeMap<String, String>, title: &str, year: Option<i32>) -> String {
    palantarr_manager::title_id(
        ids,
        &[(palantarr_titles::scheme::TMDB, "tmdb-"), (palantarr_titles::scheme::IMDB, "")],
        title,
        year,
        "movie",
    )
}

/// Whether a release (or file) is `rec`'s film: by an ID both carry, else
/// the same title and, where both give one, the same year.
pub(crate) fn matches_movie_record(rec: &MovieRecord, parsed: &ParsedFilm) -> bool {
    palantarr_titles::ids::agree(&rec.about.external_ids, &parsed.external_ids).unwrap_or_else(|| named_as(rec, parsed))
}

/// Whether `parsed` names `rec`'s film: the same title as one of its
/// names and, where both give one, the same year.
fn named_as(rec: &MovieRecord, parsed: &ParsedFilm) -> bool {
    let year_ok = rec.about.year.is_none() || parsed.year.is_none() || rec.about.year == parsed.year;
    year_ok && rec.about.names().any(|name| palantarr_titles::same_title(name, &parsed.title))
}
