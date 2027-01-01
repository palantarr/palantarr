//! What a title is fetched from, and what it never will be again.

use std::{collections::BTreeMap, path::Path};

use chrono::{DateTime, SecondsFormat, Utc};
use palantarr_sdk::{DocFilter, DocQuery, Download, PluginEvent, runtime::PluginError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Collection, History, Keyed, download_path, downloaded, gone_wrong, indexers::back_off, remote};

/// How long a grabbed release may be missing from every client's queue
/// before it's let go ([`Collection::gone_from_clients`]): a client may
/// list a download a little after taking it.
const GONE_AFTER_MINUTES: i64 = 10;

/// What a manager does with a finished download of its own
/// ([`Collection::to_import`]).
#[derive(Debug)]
pub enum Finished<T> {
    /// Nothing: it's another's, it names no files, or no title is
    /// fetching it.
    Nothing,
    /// Imports it: its path as the manager sees it.
    Import(Box<Download>),
    /// Searches again for the title it was for: it can't be imported,
    /// and its release is blocklisted.
    SearchAgain(T),
}

/// A release a title won't be grabbed from again, or not for a while, and
/// why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    /// The release's name, as its indexer gave it.
    pub release: String,
    pub reason: String,
    pub at: String,
    /// It may be grabbed again from then: its source was away, and nothing
    /// is known against it. None, it never is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<DateTime<Utc>>,
    /// The downloads of it whose failing was handled (client and its id),
    /// so a failure heard again isn't handled again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downloads: Vec<String>,
}

/// What a title is being fetched from, and what it never will be again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grabs {
    /// Releases handed to a download client, until they're imported or fail.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grabbed: Vec<String>,
    /// What's known of each release in `grabbed`: where it was found, its
    /// quality, when it was grabbed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grabbed_from: Vec<palantarr_sdk::FileRelease>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocklist: Vec<Blocked>,
    /// The release its file came from, when that's known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<palantarr_sdk::FileRelease>,
    /// The name its file had where it was imported from: a download stays
    /// there while it seeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_as: Option<String>,
    /// Its file was picked for it by a person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub picked: bool,
}

impl Grabs {
    /// Whether `release` is on the blocklist, for good or for now.
    pub fn blocks(&self, release: &str) -> bool {
        self.blocked(release).is_some()
    }

    /// `release` as the blocklist has it now.
    pub fn blocked(&self, release: &str) -> Option<&Blocked> {
        let now = Utc::now();
        self.blocklist.iter().find(|b| b.release == release && b.until.is_none_or(|until| until > now))
    }

    /// When the first release blocked only for now may be grabbed again.
    pub fn next_unblocked(&self) -> Option<DateTime<Utc>> {
        let now = Utc::now();
        self.blocklist.iter().filter_map(|b| b.until).filter(|until| *until > now).min()
    }

    /// `release` was handed to a download client.
    pub fn grabbed(&mut self, release: &str) {
        self.grabbed_from(palantarr_sdk::FileRelease::named(release));
    }

    /// The release `from` names was handed to a download client, and
    /// what's known of it.
    pub fn grabbed_from(&mut self, from: palantarr_sdk::FileRelease) {
        if !self.grabbed.contains(&from.name) {
            self.grabbed.push(from.name.clone());
            self.grabbed_from.push(from);
        }
    }

    /// The name of the release its file came from, when that's known.
    pub fn imported_name(&self) -> Option<&str> {
        self.imported.as_ref().map(|r| r.name.as_str())
    }

    /// The ids its art is asked for by ([`crate::art::fetch`]) as its file
    /// is imported: its `own`, then those its release goes by, when it's
    /// fetching that one alone.
    pub fn art_ids(&self, own: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut ids = own.clone();
        if let [only] = self.grabbed_from.as_slice() {
            for (scheme, id) in &only.external_ids {
                ids.entry(scheme.clone()).or_insert_with(|| id.clone());
            }
        }
        ids
    }

