//! TV's stored records: a series with its seasons and episodes, as the
//! store keeps them and the library shows them.

use std::collections::BTreeMap;

use chrono::{NaiveDate, Utc};
use palantarr_manager::{Described, Extra, Extras, Judge, OnHand, Says, Whose, picked_among};
use palantarr_ratings::min_age as certification_min_age;
use palantarr_sdk::{DocFilter, DocQuery, Item, ItemPart, RequestStatus, runtime::PluginError};
use palantarr_titles::episode::{ParsedSeriesFolder, episode_id, episode_item_part, season_item_part};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::MEDIA_TYPE;
use crate::assist;
use crate::matching::WantedTarget;

/// One tracked episode within a [`SeasonRecord`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeRecord {
    pub season_number: u32,
    pub episode_number: u32,
    /// Its number through the series, where its catalogue gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absolute: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Optional `YYYY-MM-DD` air date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air_date: Option<String>,
    #[serde(default)]
    pub monitored: bool,
    #[serde(default)]
    pub has_file: bool,
    /// Relative path inside `libraryRoot`, or within the series' folder for an imported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The release its file came from, when that's known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<palantarr_sdk::FileRelease>,
    /// The name its file had where it was imported from: a download stays
    /// there while it seeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_as: Option<String>,
    /// Its file was picked for it by a person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub picked: bool,
    /// Its thumb beside its file, relative to the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// Where its file was, gone from the library: not searched for until
    /// it's asked for again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_from: Option<String>,
}

impl EpisodeRecord {
    /// What its file is, as its profile is asked about it.
    pub fn on_hand(&self) -> OnHand {
        OnHand {
            quality: self.quality.clone(),
            release: self.release.as_ref().map(|r| r.name.clone()),
            picked: self.picked,
        }
    }

    /// Without a file, or the art beside it.
    pub(crate) fn unfiled(&mut self) {
        self.has_file = false;
        (self.file_path, self.size_bytes, self.quality) = (None, None, None);
        (self.release, self.art, self.picked) = (None, None, false);
    }
}

/// One season within a [`SeriesRecord`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonRecord {
    pub season_number: u32,
    #[serde(default)]
    pub monitored: bool,
    #[serde(default)]
    pub episodes: Vec<EpisodeRecord>,
    /// Its poster, relative to the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
}

impl SeasonRecord {
    pub fn episodes_have(&self) -> usize {
        self.episodes.iter().filter(|e| e.has_file).count()
    }

    pub fn episodes_total(&self) -> usize {
        self.episodes.len()
    }

    /// The monitored episodes on hand below `profile`'s cutoff, as the
    /// quality plugin judges what they have: the profile asked once for
    /// each thing on hand.
    pub async fn below_cutoff(
        &self,
        judge: &Judge,
        profile: Option<&str>,
    ) -> Result<BTreeMap<u32, OnHand>, PluginError> {
        let mut on_hand: BTreeMap<OnHand, Vec<u32>> = BTreeMap::new();
        for e in self.episodes.iter().filter(|e| e.monitored && e.has_file) {
            on_hand.entry(e.on_hand()).or_default().push(e.episode_number);
        }
        let mut below = BTreeMap::new();
        for (have, episodes) in on_hand {
            let judged = judge.score(profile, have.quality.as_deref(), have.release.as_deref(), vec![]).await?;
            if !judged.cutoff_met {
                below.extend(episodes.into_iter().map(|e| (e, have.clone())));
            }
        }
        Ok(below)
    }

    /// The monitored episodes not on hand that have aired by `today` (or
    /// whose day isn't known), but for those whose files are gone from the
    /// library.
    pub fn missing_monitored(&self, today: NaiveDate) -> Vec<u32> {
        self.missing(today).map(|e| e.episode_number).collect()
    }

    /// The days the monitored episodes not on hand aired, up to `today`,
    /// by their numbers.
    pub fn missing_air_dates(&self, today: NaiveDate) -> BTreeMap<u32, String> {
        self.missing(today).filter_map(|e| Some((e.episode_number, e.air_date.clone()?))).collect()
    }

