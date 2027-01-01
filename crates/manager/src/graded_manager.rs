//! A manager of [`Graded`] titles: each fetched as one file, searched for
//! while wanted or below its profile's cutoff. All of [`Manager`] but what
//! its media type says is answered here.

use std::collections::BTreeMap;

use palantarr_sdk::{
    Download, DownloadQueue, IndexerSearchRequest, ItemRef, ItemStatus, JobOutcome, MediaRemoveRequest, Release,
    RequestOutcome, RequestStatus, TitleRemoved,
    runtime::{self, Host, PluginError},
};

use crate::releases::{self, Grab, Pick, ReleaseSearch};
use crate::{
    Config, Fetched, Graded, Identifies, Imports, Keeper, Keyed, Manager, OWNED, Requestable, RssSyncSummary, Scans,
    Shelved, WantedSearch, indexer_search, needing_search, rejudged, retry, search_each, searched_again, served,
};

/// A manager of [`Graded`] titles; [`Manager`], from what it says of them.
#[allow(async_fn_in_trait)]
pub trait GradedManager: Scans + Imports + Identifies + Keeper<Title: Graded> {
    /// What its search's job says it searched for (e.g. "wanted/cutoff-unmet
    /// movie(s)").
    const WANTED: &'static str;

    /// Whether a release or download's `name` is `title`.
    fn names(title: &Self::Title, name: &str) -> bool;
    /// What the indexers are asked for `title`.
    fn search_request(title: &Self::Title) -> IndexerSearchRequest;
    /// What the indexers are asked for `title` by `name`, another of its
    /// names ([`Described::other_names`](crate::Described::other_names), a
    /// bounded few), when no release found by its
    /// [`search_request`](Self::search_request) is taken; none, it isn't
    /// searched for by its other names.
    fn search_request_as(_title: &Self::Title, _name: &str) -> Option<IndexerSearchRequest> {
        None
    }
    /// The quality a release a person picks is handed off as; none, unknown.
    fn picked_quality(_release: &Release) -> Option<String> {
        None
    }

    /// Searches the indexers (brokered `indexer.search`) for `title`, each
    /// release judged against its profile; with none taken, by each of its
    /// other names in turn ([`search_request_as`](Self::search_request_as))
    /// until one is.
    async fn search_releases(&self, host: &Host, title: &Self::Title) -> Result<ReleaseSearch, PluginError> {
        let media_type = <Self::Title as Fetched>::MEDIA_TYPE;
        let (mut candidates, mut failures) =
            indexer_search(host, media_type, Self::search_request(title)).await.map_err(PluginError::upstream)?;
        let mut judged = releases::judged(title, &candidates).await?;
        let others = title.about().other_names().into_iter().filter_map(|n| Self::search_request_as(title, n));
        for asked in others.collect::<Vec<_>>() {
            if releases::any_taken(&judged) {
                break;
            }
            let (more, failed) = indexer_search(host, media_type, asked).await.map_err(PluginError::upstream)?;
            releases::gather(&mut candidates, &mut failures, more, failed);
            judged = releases::judged(title, &candidates).await?;
        }
        Ok(ReleaseSearch { releases: judged, failures })
    }

    /// Every release the indexers have for title `id`, judged: for a person
    /// to pick from.
    async fn releases_on(&self, host: &Host, id: &str) -> Result<ReleaseSearch, PluginError> {
        self.search_releases(host, &self.titles().kept(id).await?).await
    }

    /// Grabs `release` for title `id`, as a person picked it: whatever its
    /// profile would say.
    async fn grab_on(&self, host: &Host, id: &str, release: Release) -> Result<bool, PluginError> {
        let quality = Self::picked_quality(&release);
        self.titles().grab_picked(host, self.history(), id, &release, quality).await
    }

    /// Searches the indexers for `title` and grabs the best release it
    /// takes: what came of it. A search or hand-off that failed is recorded
    /// in its history; one that came to nothing while an indexer failed is
    /// tried again ([`retry`]).
    async fn search_and_grab_on(&self, host: &Host, title: &mut Self::Title) -> Result<Grab, PluginError> {
        let found = self.search_releases(host, title).await;
        let unanswered = found.as_ref().map(|f| f.unanswered()).unwrap_or_default();
        let grab = self.titles().grab_best(host, self.history(), title, None, found).await?;
        retry::searched(title.key(), &unanswered, title.grabs().next_unblocked(), chrono::Utc::now()).await;
        Ok(grab)
    }