    /// `release` arrived (or `None`: whatever was being fetched did, the
    /// one release if there was one), imported now.
    pub fn arrived(&mut self, release: Option<&str>) {
        let name = match (release, self.grabbed.as_slice()) {
            (Some(r), _) => Some(r.to_owned()),
            (None, [only]) => Some(only.clone()),
            (None, _) => None,
        };
        self.imported = name.map(|n| palantarr_sdk::FileRelease {
            imported_at: Some(Utc::now().to_rfc3339()),
            ..self
                .grabbed_from
                .iter()
                .find(|r| r.name == n)
                .cloned()
                .unwrap_or_else(|| palantarr_sdk::FileRelease::named(n))
        });
        self.grabbed.retain(|g| release.is_some_and(|r| r != g));
        self.forget_gone();
    }

    /// As a scan finds its file held: nothing being fetched, the blocklist
    /// kept, and where its file came from while it's the `same_file`.
    pub fn held(self, same_file: bool) -> Self {
        Grabs {
            blocklist: self.blocklist,
            imported: self.imported.filter(|_| same_file),
            came_as: self.came_as.filter(|_| same_file),
            picked: self.picked && same_file,
            ..Default::default()
        }
    }

    /// Stops fetching `release` without blocklisting it: its download is
    /// gone.
    pub fn let_go(&mut self, release: &str) {
        self.grabbed.retain(|g| g != release);
        self.forget_gone();
    }

    /// Only what's known of the releases still being fetched.
    fn forget_gone(&mut self) {
        let grabbed = &self.grabbed;
        self.grabbed_from.retain(|r| grabbed.contains(&r.name));
    }

    /// Puts `release` on the blocklist (once), and stops fetching it:
    /// whether it was being fetched.
    pub fn block(&mut self, release: &str, reason: &str) -> bool {
        self.failed(release, reason, None, false)
    }

    /// Whether the failing of `download` (client and its id) was handled.
    pub fn handled(&self, download: &str) -> bool {
        self.blocklist.iter().any(|b| b.downloads.iter().any(|d| d == download))
    }

    /// [`Self::block`], `download` (client and its id) having failed, if
    /// it's known. Its source `away`, the release is blocked only for now:
    /// longer each time it fails so ([`back_off`]).
    pub fn failed(&mut self, release: &str, reason: &str, download: Option<&str>, away: bool) -> bool {
        let entry = match self.blocklist.iter().position(|b| b.release == release) {
            Some(at) => &mut self.blocklist[at],
            None => {
                self.blocklist.push(Blocked {
                    release: release.into(),
                    reason: reason.into(),
                    at: Utc::now().to_rfc3339(),
                    until: away.then(Utc::now),
                    downloads: vec![],
                });
                self.blocklist.last_mut().expect("just pushed")
            }
        };
        if let Some(d) = download.filter(|d| !entry.downloads.iter().any(|known| known == d)) {
            entry.downloads.push(d.into());
        }
        // One blocked for good stays so.
        if entry.until.is_some() {
            let times = u32::try_from(entry.downloads.len()).unwrap_or(u32::MAX);
            entry.until = away.then(|| Utc::now() + back_off(times));
            entry.reason = reason.into();
        }
        let was = self.grabbed.iter().any(|g| g == release);
        self.grabbed.retain(|g| g != release);
        self.forget_gone();
        was
    }
}

/// A title a manager fetches.
pub trait Fetched: Keyed {
    /// Its name, for its history.
    fn name(&self) -> &str;
    fn grabs(&self) -> &Grabs;
    fn grabs_mut(&mut self) -> &mut Grabs;
    /// Nothing is being fetched for it any more.
    fn stopped(&mut self);
    /// A release is being fetched for it.
    fn fetching(&mut self);
    /// Its media type.
    const MEDIA_TYPE: &'static str;
    /// The download category its releases are handed off under: its
    /// manager's folder name ([`Configured::FOLDER`](crate::Configured)),
    /// as `downloadsRoot`'s default is, so a client filing downloads by
    /// category under `/media/downloads` saves them where it imports from.
    const CATEGORY: &'static str;
    /// The field of its record [`Grabs::grabbed`] is kept in (its
    /// `Grabs` flattened in).
    const GRABBED_FIELD: &'static str = "grabbed";
}