    fn missing(&self, today: NaiveDate) -> impl Iterator<Item = &EpisodeRecord> {
        self.episodes.iter().filter(move |e| {
            e.monitored
                && !e.has_file
                && e.missing_from.is_none()
                && e.air_date
                    .as_deref()
                    .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                    .is_none_or(|d| d <= today)
        })
    }
}

/// Every episode of `seasons` by its absolute number, its season and
/// number: as its catalogue numbers them where it numbers any, else
/// counted through them in order ([`in_order`]).
pub fn by_absolute(seasons: &[SeasonRecord]) -> BTreeMap<u32, (u32, u32)> {
    let regular = seasons.iter().filter(|s| s.season_number > 0);
    let own: BTreeMap<u32, (u32, u32)> = regular
        .flat_map(|s| s.episodes.iter().filter_map(|e| Some((e.absolute?, (s.season_number, e.episode_number)))))
        .collect();
    if own.is_empty() { (1..).zip(in_order(seasons)).collect() } else { own }
}

/// Every episode of `seasons` in order, specials aside: its season and
/// number, the first counted 1.
fn in_order(seasons: &[SeasonRecord]) -> Vec<(u32, u32)> {
    let mut regular: Vec<_> = seasons.iter().filter(|s| s.season_number > 0).collect();
    regular.sort_by_key(|s| s.season_number);
    regular
        .into_iter()
        .flat_map(|s| {
            let mut numbers: Vec<u32> = s.episodes.iter().map(|e| e.episode_number).collect();
            numbers.sort_unstable();
            numbers.into_iter().map(|e| (s.season_number, e))
        })
        .collect()
}

/// Persisted TV series record in the plugin store (`series` collection).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeriesRecord {
    pub id: String,
    /// What it is.
    #[serde(flatten)]
    pub about: Described,
    /// The ids requests asked for it by (a catalogue's), besides its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked_as: Vec<String>,
    /// One of `"continuing"`, `"ended"`, `"upcoming"`, `"wanted"`, `"downloading"`.
    pub status: String,
    #[serde(default)]
    pub monitored: bool,
    /// Its quality profile's id, as the quality plugin names it; empty,
    /// the media type's default.
    #[serde(default)]
    pub quality_profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certification: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_path: Option<String>,
    #[serde(default)]
    pub seasons: Vec<SeasonRecord>,
    /// Its trailers, featurettes and other extras, as the last scan found
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<Extra>,
    #[serde(default)]
    pub downloading: bool,
    /// What it's being fetched from, and never will be again.
    #[serde(flatten)]
    pub grabs: palantarr_manager::Grabs,
    pub updated_at: String,
}

palantarr_manager::requestable_record!(SeriesRecord as "series");

impl palantarr_manager::Fetched for SeriesRecord {
    fn name(&self) -> &str {
        &self.about.title
    }
    fn grabs(&self) -> &palantarr_manager::Grabs {
        &self.grabs
    }
    fn grabs_mut(&mut self) -> &mut palantarr_manager::Grabs {
        &mut self.grabs
    }
    fn stopped(&mut self) {
        self.downloading = false;
        self.updated_at = Utc::now().to_rfc3339();
    }
    fn fetching(&mut self) {
        self.downloading = true;
        self.updated_at = Utc::now().to_rfc3339();
    }
    const MEDIA_TYPE: &'static str = MEDIA_TYPE;
    const CATEGORY: &'static str = <crate::Tv as palantarr_manager::Configured>::FOLDER;
}

