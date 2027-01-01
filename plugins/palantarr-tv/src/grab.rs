//! Searching the indexers and grabbing releases: for a request, a person's
//! pick, the `search-missing` job and the RSS sync.

use std::collections::BTreeMap;

use chrono::Utc;
use palantarr_manager::releases::{self, ReleaseSearch};
use palantarr_manager::{Judge, RssSyncSummary, retry};
use palantarr_sdk::{
    Failure, IndexerSearchRequest, JobOutcome, Release,
    runtime::{self, Host, PluginError},
};
use palantarr_titles::episode::{self, EpisodeMatch};
use serde::{Deserialize, Serialize};

use crate::matching::WantedTarget;
use crate::{MEDIA_TYPE, SeriesRecord, Tv, judged};

/// Summary returned by an indexer search & grab pass.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrabSummary {
    pub series_id: String,
    pub searched_seasons: usize,
    pub grabbed: Vec<GrabbedRelease>,
    /// Why a season's search or hand-off failed (`S01: …`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrabbedRelease {
    pub season: u32,
    pub title: String,
    pub download_url: String,
    pub quality: String,
    pub score: i32,
    pub is_season_pack: bool,
    pub submitted: bool,
}

impl Tv {
    /// Searches brokered `indexer.search` for missing monitored episodes of `series_id`,
    /// ranks candidates against the series' [`QualityProfile`], and (unless `dry_run`)
    /// submits the winning season pack or episode release to `download.submit`. A
    /// season whose search or hand-off fails says why in the summary and, unless
    /// `dry_run`, the series' history.
    pub async fn search_and_grab_series(
        &self,
        series_id: &str,
        season_filter: Option<u32>,
        dry_run: bool,
    ) -> Result<GrabSummary, PluginError> {
        match runtime::host() {
            Some(host) => self.search_and_grab_series_on(&host, series_id, season_filter, dry_run).await,
            None => match self.series.get(series_id).await? {
                Some(rec) => Ok(GrabSummary { series_id: rec.id, ..Default::default() }),
                None => Err(PluginError::BadRequest(format!("series {series_id:?} not found"))),
            },
        }
    }

    /// [`Self::search_and_grab_series`], asking `host`.
    pub async fn search_and_grab_series_on(
        &self,
        host: &Host,
        series_id: &str,
        season_filter: Option<u32>,
        dry_run: bool,
    ) -> Result<GrabSummary, PluginError> {
        self.grab_series(host, series_id, season_filter, dry_run, None).await
    }

    /// Takes the indexers' latest releases (their feed) and grabs from it
    /// what each monitored series' seasons want.
    pub async fn rss_sync(&self) -> Result<RssSyncSummary, PluginError> {
        match runtime::host() {
            Some(host) => self.rss_sync_on(&host).await,
            None => Ok(RssSyncSummary::default()),
        }
    }

    /// [`Self::rss_sync`], asking `host`.
    pub async fn rss_sync_on(&self, host: &Host) -> Result<RssSyncSummary, PluginError> {
        let monitored = self.series.query(&SeriesRecord::monitored()).await?;
        palantarr_manager::rss_sync(host, MEDIA_TYPE, monitored, |rec, feed| async move {
            let grab = self.grab_series(host, &rec.id, None, false, Some(&feed)).await?;
            Ok(grab.grabbed.iter().filter(|g| g.submitted).count())
        })
        .await
    }

    /// Every release the indexers have for season `season` of series `id`
    /// (or its episode `episode`), judged: for a person to pick from.
    pub async fn releases_on(
        &self,
        host: &Host,
        id: &str,
        season: u32,
        episode: Option<u32>,
    ) -> Result<ReleaseSearch, PluginError> {
        let rec = self.series.kept(id).await?;
        let part = match episode {
            Some(e) => format!("S{season:02}E{e:02}"),
            None => format!("S{season:02}"),
        };
        let target = WantedTarget { missing_episodes: episode.into_iter().collect(), ..rec.target(season) };
        search_releases(host, &rec, &part, &target, &mut BTreeMap::new()).await
    }

    /// Grabs `release` for series `id`, as a person picked it: whatever its
    /// profile would say.
    pub async fn grab_on(&self, host: &Host, id: &str, release: Release) -> Result<bool, PluginError> {
        let quality = Some(episode::parse(&release.title).quality.label());
        self.series.grab_picked(host, &self.history, id, &release, quality).await
    }