impl<T: Fetched> Collection<T> {
    /// A download of its manager's ([`gone_wrong`]) that failed or stalled
    /// (`event`): the title it was for ([`Self::fetched_by`]) has the
    /// release blocklisted ([`Self::download_failed`]). That title, to
    /// search again; none if the event isn't one, names no title kept, or
    /// is about a download whose failing was handled already.
    pub async fn went_wrong(&self, history: &History, event: &PluginEvent) -> Result<Option<T>, PluginError> {
        let Some(d) = gone_wrong(event, T::MEDIA_TYPE, T::CATEGORY) else { return Ok(None) };
        let Some(title) = self.fetched_by(&d).await? else { return Ok(None) };
        let reason = d.error.clone().unwrap_or_else(|| event.kind.clone());
        self.download_failed(history, title, &event.plugin, &d, &reason).await
    }

    /// What finished download `d` of its manager's, reported by plugin
    /// `client`, comes to: nothing when it's [`Self::anothers`] or names no
    /// files; imported, its path as the manager sees it (by `client`'s
    /// mapping, inside `downloads_root` or a mapping's folder) holding a
    /// file it `imports`; else it can't be imported, and the title fetching
    /// it is searched for again ([`Self::unimported`]).
    pub async fn to_import(
        &self,
        history: &History,
        remote: &remote::RemotePaths,
        downloads_root: &str,
        imports: impl Fn(&Path) -> bool + Send + 'static,
        client: &str,
        d: Download,
    ) -> Result<Finished<T>, PluginError> {
        if self.anothers(&d).await? || download_path(&d).is_none() {
            return Ok(Finished::Nothing);
        }
        let why = match remote.arrived(d.clone(), &[client], Some(downloads_root)).await {
            Ok(here) => match nothing_in(&here, imports).await? {
                None => return Ok(Finished::Import(Box::new(here))),
                Some(why) => why,
            },
            Err(why) => why,
        };
        Ok(match self.unimported(history, client, &d, &why).await? {
            Some(title) => Finished::SearchAgain(title),
            None => Finished::Nothing,
        })
    }

    /// Finished download `d`, reported by plugin `client`, that can't be
    /// imported (`why`): the title fetching it ([`Self::fetched_by`],
    /// fetching something) has the release blocklisted
    /// ([`Self::download_failed`]), to search again. With no title fetching
    /// it, why is said in its history.
    pub async fn unimported(
        &self,
        history: &History,
        client: &str,
        d: &Download,
        why: &str,
    ) -> Result<Option<T>, PluginError> {
        match self.fetched_by(d).await?.filter(|t| !t.grabs().grabbed.is_empty()) {
            Some(title) => {
                let reason = format!("finished, but not imported: {why}");
                self.download_failed(history, title, client, d, &reason).await
            }
            None => {
                history.record_failure(&d.title, format!("not imported: {why}")).await;
                Ok(None)
            }
        }
    }

    /// The completed downloads in `queue` (each with its `client`) whose
    /// titles are fetching them by name and were never told they ended:
    /// each to import as its `download.completed` would be.
    pub async fn finished_unheard(&self, queue: &[Download]) -> Result<Vec<Download>, PluginError> {
        let fetching = self.fetching().await?;
        let fetched = |d: &Download| fetching.iter().any(|t| t.grabs().grabbed.contains(&d.title));
        Ok(queue
            .iter()
            .filter(|d| d.status == "completed" && d.is_for(T::MEDIA_TYPE, T::CATEGORY) && fetched(d))
            .cloned()
            .collect())
    }