impl palantarr_manager::Title for SeriesRecord {
    fn to_item(&self) -> Item {
        let mut item = self.about.item(&self.id, MEDIA_TYPE);
        let fields = &mut item.fields;
        fields.insert("status".into(), Value::String(self.effective_status().to_owned()));
        fields.insert("monitored".into(), palantarr_sdk::monitored_field(self.monitored));
        fields.insert("quality".into(), Value::String(self.quality_profile.clone()));
        fields.insert("episode_progress".into(), Value::String(self.progress_label()));
        fields.extend(self.counts().fields());
        if let Some(net) = &self.network {
            fields.insert("network".into(), Value::String(net.clone()));
        }
        let size = self.total_size_bytes();
        if size > 0 {
            fields.insert("size_bytes".into(), json!(size));
        }
        item.subtitle = match (self.about.year, self.network.as_deref()) {
            (Some(y), Some(net)) => Some(format!("{net} · {y}")),
            (Some(y), None) => Some(y.to_string()),
            (None, Some(net)) => Some(net.to_owned()),
            (None, None) => None,
        };
        let cert = self.certification.as_deref().filter(|c| !c.trim().is_empty());
        item.available = self.episodes_have() > 0;
        item.parts = self.parts();
        item.files = palantarr_manager::with_extras(self.files(), &self.extras);
        item.content_rating =
            palantarr_sdk::ContentRating::of(cert.map(str::to_owned), cert.and_then(certification_min_age))
                .or(item.content_rating);
        palantarr_manager::assets::with_discs(item)
    }

    fn external_ids(&self) -> &BTreeMap<String, String> {
        &self.about.external_ids
    }

    fn in_library(&self) -> bool {
        true
    }

    const WORDS: &'static [&'static str] = &["title", "network", "genres"];
}

impl SeriesRecord {
    /// With the art in its folder (under `library_root`), or none: its
    /// poster, each season's ([`season_art`]) and each episode's thumb
    /// beside its file; looked for on a blocking thread.
    pub(crate) async fn with_art(self, library_root: &str) -> Result<Self, palantarr_sdk::runtime::PluginError> {
        let root = library_root.to_owned();
        palantarr_manager::off_runtime(move || self.with_art_now(&root)).await
    }

    fn with_art_now(mut self, library_root: &str) -> Self {
        use palantarr_manager::art;
        let dir = self.folder_path.clone();
        self.about.art = dir.as_deref().and_then(|dir| art::in_folder(library_root, dir, crate::ART));
        for season in &mut self.seasons {
            season.art = dir.as_deref().and_then(|dir| season_art(library_root, dir, season));
            for e in &mut season.episodes {
                let file = e.file_path.as_deref().filter(|_| e.has_file);
                e.art = file.and_then(|file| art::beside(library_root, file, &crate::EPISODE_ART));
            }
        }
        self
    }

    /// Those monitored.
    pub fn monitored() -> DocQuery {
        DocQuery::default().and(DocFilter::eq("monitored", true))
    }

    /// Its quality profile's id; none, the media type's default.
    pub fn profile_named(&self) -> Option<&str> {
        Some(self.quality_profile.as_str()).filter(|p| !p.trim().is_empty())
    }

    pub fn episodes_have(&self) -> usize {
        self.seasons.iter().map(SeasonRecord::episodes_have).sum()
    }

    /// Its seasons and episodes, counted: those missing are those
    /// monitored and not on disk.
    pub fn counts(&self) -> palantarr_titles::episode::Counts {
        palantarr_titles::episode::Counts {
            seasons: self.seasons.len() as u64,
            have: self.episodes_have() as u64,
            total: self.episodes_total() as u64,
            missing: self.missing_episodes() as u64,
        }
    }

    /// Season `season`'s episodes by their absolute numbers ([`by_absolute`]).
    pub fn absolute(&self, season: u32) -> BTreeMap<u32, u32> {
        by_absolute(&self.seasons).into_iter().filter(|(_, (s, _))| *s == season).map(|(n, (_, e))| (n, e)).collect()
    }

    /// What's wanted of `season`, searched for as `season` of it: its
    /// monitored episodes not on hand that have aired by `today`, and
    /// `upgrades`, those on hand below the cutoff. None when a season of
    /// known episodes wants none.
    pub fn wanted(
        &self,
        season: &SeasonRecord,
        upgrades: BTreeMap<u32, OnHand>,
        today: NaiveDate,
    ) -> Option<WantedTarget> {
        let mut missing_episodes = season.missing_monitored(today);
        missing_episodes.extend(upgrades.keys());
        let missing_air_dates = season.missing_air_dates(today);
        if !season.episodes.is_empty() && missing_episodes.is_empty() && missing_air_dates.is_empty() {
            return None;
        }
        Some(WantedTarget { missing_episodes, missing_air_dates, upgrades, ..self.target(season.season_number) })
    }

