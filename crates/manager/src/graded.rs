//! Titles fetched as one file and kept to a quality profile.

use palantarr_sdk::{DocFilter, DocQuery, Download, DownloadQueue, Release, TitleRemoved, runtime::PluginError};

use crate::{
    Collection, Fetched, History, Judge, MISSING, Placed, Placing, Requestable, RssSyncSummary, Shelved, dated,
    queue_item, releases, rss_sync, served,
};

/// The statuses of a [`Graded`] title on disk: owned, and owned below its
/// profile's cutoff.
pub const OWNED: &[&str] = &["owned", "cutoff_unmet"];
/// The statuses of a [`Graded`] title not on disk yet.
pub const COMING: &[&str] = &["wanted", "downloading"];

/// A title fetched as one file and kept to a quality profile: owned once
/// its file is here, and searched for again, for a better release only,
/// while that's below the profile's cutoff, as long as it's
/// [monitored](Requestable::monitored). Its record keeps a `status`
/// ([`OWNED`], [`COMING`], [`MISSING`]).
pub trait Graded: Fetched + Requestable + Shelved {
    /// Its profile's id; none, the media type's default.
    fn profile(&self) -> Option<&str>;
    /// The quality of the file it has, if it has one and that's known.
    fn on_hand(&self) -> Option<&str>;
    /// Its file, relative to the library, if it has one.
    fn file(&self) -> Option<&str>;
    /// Its files beside that, removed with it.
    fn beside(&self) -> Vec<String> {
        vec![]
    }
    /// With its file at `path` (relative to the library), of `size_bytes`.
    fn filed(&mut self, path: String, size_bytes: Option<u64>);
    /// Without a file, or the art beside it: wanted, unless it's being
    /// fetched.
    fn unfiled(&mut self);
    /// Asked for: wanted, where its file was missing.
    fn want(&mut self);
    /// One of [`OWNED`] or [`COMING`], or [`MISSING`].
    fn status(&self) -> &str;
    /// With `profile` (the quality plugin's id for it) and `status`.
    fn graded(&mut self, profile: String, status: &str);
    /// `candidates`, each refused if it isn't this title.
    fn looks(&self, candidates: &[Release]) -> Vec<releases::Look>;

    fn has_file(&self) -> bool {
        self.file().is_some()
    }

    /// Its status, not being fetched: missing its file, or as [`standing`]
    /// says.
    fn stands(&self, short: bool) -> &'static str {
        if !self.has_file() && self.missing().is_some() { MISSING } else { standing(self.has_file(), short) }
    }

    /// With `profile`, and its status as its file and whether that meets
    /// the profile's cutoff (`cutoff_met`) make it ([`Self::stands`]).
    fn judged_by(mut self, profile: String, cutoff_met: bool) -> Self
    where
        Self: Sized,
    {
        let status = self.stands(self.monitored() && !cutoff_met);
        self.graded(profile, status);
        self
    }
}

impl<T: Graded> Collection<T> {
    /// Takes the indexers' latest releases (their feed) and grabs, for each
    /// title [`needing_search`], the best one it takes ([`releases::judged`]).
    pub async fn rss_sync(&self, history: &History) -> Result<RssSyncSummary, PluginError> {
        let wanted = self.query(&needing_search()).await?;
        if wanted.is_empty() {
            return Ok(RssSyncSummary::default());
        }
        let host = &served()?;
        rss_sync(host, T::MEDIA_TYPE, wanted, |mut title, feed| async move {
            let found = releases::judged(&title, &feed)
                .await
                .map(|releases| releases::ReleaseSearch { releases, failures: vec![] });
            let grab = self.grab_best(host, history, &mut title, Some("from the feed"), found).await?;
            Ok(usize::from(grab.handed()))
        })
        .await
    }
}

/// Where a manager keeps its titles' files, and where a removed or
/// replaced one goes.
#[derive(Clone, Copy, Debug)]
pub struct Shelves<'a> {
    pub library_root: &'a str,
    pub recycle_dir: &'a str,
}

impl<T: Graded + Requestable> Collection<T> {
    /// The calendar's entries in `query`'s days: those kept with a release
    /// date then, monitored or not yet on disk, each `label`led (`Movie
    /// release`) with its `subtitle`.
    pub async fn calendar(
        &self,
        query: &palantarr_sdk::CalendarQuery,
        label: &str,
        subtitle: impl Fn(&T) -> Option<String>,
    ) -> Result<Vec<palantarr_sdk::CalendarEntry>, PluginError> {
        let mut entries = Vec::new();
        for t in self.query(&dated("release_date", query)).await? {
            let about = t.about();
            if !t.monitored() && t.in_library() {
                continue;
            }
            let Some(day) = about.release_date.as_deref().and_then(|d| query.day(d)) else { continue };
            entries.push(palantarr_sdk::CalendarEntry {
                id: t.key().to_owned(),
                media_type: T::MEDIA_TYPE.into(),
                title: about.title.clone(),
                subtitle: subtitle(&t),
                label: label.into(),
                available: t.in_library(),
                image: about.image(),
                link: about.link.clone(),
                external_ids: about.external_ids.clone(),
                ..palantarr_sdk::CalendarEntry::all_day(day)
            });
        }
        entries.sort_by_key(|e| e.at);
        Ok(entries)
    }

