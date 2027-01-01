//! Which episodes a release brings of those wanted: what it's judged on
//! (its quality, its score) is the quality plugin's.

use std::collections::{BTreeMap, BTreeSet};

use palantarr_manager::OnHand;
use palantarr_sdk::{PartsFit, Release, ReleaseToScore};

use palantarr_titles::episode::{self, EpisodeMatch, ParsedEpisode};

/// What missing episodes releases are matched against.
#[derive(Clone, Debug, Default)]
pub struct WantedTarget {
    pub series_title: String,
    /// The series' other names, as its catalogue gives them: a release
    /// may go by one.
    pub aliases: Vec<String>,
    /// The series' first year, where known: it tells a remake from the original.
    pub year: Option<i32>,
    pub season: u32,
    /// Missing episode numbers in `season`. If empty, any episode/pack in `season` is considered.
    pub missing_episodes: Vec<u32>,
    /// The days the missing episodes aired (`YYYY-MM-DD`), by their
    /// numbers: a daily release names its episode by its day.
    pub missing_air_dates: BTreeMap<u32, String>,
    /// Of `missing_episodes`, those on hand below the cutoff, and what they
    /// have: only a release their profile takes over that is wanted for them.
    pub upgrades: BTreeMap<u32, OnHand>,
    /// The series' catalogue ids: where a release's share a catalogue, they
    /// decide, not its name.
    pub external_ids: BTreeMap<String, String>,
    /// `season`'s episodes by their absolute numbers (counted through the
    /// series' seasons, specials aside), for a release numbered with no
    /// season (`Title - 13`).
    pub absolute: BTreeMap<u32, u32>,
}

impl WantedTarget {
    /// Whether a release would fill episode `e`, given the episodes on hand
    /// its profile takes it over (`better`).
    fn wants(&self, e: u32, better: &BTreeSet<u32>) -> bool {
        !self.upgrades.contains_key(&e) || better.contains(&e)
    }

    /// The episodes of `season` a release's marker names: its own, or the
    /// one its absolute number is. None for another season's, or a number
    /// of no episode known.
    fn episodes_named(&self, named: &EpisodeMatch) -> Option<Vec<u32>> {
        match named {
            EpisodeMatch::Standard { season, episodes } if *season == self.season => Some(episodes.clone()),
            EpisodeMatch::Numbered { episode } => self.absolute.get(episode).map(|e| vec![*e]),
            _ => None,
        }
    }

    /// Takes out what the release `title` brings, once it's grabbed, by
    /// its number or its day: whether anything is still wanted. Nothing is
    /// after a season pack, or for a search that named no episodes.
    pub fn take_out(&mut self, title: &str) -> bool {
        let brought: Vec<u32> = match episode::parse(title).episode_match {
            Some(EpisodeMatch::Daily { air_date }) => {
                let on_the_day = self.missing_air_dates.iter().filter(|(_, d)| **d == air_date);
                on_the_day.map(|(e, _)| *e).collect()
            }
            Some(m) => match self.episodes_named(&m) {
                Some(brought) => brought,
                None => return false,
            },
            None => return false,
        };
        self.missing_episodes.retain(|e| !brought.contains(e));
        self.upgrades.retain(|e, _| !brought.contains(e));
        self.missing_air_dates.retain(|e, _| !brought.contains(e));
        !self.missing_episodes.is_empty() || !self.missing_air_dates.is_empty()
    }
}

/// A release that brings wanted episodes, and which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    pub candidate: Release,
    pub parsed: ParsedEpisode,
    pub is_season_pack: bool,
    pub covered_episodes: usize,
}

impl Fit {
    /// As asked of the quality plugin.
    pub fn to_score(&self, target: &WantedTarget) -> ReleaseToScore {
        ReleaseToScore {
            release: self.candidate.clone(),
            parts: Some(PartsFit {
                covered: self.covered_episodes as u32,
                wanted: target.missing_episodes.len() as u32,
                whole: self.is_season_pack,
            }),
            ..Default::default()
        }
    }
}

/// What `candidate` brings of `target`, of its upgrades those its profile
/// takes `candidate` over what they have (`better`); `None` if it's another
/// series or season, or brings nothing wanted.
pub fn fit(candidate: &Release, target: &WantedTarget, better: &BTreeSet<u32>) -> Option<Fit> {
    let parsed = episode::parse(&candidate.title);
    let wanted = palantarr_manager::releases::by_ids(&target.external_ids, candidate, &parsed.external_ids)
        .unwrap_or_else(|| is_wanted_series(target, &parsed.series_title, parsed.year));
    if !wanted {
        return None;
    }
    let (is_season_pack, covered_episodes) = match &parsed.episode_match {
        Some(EpisodeMatch::SeasonPack { seasons }) => {
            if !seasons.contains(&target.season) {
                return None;
            }
            let covered = target.missing_episodes.iter().filter(|e| target.wants(**e, better)).count();
            if covered == 0 && !target.missing_episodes.is_empty() {
                return None;
            }
            (true, covered.max(1))
        }
        Some(named @ (EpisodeMatch::Standard { .. } | EpisodeMatch::Numbered { .. })) => {
            let episodes = target.episodes_named(named)?;
            let covered = if target.missing_episodes.is_empty() {
                episodes.len()
            } else {
                episodes.iter().filter(|e| target.missing_episodes.contains(e) && target.wants(**e, better)).count()
            };
            if covered == 0 {
                return None;
            }
            (false, covered)
        }
        Some(EpisodeMatch::Daily { air_date }) => {
            if !target.missing_air_dates.values().any(|d| d == air_date) {
                return None;
            }
            (false, 1)
        }
        None => return None,
    };
    Some(Fit { candidate: candidate.clone(), parsed, is_season_pack, covered_episodes })
}