    /// Season `season` of it, as releases are matched against it, nothing
    /// in particular wanted.
    pub fn target(&self, season: u32) -> WantedTarget {
        WantedTarget {
            series_title: self.about.title.clone(),
            aliases: self.about.aliases.iter().map(|a| a.title.clone()).collect(),
            year: self.about.year,
            season,
            external_ids: self.about.external_ids.clone(),
            absolute: self.absolute(season),
            ..Default::default()
        }
    }

    pub fn episodes_total(&self) -> usize {
        self.seasons.iter().map(SeasonRecord::episodes_total).sum()
    }

    /// Each episode, with its season's number and its own.
    pub fn episodes(&self) -> impl Iterator<Item = (u32, u32, &EpisodeRecord)> {
        self.seasons.iter().flat_map(|s| s.episodes.iter().map(move |e| (s.season_number, e.episode_number, e)))
    }

    /// The season, number and file of each episode on hand.
    pub fn episode_files(&self) -> impl Iterator<Item = (u32, u32, &str)> {
        self.episodes().filter_map(|(season, number, e)| Some((season, number, e.file_path.as_deref()?)))
    }

    /// Episode `number` of `season`, if it's known.
    pub fn episode(&self, season: u32, number: u32) -> Option<&EpisodeRecord> {
        self.episodes().find(|(s, n, _)| (*s, *n) == (season, number)).map(|(_, _, e)| e)
    }

    /// The episode known to have aired on `day`, and its season's number.
    pub fn aired_on(&self, day: &str) -> Option<(u32, &EpisodeRecord)> {
        self.episodes().find(|(_, _, e)| e.air_date.as_deref() == Some(day)).map(|(s, _, e)| (s, e))
    }

    /// Whether an episode's file is `path`.
    pub fn has_file_at(&self, path: &str) -> bool {
        self.episode_files().any(|(_, _, file)| file == path)
    }

    /// Without a file ([`EpisodeRecord::unfiled`]), each episode kept at
    /// `path` but the `episodes` of `season`: which they were.
    pub(crate) fn lose_file(&mut self, path: &str, (season, episodes): (u32, &[u32])) -> Vec<(u32, u32)> {
        let mut lost = vec![];
        for s in &mut self.seasons {
            let its = |e: &EpisodeRecord| s.season_number == season && episodes.contains(&e.episode_number);
            for e in s.episodes.iter_mut().filter(|e| e.file_path.as_deref() == Some(path) && !its(e)) {
                e.unfiled();
                lost.push((s.season_number, e.episode_number));
            }
        }
        lost
    }

    /// Without each of `extras` a former scan took for an episode of it: one
    /// no catalogue knows goes, another is missing, and isn't searched for
    /// until it's asked for.
    pub(crate) fn lose_extras(&mut self, extras: &Extras) {
        let was = |e: &EpisodeRecord| e.file_path.clone().filter(|f| extras.has(f));
        self.seasons.retain_mut(|season| {
            let (monitored, had) = (season.monitored, season.episodes.len());
            season.episodes.retain(|e| {
                was(e).is_none() || e.air_date.is_some() || e.absolute.is_some() || e.monitored != monitored
            });
            for e in &mut season.episodes {
                if let Some(file) = was(e) {
                    e.unfiled();
                    e.missing_from = Some(file);
                }
            }
            had == 0 || !season.episodes.is_empty()
        });
    }

    /// Asked for again: the episodes of `season` (every one, for none; its
    /// `episode` alone, if any) whose files are gone are searched for.
    /// Whether there were any.
    pub(crate) fn want_again(&mut self, season: Option<u32>, episode: Option<u32>) -> bool {
        let seasons = self.seasons.iter_mut().filter(|s| season.is_none_or(|n| s.season_number == n));
        let episodes = seasons.flat_map(|s| &mut s.episodes);
        let mut any = false;
        for e in episodes.filter(|e| episode.is_none_or(|n| e.episode_number == n)) {
            any |= e.missing_from.take().is_some();
        }
        any
    }