    /// Searches for each monitored title wanted or below its cutoff (or
    /// only the one `only` names) and grabs the release preferred.
    async fn search_wanted(&self, only: Option<&str>) -> Result<WantedSearch, PluginError> {
        let targets = match only {
            Some(id) => self.titles().get(id).await?.into_iter().collect(),
            None => self.titles().query(&needing_search()).await?,
        };
        self.search_titles(targets).await
    }

    /// Searches for each of `targets` and grabs the release preferred.
    async fn search_titles(&self, targets: Vec<Self::Title>) -> Result<WantedSearch, PluginError> {
        let host = &served()?;
        search_each(targets, |mut t| async move { Ok(self.search_and_grab_on(host, &mut t).await?.handed()) }).await
    }

    /// Removes title `id`, its file recycled from `cfg`'s library when
    /// `delete_files`.
    async fn remove_with(&self, cfg: &Config<Self>, id: &str, delete_files: bool) -> Result<TitleRemoved, PluginError> {
        self.titles().remove(self.history(), cfg.shelves(), id, delete_files).await
    }

    /// Keeps `title`, as a request opened it, and searches for it,
    /// grabbing the best release where there are indexers: the request's
    /// answer, `wanted` unless a release was handed off.
    async fn requested(&self, mut title: Self::Title, wanted: String) -> Result<RequestOutcome, PluginError> {
        title.want();
        self.titles().put(&title).await?;
        let mut outcome = RequestOutcome { status: RequestStatus::Approved, message: Some(wanted.clone()) };
        if let Some(host) = runtime::host() {
            let grab = self.search_and_grab_on(&host, &mut title).await?;
            if grab.handed() {
                let message = format!("Submitted {} to a download client.", title.name());
                outcome = RequestOutcome { status: RequestStatus::Downloading, message: Some(message) };
            } else if let Some(why) = grab.failed {
                outcome.message = Some(format!("{wanted} {why}"));
            }
        }
        Ok(outcome)
    }
}

impl<M: GradedManager> Manager for M {
    const SEARCH_JOB: &'static str = "wanted-search";

    async fn remove(&self, asked: &MediaRemoveRequest) -> Result<TitleRemoved, PluginError> {
        self.remove_with(&Config::now(), &asked.item_id, asked.delete_files).await
    }

    async fn queue(&self, downloads: &[Download]) -> Result<DownloadQueue, PluginError> {
        self.titles().queue(downloads, M::names).await
    }

    /// A title has no parts: the whole of it, whatever part is named.
    async fn search_again(&self, title: &mut M::Title, _part: Option<&str>) -> Result<String, PluginError> {
        if title.missing().is_some() {
            title.want();
            self.titles().put(title).await?;
        }
        let handed = self.search_and_grab_on(&served()?, title).await?.handed();
        Ok(searched_again(title.name(), handed))
    }

    async fn releases(
        &self,
        host: Host,
        id: String,
        _: BTreeMap<String, String>,
    ) -> Result<ReleaseSearch, PluginError> {
        self.releases_on(&host, &id).await
    }

    async fn grab(&self, host: Host, pick: Pick) -> Result<bool, PluginError> {
        self.grab_on(&host, &pick.id, pick.release).await
    }

    async fn rss_sync(&self) -> Result<RssSyncSummary, PluginError> {
        self.titles().rss_sync(self.history()).await
    }

    async fn search_job(&self) -> Result<JobOutcome, PluginError> {
        Ok(JobOutcome::ok(self.search_wanted(None).await?.said(M::WANTED)))
    }

    /// Those [`needing_search`] whose search is due again.
    async fn retry_job(&self) -> Result<JobOutcome, PluginError> {
        let wanted = needing_search();
        let due = retry::due(chrono::Utc::now(), || self.titles().query(&wanted)).await?;
        Ok(JobOutcome::ok(self.search_titles(due).await?.said(M::WANTED)))
    }

    async fn statuses(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.titles().statuses(items, Graded::status, OWNED).await
    }

    /// One on disk is judged again ([`rejudged`]).
    async fn monitoring_changed(&self, title: &mut M::Title) -> Result<(), PluginError> {
        rejudged(title).await
    }
}