    /// `queue`'s answer: the titles being fetched or still wanted, with the
    /// progress of their downloads among `downloads`, a download's name
    /// `matches` its title or not.
    pub async fn queue(
        &self,
        downloads: &[Download],
        matches: impl Fn(&T, &str) -> bool,
    ) -> Result<DownloadQueue, PluginError> {
        let items = self
            .query(&with_status(COMING))
            .await?
            .into_iter()
            .map(|t| {
                let fetching = t.status() == "downloading";
                queue_item(T::MEDIA_TYPE, t.key(), &t.about().title, fetching, downloads, |name| matches(&t, name))
            })
            .collect();
        Ok(DownloadQueue { items })
    }

    /// Removes the title `id` names (`media.remove`), its file recycled
    /// from `shelves` when `delete_files` asks; history records it with
    /// the quality it had.
    pub async fn remove(
        &self,
        history: &History,
        shelves: Shelves<'_>,
        id: &str,
        delete_files: bool,
    ) -> Result<TitleRemoved, PluginError> {
        let Some(t) = self.named(id).await? else {
            return Err(PluginError::BadRequest(format!("{} {id:?} not found", T::MEDIA_TYPE)));
        };
        let own = t.file().map(str::to_owned).into_iter().chain(t.beside());
        let files: Vec<String> = own.filter(|_| delete_files).collect();
        let recycled = self.recycle(shelves, t.key(), files).await?;
        self.delete(t.key()).await?;
        let title = t.about().title.clone();
        let gone = TitleRemoved { item_id: t.key().to_owned(), title, recycled, ..Default::default() };
        Ok(history.removed(T::MEDIA_TYPE, t.on_hand().map(str::to_owned), delete_files, gone).await)
    }

    /// `placing`'s file put in the library for `title`
    /// ([`Placing::place`]), unless its place is another title's.
    pub async fn place(&self, history: &History, placing: Placing<'_>, title: &T) -> Result<Placed, PluginError> {
        let place = |at: String| async move { self.holder(placing.shelves.library_root, &at, title.key()).await };
        placing.place(history, &title.about().title, place).await
    }

    /// `title`'s file, `placed` in the library: kept as its file, judged
    /// against its profile, the file it replaced recycled, what was being
    /// fetched arrived; no other title is kept as that file. History records
    /// the import, with what the file disagreed with (`doubts`). The title,
    /// as kept.
    pub async fn file_placed(
        &self,
        history: &History,
        shelves: Shelves<'_>,
        mut title: T,
        placed: &Placed,
        doubts: &[palantarr_sdk::Evidence],
    ) -> Result<T, PluginError> {
        let replaced = title.file().map(str::to_owned);
        title.filed(placed.path.clone(), placed.size_bytes);
        let name = title.about().title.clone();
        if let Err(e) = Judge::new(T::MEDIA_TYPE).settle(&mut title).await {
            history.record_failure(&name, format!("Couldn't judge its quality: {e}")).await;
        }
        if let Some(old) = replaced.as_deref() {
            self.recycle_replaced(history, shelves, &title, old, &placed.path).await;
        }
        title.grabs_mut().arrived(None);
        title.grabs_mut().came_as = Some(placed.came_as.clone());
        self.put(&title).await?;
        self.lost(history, &placed.path, &title).await?;
        let quality = title.on_hand().map(str::to_owned);
        history.imported(&name, quality, placed, doubts).await;
        Ok(title)
    }
}

/// `title`'s standing once it's monitored or not: one on disk judged
/// again ([`Judge::settle`]: below its cutoff and monitored, cutoff unmet;
/// else owned); one wanted or being fetched as it was.
pub async fn rejudged<T: Graded>(title: &mut T) -> Result<(), PluginError> {
    if OWNED.contains(&title.status()) {
        Judge::new(T::MEDIA_TYPE).settle(title).await?;
    }
    Ok(())
}

/// A [`Graded`] title's status, not being fetched: wanted without a file;
/// with one, cutoff unmet when it's `short` of its profile's cutoff (and
/// monitored), else owned.
pub fn standing(has_file: bool, short: bool) -> &'static str {
    match (has_file, short) {
        (false, _) => "wanted",
        (true, true) => "cutoff_unmet",
        (true, false) => "owned",
    }
}

/// The [`Graded`] titles with any of `statuses`.
pub fn with_status(statuses: &[&str]) -> DocQuery {
    DocQuery::default().and(DocFilter::one_of("status", statuses.iter().copied()))
}

/// A [`Graded`] title's `status` field, its statuses ([`OWNED`],
/// [`COMING`], [`MISSING`]) its options.
pub fn status_field() -> palantarr_sdk::Field {
    use palantarr_sdk::{Field, FieldOption};
    let options = [
        ("owned", "Owned"),
        ("wanted", "Wanted"),
        ("downloading", "Downloading"),
        ("cutoff_unmet", "Cutoff unmet"),
        (MISSING, "Missing"),
    ];
    Field::status().with_options(options.map(|(id, label)| FieldOption::new(id).label(label)).to_vec())
}

/// The [`Graded`] titles to search for: monitored, and wanted or below
/// their cutoff.
pub fn needing_search() -> DocQuery {
    DocQuery::default()
        .and(DocFilter::eq("monitored", true))
        .and(DocFilter::one_of("status", ["wanted", "cutoff_unmet"]))
}