    pub fn missing_episodes(&self) -> usize {
        self.seasons.iter().flat_map(|s| &s.episodes).filter(|e| e.monitored && !e.has_file).count()
    }

    pub fn total_size_bytes(&self) -> u64 {
        self.seasons.iter().flat_map(|s| &s.episodes).filter_map(|e| e.size_bytes).sum()
    }

    pub fn progress_label(&self) -> String {
        let have = self.episodes_have();
        let total = self.episodes_total();
        if total == 0 {
            return "0/0".into();
        }
        let pct = ((have as f64 / total as f64) * 100.0).round() as u32;
        format!("{have}/{total} ({pct}%)")
    }

    pub fn effective_status(&self) -> &str {
        if self.downloading {
            "downloading"
        } else if self.episodes_have() == 0 && self.monitored && self.status == "wanted" {
            "wanted"
        } else if self.status.is_empty() {
            "continuing"
        } else {
            &self.status
        }
    }

    /// Where a request for its `parts` (a season, or an episode of one;
    /// none, all of it) stands, and how much of that is on disk, of 100.
    pub fn standing(&self, parts: &[(u32, Option<u32>)]) -> (RequestStatus, Option<f32>) {
        let asked = |season: u32, episode: u32| {
            parts.is_empty() || parts.iter().any(|(s, e)| *s == season && e.is_none_or(|e| e == episode))
        };
        let files = self.episodes().filter(|(s, n, _)| asked(*s, *n)).map(|(_, _, e)| e.has_file);
        let (total, have) = files.fold((0u32, 0u32), |(all, have), file| (all + 1, have + u32::from(file)));
        let whole = total > 0 && have >= total;
        // What's being fetched may be another part of it.
        let status = if whole && (!self.downloading || !parts.is_empty()) {
            RequestStatus::Available
        } else if self.downloading {
            RequestStatus::Downloading
        } else if have > 0 {
            RequestStatus::PartiallyAvailable
        } else {
            RequestStatus::Approved
        };
        (status, (total > 0).then(|| (have as f32 / total as f32 * 100.0).round()))
    }

    pub fn ensure_season_mut(&mut self, season_number: u32, default_monitored: bool) -> &mut SeasonRecord {
        if let Some(pos) = self.seasons.iter().position(|s| s.season_number == season_number) {
            return &mut self.seasons[pos];
        }
        self.seasons.push(SeasonRecord { season_number, monitored: default_monitored, episodes: vec![], art: None });
        self.seasons.sort_by_key(|s| s.season_number);
        let pos =
            self.seasons.iter().position(|s| s.season_number == season_number).expect("the season was just added");
        &mut self.seasons[pos]
    }

    /// Its episodes' files, each once with the episodes it holds (a
    /// multi-episode file holds several).
    pub fn files(&self) -> Vec<palantarr_sdk::ItemFile> {
        let mut files: Vec<palantarr_sdk::ItemFile> = vec![];
        for e in self.seasons.iter().flat_map(|s| &s.episodes) {
            let Some(path) = e.file_path.as_deref().filter(|_| e.has_file) else { continue };
            let part = episode_id(e.season_number, e.episode_number);
            match files.iter_mut().find(|f| f.name == path) {
                Some(f) => f.parts.push(part),
                None => files.push(palantarr_sdk::ItemFile {
                    parts: vec![part],
                    release: e.release.clone(),
                    ..palantarr_sdk::ItemFile::new(path, e.size_bytes)
                }),
            }
        }
        files
    }

    pub fn parts(&self) -> Vec<ItemPart> {
        let image = |art: &Option<String>| art.as_deref().map(palantarr_manager::art::reference);
        self.seasons
            .iter()
            .map(|s| {
                let episodes = s
                    .episodes
                    .iter()
                    .map(|ep| ItemPart {
                        image: image(&ep.art),
                        ..episode_item_part(
                            ep.season_number,
                            ep.episode_number,
                            ep.title.as_deref(),
                            ep.monitored,
                            ep.has_file,
                            ep.air_date.clone(),
                        )
                    })
                    .collect();
                let season = season_item_part(s.season_number, s.episodes_have(), s.episodes_total(), episodes);
                ItemPart { image: image(&s.art), ..season }
            })
            .collect()
    }
}