    /// Grabs, for each wanted season of `series_id`, the best releases from
    /// `feed`, or with none from a search for it: one, then the best of the
    /// rest for what it left wanted, until nothing is. A search, not a dry
    /// run, where a season came to nothing while an indexer failed is tried
    /// again ([`retry`]); one of every season where none did, forgets that.
    pub(crate) async fn grab_series(
        &self,
        host: &Host,
        series_id: &str,
        season_filter: Option<u32>,
        dry_run: bool,
        feed: Option<&[Release]>,
    ) -> Result<GrabSummary, PluginError> {
        let Some(mut rec) = self.series.get(series_id).await? else {
            return Err(PluginError::BadRequest(format!("series {series_id:?} not found")));
        };
        let judge = Judge::new(MEDIA_TYPE);
        let today = Utc::now().date_naive();
        let mut pass = Pass { host, dry_run, feed, alone: BTreeMap::new(), unanswered: vec![] };
        let mut summary = GrabSummary { series_id: rec.id.clone(), ..Default::default() };
        for season in rec.seasons.clone() {
            if !season.monitored || season_filter.is_some_and(|sf| sf != season.season_number) {
                continue;
            }
            let target = match season.below_cutoff(&judge, rec.profile_named()).await {
                Err(e) => Err(e),
                Ok(upgrades) => match rec.wanted(&season, upgrades, today) {
                    None => continue,
                    Some(target) => Ok(target),
                },
            };
            if target.is_ok() {
                summary.searched_seasons += 1;
            }
            self.grab_season(&mut pass, &mut rec, season.season_number, target, &mut summary).await?;
        }
        let searched = feed.is_none() && !dry_run;
        let unblocked = rec.grabs.next_unblocked();
        if searched && (season_filter.is_none() || !pass.unanswered.is_empty() || unblocked.is_some()) {
            retry::searched(&rec.id, &pass.unanswered, unblocked, Utc::now()).await;
        }
        Ok(summary)
    }

    /// Grabs for `target`, season `season` of `rec`, the best release found,
    /// then the best of the same releases for what it left wanted, until
    /// none brings anything or a hand-off fails.
    async fn grab_season(
        &self,
        pass: &mut Pass<'_>,
        rec: &mut SeriesRecord,
        season: u32,
        target: Result<WantedTarget, PluginError>,
        summary: &mut GrabSummary,
    ) -> Result<(), PluginError> {
        let label = format!("S{season:02}");
        let mut target = match target {
            Ok(target) => target,
            Err(e) => return self.take(pass, rec, season, Err(e), summary).await.map(|_| ()),
        };
        let mut found = pass.find(rec, &label, &target).await;
        loop {
            let candidates: Vec<Release> = match &found {
                Ok(f) => f.releases.iter().map(|j| j.candidate.clone()).collect(),
                Err(_) => vec![],
            };
            let Some(taken) = self.take(pass, rec, season, found, summary).await? else { return Ok(()) };
            if !target.take_out(&taken) {
                return Ok(());
            }
            let rest: Vec<Release> = candidates.into_iter().filter(|c| c.title != taken).collect();
            found =
                judged(rec, &target, &label, &rest).await.map(|releases| ReleaseSearch { releases, failures: vec![] });
        }
    }

    /// Grabs (or with `dry_run`, picks) the best of `found` for season
    /// `season` of `rec`, said in `summary`: the release's name, if it was
    /// taken.
    async fn take(
        &self,
        pass: &Pass<'_>,
        rec: &mut SeriesRecord,
        season: u32,
        found: Result<ReleaseSearch, PluginError>,
        summary: &mut GrabSummary,
    ) -> Result<Option<String>, PluginError> {
        let label = format!("S{season:02}");
        let grab = match pass.dry_run {
            true => releases::best(found),
            false => self.series.grab_best(pass.host, &self.history, rec, Some(&label), found).await?,
        };
        let submitted = !pass.dry_run && grab.handed();
        if let Some(why) = &grab.failed {
            summary.failures.push(format!("{label}: {why}"));
        }
        let Some(picked) = grab.picked else { return Ok(None) };
        let parsed = episode::parse(&picked.candidate.title);
        summary.grabbed.push(GrabbedRelease {
            season,
            download_url: picked.candidate.source().unwrap_or_default().to_owned(),
            title: picked.candidate.title.clone(),
            quality: picked.quality,
            score: picked.score,
            is_season_pack: matches!(parsed.episode_match, Some(EpisodeMatch::SeasonPack { .. })),
            submitted,
        });
        Ok((grab.failed.is_none()).then_some(picked.candidate.title))
    }

    /// The `search-missing` job: searches each monitored series' missing
    /// episodes, failing with the searches that did.
    pub(crate) async fn search_missing(&self) -> Result<JobOutcome, PluginError> {
        self.search_each(self.series.query(&SeriesRecord::monitored()).await?).await
    }