/// Whether a release's series (`title`, `year` as parsed) is the wanted one:
/// the same title as one of its names, the year counted as part of it
/// where a release splits it off ("Ghosts (2021)" is `Ghosts.2021`), and
/// no other year than the series'.
fn is_wanted_series(target: &WantedTarget, title: &str, year: Option<i32>) -> bool {
    if let (Some(want), Some(got)) = (target.year, year)
        && want != got
    {
        return false;
    }
    let with_year = year.map(|y| format!("{title} {y}"));
    std::iter::once(&target.series_title).chain(&target.aliases).any(|name| {
        palantarr_titles::same_title(name, title)
            || with_year.as_deref().is_some_and(|t| palantarr_titles::same_title(name, t))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(title: &str) -> Release {
        Release {
            title: title.into(),
            download_url: Some(format!("https://idx/{title}.nzb")),
            protocol: "nzb".into(),
            ..Default::default()
        }
    }

    fn target(missing: Vec<u32>) -> WantedTarget {
        WantedTarget { series_title: "Andor".into(), season: 1, missing_episodes: missing, ..Default::default() }
    }

    #[test]
    fn a_pack_brings_every_missing_episode_and_an_episode_its_own() {
        let t = target(vec![1, 2, 3]);
        let pack = fit(&release("Andor.S01.1080p.WEB-DL-GRP"), &t, &BTreeSet::new()).unwrap();
        assert!(pack.is_season_pack);
        assert_eq!(pack.covered_episodes, 3);
        assert_eq!(pack.to_score(&t).parts, Some(PartsFit { covered: 3, wanted: 3, whole: true }));
        assert_eq!(fit(&release("Andor.S01E02.1080p.WEB-DL-GRP"), &t, &BTreeSet::new()).unwrap().covered_episodes, 1);
        assert!(fit(&release("Andor.S01E09.1080p.WEB-DL-GRP"), &t, &BTreeSet::new()).is_none(), "not wanted");
        assert!(fit(&release("Andor.S02E01.1080p.WEB-DL-GRP"), &t, &BTreeSet::new()).is_none(), "another season");
        assert!(fit(&release("Other.Show.S01E01.1080p.WEB-DL-GRP"), &t, &BTreeSet::new()).is_none(), "another series");
    }

    #[test]
    fn an_indexers_ids_decide_whether_a_release_is_the_series() {
        let mut t = target(vec![1]);
        t.external_ids.insert("tvdb".into(), "393189".into());
        let with = |title: &str, tvdb: &str| Release {
            external_ids: BTreeMap::from([("tvdb".into(), tvdb.into())]),
            ..release(title)
        };
        assert!(
            fit(&with("Andor.S01E01.1080p-GRP", "1"), &t, &BTreeSet::new()).is_none(),
            "the indexer says another series"
        );
        assert!(
            fit(&with("Star.Wars.Andor.S01E01.1080p-GRP", "393189"), &t, &BTreeSet::new()).is_some(),
            "another of its names"
        );
        assert!(fit(&release("Andor.S01E01.1080p-GRP"), &t, &BTreeSet::new()).is_some(), "no ids: by its name");
    }

    #[test]
    fn a_grabbed_release_takes_out_what_it_brings_and_a_pack_all() {
        let mut t = target(vec![1, 2, 3]);
        t.absolute = BTreeMap::from([(14, 3)]);
        t.upgrades.insert(2, OnHand::default());
        assert!(t.take_out("Andor.S01E01E02.1080p-GRP"));
        assert_eq!((t.missing_episodes.as_slice(), t.upgrades.len()), (&[3][..], 0));
        assert!(!t.take_out("[Group] Andor - 14 [1080p].mkv"), "the last one");
        assert!(!target(vec![1, 2]).take_out("Andor.S01.1080p-GRP"), "a pack brings the season");
        let mut daily =
            WantedTarget { missing_air_dates: BTreeMap::from([(1, "2026-01-05".into())]), ..target(vec![1]) };
        assert!(!daily.take_out("Andor.2026.01.05.720p-GRP"));
    }

    #[test]
    fn an_upgrade_is_only_wanted_from_a_release_its_profile_takes_over_it() {
        let mut t = target(vec![1, 2]);
        t.upgrades.insert(1, OnHand { quality: Some("WEB-DL 1080p".into()), ..Default::default() });
        let pack = release("Andor.S01.2160p.WEB-DL-GRP");
        assert_eq!(fit(&pack, &t, &BTreeSet::new()).unwrap().covered_episodes, 1, "only the missing one");
        assert_eq!(fit(&pack, &t, &BTreeSet::from([1])).unwrap().covered_episodes, 2);
        assert!(fit(&release("Andor.S01E01.2160p.WEB-DL-GRP"), &t, &BTreeSet::new()).is_none());
        assert!(fit(&release("Andor.S01E01.720p.HDTV-GRP"), &t, &BTreeSet::from([1])).is_some());
    }
}