/// Season `season`'s poster, as media servers name it: in its series'
/// folder `dir`, `seasonNN-poster` (`season-specials-poster` for specials);
/// else in its own folder (where its episodes are, or `Season NN`),
/// `poster`, `folder` or `cover`. Relative to the library.
fn season_art(library_root: &str, dir: &str, season: &SeasonRecord) -> Option<String> {
    use palantarr_manager::art::in_folder;
    let n = season.season_number;
    let in_series =
        [format!("season{n:02}-poster"), if n == 0 { "season-specials-poster".into() } else { String::new() }];
    let in_series: Vec<&str> = in_series.iter().map(String::as_str).filter(|n| !n.is_empty()).collect();
    let own = season
        .episodes
        .iter()
        .filter_map(|e| e.file_path.as_deref().filter(|_| e.has_file)?.rsplit_once('/').map(|(d, _)| d.to_owned()))
        .filter(|d| d != dir)
        .chain([format!("{dir}/Season {n:02}"), format!("{dir}/Season {n}")]);
    in_folder(library_root, dir, &in_series)
        .or_else(|| own.into_iter().find_map(|d| in_folder(library_root, &d, crate::SEASON_ART)))
}

/// A series' id: by its TVDB id, else its TMDB id, else its title and
/// year ([`palantarr_manager::title_id`]).
pub fn series_id(ids: &BTreeMap<String, String>, title: &str, year: Option<i32>) -> String {
    palantarr_manager::title_id(
        ids,
        &[(palantarr_titles::scheme::TVDB, ""), (palantarr_titles::scheme::TMDB, "tmdb-")],
        title,
        year,
        "series",
    )
}

impl palantarr_manager::Shelved for SeriesRecord {
    fn files(&self) -> Vec<&str> {
        self.episode_files().map(|(_, _, file)| file).collect()
    }

    fn held(&self) -> Vec<String> {
        let extras = self.extras.iter().map(|e| e.path.clone());
        self.files().into_iter().map(|f| f.name).chain(extras).collect()
    }

    fn respelled(&mut self, from: &str, to: &str) {
        let episodes = self.seasons.iter_mut().flat_map(|s| &mut s.episodes);
        for e in episodes.filter(|e| e.file_path.as_deref() == Some(from)) {
            e.file_path = Some(to.to_owned());
        }
        for e in self.extras.iter_mut().filter(|e| e.path == from) {
            e.path = to.to_owned();
        }
    }

    fn came_as(&self, name: &str) -> bool {
        self.episodes().any(|(_, _, e)| e.came_as.as_deref() == Some(name))
    }

    /// Being fetched, or with episodes to come: missing, or not yet aired.
    fn coming(&self) -> bool {
        self.downloading || (self.monitored && (self.status != "ended" || self.missing_episodes() > 0))
    }

    /// Each episode it held, without it.
    fn file_gone(&mut self, path: &str) -> Vec<String> {
        let lost = self.lose_file(path, (0, &[]));
        for &(season, number) in &lost {
            let episodes = self.seasons.iter_mut().filter(|s| s.season_number == season).flat_map(|s| &mut s.episodes);
            for e in episodes.filter(|e| e.episode_number == number) {
                e.missing_from = Some(path.to_owned());
            }
        }
        lost.into_iter().map(|(season, number)| crate::downloads::episode_label(self, season, number)).collect()
    }
}

impl palantarr_manager::Keyed for assist::Placement {
    const COLLECTION: &'static str = "placements";
    fn key(&self) -> &str {
        &self.id
    }
}