    /// The search again ([`retry`]): of the monitored series due.
    pub(crate) async fn search_due(&self) -> Result<JobOutcome, PluginError> {
        let monitored = SeriesRecord::monitored();
        self.search_each(retry::due(Utc::now(), || self.series.query(&monitored)).await?).await
    }

    /// Searches each of `series`' missing episodes, failing with the
    /// searches that did.
    async fn search_each(&self, series: Vec<SeriesRecord>) -> Result<JobOutcome, PluginError> {
        let (mut searched, mut submitted, mut failures) = (0usize, 0usize, vec![]);
        for s in series {
            match self.search_and_grab_series(&s.id, None, false).await {
                Ok(grab) => {
                    searched += grab.searched_seasons;
                    submitted += grab.grabbed.iter().filter(|g| g.submitted).count();
                    failures.extend(grab.failures.iter().map(|f| format!("{} {f}", s.about.title)));
                }
                Err(e) => failures.push(format!("{}: {e}", s.about.title)),
            }
        }
        let said = format!("Searched {searched} monitored season(s); submitted {submitted} release(s).");
        Ok(match failures.as_slice() {
            [] => JobOutcome::ok(said),
            failed => JobOutcome::failed(format!("{said} Failed: {}.", failed.join("; "))),
        })
    }
}

/// What the indexers answered a query: their releases, and those that
/// failed.
type Answered = (Vec<Release>, Vec<Failure>);

/// One pass over a series' seasons: where it asks, whether it only looks
/// (`dry_run`), the feed it takes from (none, it searches), the series'
/// searches by a name alone, by the name, once asked, and the indexers
/// that left a season's search with nothing.
struct Pass<'a> {
    host: &'a Host,
    dry_run: bool,
    feed: Option<&'a [Release]>,
    alone: BTreeMap<String, Answered>,
    unanswered: Vec<Failure>,
}

impl Pass<'_> {
    /// The releases for `target`, season `part` of `rec`, judged: from the
    /// feed, else a search.
    async fn find(
        &mut self,
        rec: &SeriesRecord,
        part: &str,
        target: &WantedTarget,
    ) -> Result<ReleaseSearch, PluginError> {
        match self.feed {
            Some(feed) => {
                judged(rec, target, part, feed).await.map(|releases| ReleaseSearch { releases, failures: vec![] })
            }
            None => {
                let found = search_releases(self.host, rec, part, target, &mut self.alone).await;
                if let Ok(f) = &found {
                    self.unanswered.extend(f.unanswered());
                }
                found
            }
        }
    }
}

/// Searches the indexers (brokered `indexer.search`) for `part` of `rec`
/// (e.g. "S01"), each release judged as `target` takes it: by its title,
/// then while none is taken by each of its other names in turn (a bounded
/// few, [`Described::other_names`](palantarr_manager::Described::other_names)).
/// Each name is asked with the part; with none taken and episodes counted
/// through the series, alone too (asked once a pass, kept in `alone`), as
/// a release numbered with no season (`Title - 13`) names it.
async fn search_releases(
    host: &Host,
    rec: &SeriesRecord,
    part: &str,
    target: &WantedTarget,
    alone: &mut BTreeMap<String, Answered>,
) -> Result<ReleaseSearch, PluginError> {
    let (mut candidates, mut failures, mut releases) = (vec![], vec![], vec![]);
    for name in std::iter::once(rec.about.title.as_str()).chain(rec.about.other_names()) {
        let (more, failed) = indexer_search(host, rec, &format!("{name} {part}")).await?;
        releases::gather(&mut candidates, &mut failures, more, failed);
        releases = judged(rec, target, part, &candidates).await?;
        if !target.absolute.is_empty() && !releases::any_taken(&releases) {
            let (more, failed) = match alone.get(name) {
                Some(answered) => answered.clone(),
                None => alone.entry(name.to_owned()).or_insert(indexer_search(host, rec, name).await?).clone(),
            };
            releases::gather(&mut candidates, &mut failures, more, failed);
            releases = judged(rec, target, part, &candidates).await?;
        }
        if releases::any_taken(&releases) {
            break;
        }
    }
    Ok(ReleaseSearch { releases, failures })
}

/// What the indexers have for `query`, of `rec`'s ids.
async fn indexer_search(host: &Host, rec: &SeriesRecord, query: &str) -> Result<Answered, PluginError> {
    let asked = IndexerSearchRequest {
        query: query.to_owned(),
        external_ids: rec.about.external_ids.clone(),
        categories: vec![5000],
        ..Default::default()
    };
    palantarr_manager::indexer_search(host, MEDIA_TYPE, asked).await.map_err(PluginError::upstream)
}