    /// Lets go of each release grabbed before `now` less a grace period
    /// that no download in `queue` (every client's) is, by its name or, it
    /// named otherwise, its title's id: gone from its client, in its
    /// title's history; a title with nothing left being fetched stops. Not
    /// blocklisted: a search may grab it again. How many were let go.
    pub async fn gone_from_clients(
        &self,
        history: &History,
        queue: &[Download],
        now: DateTime<Utc>,
    ) -> Result<usize, PluginError> {
        let before = now - chrono::Duration::minutes(GONE_AFTER_MINUTES);
        let mut gone = 0;
        for mut title in self.fetching().await? {
            let _held = self.held_as_kept(&mut title).await?;
            let grabs = title.grabs();
            let named = |r: &str| queue.iter().any(|d| d.title == r);
            let unnamed =
                queue.iter().any(|d| d.item_id.as_deref() == Some(title.key()) && !grabs.grabbed.contains(&d.title));
            let left: Vec<String> = grabs
                .grabbed_from
                .iter()
                .filter(|r| !named(&r.name) && !unnamed && grabbed_before(r, before))
                .map(|r| r.name.clone())
                .collect();
            if left.is_empty() {
                continue;
            }
            for release in &left {
                title.grabs_mut().let_go(release);
                history.record_failure(title.name(), format!("{release}: gone from its download client")).await;
            }
            if title.grabs().grabbed.is_empty() {
                title.stopped();
            }
            self.put(&title).await?;
            gone += left.len();
        }
        Ok(gone)
    }

    /// Its titles fetching something.
    async fn fetching(&self) -> Result<Vec<T>, PluginError> {
        Ok(self.list().await?.into_iter().filter(|t| !t.grabs().grabbed.is_empty()).collect())
    }

    /// The title download `d` is for: the one its client names, else the
    /// one fetching it by name (named by an id it isn't kept by: the one a
    /// request asked by).
    async fn fetched_by(&self, d: &Download) -> Result<Option<T>, PluginError> {
        if let Some(id) = &d.item_id
            && let Some(title) = self.get(id).await?
        {
            return Ok(Some(title));
        }
        self.first(DocQuery::default().and(DocFilter::has(T::GRABBED_FIELD, d.title.as_str()))).await
    }

    /// `title`'s download `d`, reported by plugin `client`, failed
    /// (`reason`): the release blocklisted, for now if its source was away,
    /// in its history too; the release is the one its client names, else
    /// the one being fetched.
    /// The title; none if this download's failing was handled already (an
    /// event delivered again, or a download that stalled and then failed).
    async fn download_failed(
        &self,
        history: &History,
        mut title: T,
        client: &str,
        d: &Download,
        reason: &str,
    ) -> Result<Option<T>, PluginError> {
        // As it's kept now: others of its downloads may be failing beside
        // this one.
        let _held = self.held_as_kept(&mut title).await?;
        let download = (!d.id.trim().is_empty()).then(|| format!("{client}/{}", d.id));
        if download.as_deref().is_some_and(|d| title.grabs().handled(d)) {
            return Ok(None);
        }
        let release = match title.grabs().grabbed.as_slice() {
            [only] if !title.grabs().grabbed.contains(&d.title) => only.clone(),
            _ => d.title.clone(),
        };
        title.grabs_mut().failed(&release, reason, download.as_deref(), d.source_away);
        self.blocked(&mut title).await?;
        let then = match title.grabs().blocked(&release).and_then(|b| b.until) {
            Some(until) => format!("not tried again until {}", until.to_rfc3339_opts(SecondsFormat::Secs, true)),
            None => "blocklisted".into(),
        };
        history.record_failure(title.name(), format!("{release}: {reason}; {then}")).await;
        Ok(Some(title))
    }