pub(crate) fn upsert_episode_file(
    season: &mut SeasonRecord,
    ep_num: u32,
    title: Option<String>,
    air_date: Option<String>,
    rel_path: String,
    quality: Option<String>,
    size_bytes: Option<u64>,
) {
    if let Some(existing) = season.episodes.iter_mut().find(|e| e.episode_number == ep_num) {
        existing.has_file = true;
        existing.missing_from = None;
        let same_file = existing.file_path.as_ref() == Some(&rel_path);
        existing.picked &= same_file;
        existing.came_as.take_if(|_| !same_file);
        existing.file_path = Some(rel_path);
        if quality.is_some() {
            existing.quality = quality;
        }
        if size_bytes.is_some() {
            existing.size_bytes = size_bytes;
        }
        if existing.title.is_none() {
            existing.title = title;
        }
        if existing.air_date.is_none() {
            existing.air_date = air_date;
        }
    } else {
        season.episodes.push(EpisodeRecord {
            season_number: season.season_number,
            episode_number: ep_num,
            title,
            air_date,
            monitored: season.monitored,
            has_file: true,
            file_path: Some(rel_path),
            quality,
            size_bytes,
            ..Default::default()
        });
        season.episodes.sort_by_key(|e| e.episode_number);
    }
}

/// Whose a download naming series `title` is, of the series kept: the one
/// `hint_id` names (its id, or one of its ids); else the one whose ids
/// agree with what it `says`; else the one whose title (or another of its
/// names) is `title` and whose ids don't disagree, nor its year where both
/// give one ([`Says::whose`]). A name holding another's ("Heroes Reborn",
/// "Heroes") is another series.
pub(crate) fn whose<'a>(
    all: &'a [SeriesRecord],
    hint_id: Option<&str>,
    title: &str,
    says: &Says,
) -> Whose<'a, SeriesRecord> {
    let agrees = |s: &SeriesRecord| palantarr_titles::ids::agree(&s.about.external_ids, &says.external_ids);
    let hinted = hint_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| all.iter().find(|s| s.id == id || s.about.external_ids.values().any(|v| v == id)));
    if let Some(hit) = hinted.or_else(|| all.iter().find(|s| agrees(s) == Some(true))) {
        return Whose::One(hit);
    }
    says.whose(all, |s| agrees(s).is_none() && named_as(s, title, says.year))
}

/// Whether series `s` goes by `title` and, where both say one, is of
/// `year`.
fn named_as(s: &SeriesRecord, title: &str, year: Option<i32>) -> bool {
    s.about.names().any(|n| palantarr_titles::same_title(n, title))
        && year.zip(s.about.year).is_none_or(|(said, its)| said == its)
}

/// The series kept that a person picked as `c`.
pub(crate) fn picked<'a>(all: &'a [SeriesRecord], c: &palantarr_sdk::Candidate) -> Option<&'a SeriesRecord> {
    let agrees = |s: &SeriesRecord| palantarr_titles::ids::agree(&s.about.external_ids, &c.external_ids);
    let by_id = all.iter().find(|s| agrees(s) == Some(true));
    by_id.or_else(|| picked_among(all, c, |s| agrees(s).is_none() && named_as(s, &c.title, c.year)))
}

/// [`whose`] names `title` of `year` with `external_ids`: of several, the
/// first.
pub(crate) fn find_matching_series<'a>(
    all: &'a [SeriesRecord],
    hint_id: Option<&str>,
    title: &str,
    year: Option<i32>,
    external_ids: &BTreeMap<String, String>,
) -> Option<&'a SeriesRecord> {
    let says = Says { external_ids: external_ids.clone(), year, ..Default::default() };
    match whose(all, hint_id, title, &says) {
        Whose::One(one) => Some(one),
        Whose::Several(several) => several.first().copied(),
        Whose::NoOne => None,
    }
}

/// The series kept in the library's folder `name`, or the one it names
/// ([`find_matching_series`]).
pub(crate) fn series_of_folder<'a>(
    all: &'a [SeriesRecord],
    name: &str,
    folder: &ParsedSeriesFolder,
) -> Option<&'a SeriesRecord> {
    let ids = &folder.external_ids;
    let in_it = |s: &&SeriesRecord| {
        s.folder_path.as_deref() == Some(name)
            && palantarr_titles::ids::agree(&s.about.external_ids, ids) != Some(false)
    };
    all.iter().find(in_it).or_else(|| find_matching_series(all, None, &folder.title, folder.year, ids))
}