    /// Whether finished download `d` is another plugin's: it names a title
    /// (`item_id`) not kept here, from a release not grabbed here. Another's
    /// isn't imported on its event: the plugin that started it hands it
    /// over (`download.import`) if it wants it imported.
    pub async fn anothers(&self, d: &Download) -> Result<bool, PluginError> {
        let Some(id) = &d.item_id else { return Ok(false) };
        if self.get(id).await?.is_some() {
            return Ok(false);
        }
        let grabbed = DocQuery::default().and(DocFilter::has(T::GRABBED_FIELD, d.title.as_str()));
        Ok(self.first(grabbed).await?.is_none())
    }

    /// A problem reported with `title`'s file (`why`): the release it came
    /// from, if known, is blocklisted, in its history too, so searching
    /// again finds another.
    pub async fn reported(&self, history: &History, title: &mut T, why: &str) -> Result<(), PluginError> {
        let Some(release) = title.grabs().imported_name().map(str::to_owned) else { return Ok(()) };
        self.block(title, &release, why).await?;
        history.record_failure(title.name(), format!("{release}: {why}; blocklisted")).await;
        Ok(())
    }

    /// Blocklists `release` for `title` (`reason` says why) and keeps it:
    /// whether it was being fetched, so there's another to search for.
    pub async fn block(&self, title: &mut T, release: &str, reason: &str) -> Result<bool, PluginError> {
        let _held = self.held_as_kept(title).await?;
        let was = title.grabs_mut().block(release, reason);
        self.blocked(title).await?;
        Ok(was)
    }

    /// Blocklists by hand what `payload` asks (`POST blocklist`: `{id,
    /// release, reason}`), in `history` too: the title, and whether the
    /// release was being fetched ([`Self::block`]).
    pub async fn block_asked(&self, history: &History, payload: Option<Value>) -> Result<(T, bool), PluginError> {
        #[derive(Deserialize)]
        struct Asked {
            id: String,
            release: String,
            #[serde(default)]
            reason: String,
        }
        let asked: Asked = serde_json::from_value(payload.unwrap_or_default())
            .map_err(|e| PluginError::BadRequest(format!("invalid blocklist payload: {e}")))?;
        let release = asked.release.trim();
        if release.is_empty() {
            return Err(PluginError::BadRequest("no release to blocklist".into()));
        }
        let Some(mut title) = self.get(&asked.id).await? else {
            return Err(PluginError::BadRequest(format!("no title {:?}", asked.id)));
        };
        let reason = Some(asked.reason.trim()).filter(|r| !r.is_empty()).unwrap_or("blocklisted by hand");
        let was = self.block(&mut title, release, reason).await?;
        history.record_failure(title.name(), format!("{release}: {reason}; blocklisted")).await;
        Ok((title, was))
    }

    /// Keeps `title`, held, one of its releases just blocklisted: stopped,
    /// if it fetches nothing else.
    async fn blocked(&self, title: &mut T) -> Result<(), PluginError> {
        if title.grabs().grabbed.is_empty() {
            title.stopped();
        }
        self.put(title).await
    }
}

/// Why finished download `d` (its path as the manager sees it) can't be
/// imported: nothing is there, or nothing there it `imports`. None, it
/// can.
async fn nothing_in(
    d: &Download,
    imports: impl Fn(&Path) -> bool + Send + 'static,
) -> Result<Option<String>, PluginError> {
    let Some(path) = download_path(d) else { return Ok(None) };
    let at = path.clone();
    if !crate::off_runtime(move || at.exists()).await? {
        return Ok(Some(format!("{} isn't there", path.display())));
    }
    let found = downloaded(&path, imports).await?;
    Ok(found.is_empty().then(|| format!("{} holds no file it imports", path.display())))
}

/// Whether `release` was grabbed before `before` (or when isn't known).
fn grabbed_before(release: &palantarr_sdk::FileRelease, before: DateTime<Utc>) -> bool {
    release.grabbed_at.as_deref().and_then(|at| DateTime::parse_from_rfc3339(at).ok()).is_none_or(|at| at < before)
}
