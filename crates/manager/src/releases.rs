//! Releases picked from: every release the indexers have for a title, as
//! its profile judges it, and a grab of any of them, by a person
//! (`GET releases`, `POST grab`) or by a search.

use std::collections::BTreeMap;

use palantarr_sdk::{
    AppRequest, Failure, Release, ReleaseScore, ReleaseToScore,
    runtime::{Host, PluginError},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Collection, Fetched, Graded, History, Judge};

/// The screen that lists a title's releases and grabs one: a plugin serves
/// it as `releases.js`, for its own screen to import (`host.module`).
pub const UI: &str = include_str!("../ui/releases.js");

/// A release as a title's profile judges it: its score, or why it isn't
/// taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub candidate: Release,
    /// Its quality, as the quality plugin read it.
    pub quality: String,
    pub score: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected: Option<String>,
}

/// A release as a manager sees it before it's scored: how the quality
/// plugin is asked about it, and why the manager won't take it, if it won't
/// (it's another title's).
#[derive(Clone, Debug)]
pub struct Look {
    pub asked: ReleaseToScore,
    pub refused: Option<String>,
}

impl Look {
    /// `release`, asked about as it is: refused, if `refused` says why.
    pub fn of(release: &Release, refused: Option<String>) -> Self {
        Look { asked: ReleaseToScore { release: release.clone(), ..Default::default() }, refused }
    }
}

/// `looks` as a title whose grabs are `grabs` takes them, given how its
/// profile scored each (`scores`, in their order): one blocklisted, or
/// refused, isn't, whatever its score. Those taken first, best first and,
/// of equals, the one bringing most of the parts wanted; then the rest; of
/// equals, the first found.
pub fn verdicts(grabs: &crate::Grabs, looks: Vec<Look>, scores: &[ReleaseScore]) -> Vec<Judged> {
    let mut judged: Vec<(u32, Judged)> = looks
        .into_iter()
        .zip(scores)
        .map(|(look, scored)| {
            let candidate = look.asked.release;
            let rejected = match grabs.blocked(&candidate.title) {
                Some(b) if b.until.is_some() => Some(format!("not tried again yet: {}", b.reason)),
                Some(_) => Some("blocklisted".to_owned()),
                None => look.refused.or_else(|| (!scored.accepted).then(|| scored.reasons.join("; "))),
            };
            let covered = look.asked.parts.filter(|_| rejected.is_none()).map_or(0, |p| p.covered);
            (covered, Judged { candidate, quality: scored.quality.clone(), score: scored.score, rejected })
        })
        .collect();
    judged.sort_by_key(|(covered, j)| (j.rejected.is_some(), std::cmp::Reverse(j.score), std::cmp::Reverse(*covered)));
    judged.into_iter().map(|(_, j)| j).collect()
}

/// [`verdicts`], the quality plugin asked (brokered `release.score`) for
/// `media_type` under the profile `profile`, given `have` on hand (the
/// release `grabs` says it came from, if they say).
pub async fn judge(
    media_type: &str,
    profile: Option<&str>,
    have: Option<&str>,
    grabs: &crate::Grabs,
    looks: Vec<Look>,
) -> Result<Vec<Judged>, PluginError> {
    if looks.is_empty() {
        return Ok(vec![]);
    }
    let asked = looks.iter().map(|l| l.asked.clone()).collect();
    let scored = Judge::new(media_type).score(profile, have, grabs.imported_name(), asked).await?;
    Ok(verdicts(grabs, looks, &scored.scores))
}

/// `candidates` as `title` takes them ([`verdicts`]), given how its
/// profile scored each (`scores`, in their order).
pub fn verdicts_for<T: Graded>(title: &T, candidates: &[Release], scores: &[ReleaseScore]) -> Vec<Judged> {
    verdicts(title.grabs(), title.looks(candidates), scores)
}

/// `candidates` as `title` takes them, scored by the quality plugin under
/// its profile: one with a file takes only a better quality.
pub async fn judged<T: Graded>(title: &T, candidates: &[Release]) -> Result<Vec<Judged>, PluginError> {
    judge(T::MEDIA_TYPE, title.profile(), title.on_hand(), title.grabs(), title.looks(candidates)).await
}

/// Whether `release` is the title of catalogue ids `title_ids`, by ids:
/// its indexer's, where they share a catalogue with the title, else those
/// its name carries (`named`). None when neither shares one: its name
/// decides.
pub fn by_ids(
    title_ids: &BTreeMap<String, String>,
    release: &Release,
    named: &BTreeMap<String, String>,
) -> Option<bool> {
    let agree = palantarr_titles::ids::agree;
    agree(title_ids, &release.external_ids).or_else(|| agree(title_ids, named))
}

/// Whether any of `judged` is taken.
pub fn any_taken(judged: &[Judged]) -> bool {
    judged.iter().any(|j| j.rejected.is_none())
}

/// Another search's releases (`more`) and failed indexers (`failed`),
/// added to those found already: each once, a release by its name.
pub fn gather(candidates: &mut Vec<Release>, failures: &mut Vec<Failure>, more: Vec<Release>, failed: Vec<Failure>) {
    for r in more {
        if !candidates.iter().any(|c| c.title == r.title) {
            candidates.push(r);
        }
    }
    for f in failed {
        if !failures.contains(&f) {
            failures.push(f);
        }
    }
}

/// What a search for one title found: each release judged, and the
/// indexers that didn't answer, those not set up among them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReleaseSearch {
    pub releases: Vec<Judged>,
    pub failures: Vec<Failure>,
}

impl ReleaseSearch {
    /// The indexers that failed or were held, when no release found is
    /// taken: what left it with nothing, if anything did. One not set up
    /// did neither.
    pub fn unanswered(&self) -> Vec<Failure> {
        match any_taken(&self.releases) {
            true => vec![],
            false => crate::catalogue::set_up(&self.failures).cloned().collect(),
        }
    }
}

/// What a search's grab came to: the release picked, if one was, and why
/// it wasn't handed off, if it wasn't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grab {
    pub picked: Option<Judged>,
    pub failed: Option<String>,
}

impl Grab {
    /// Whether the release picked was handed off.
    pub fn handed(&self) -> bool {
        self.picked.is_some() && self.failed.is_none()
    }
}

/// The best release `found` that's taken, not yet handed off. With none,
/// the search failed if it did or an indexer didn't answer: nothing found
/// is only nothing found if every one did.
pub fn best(found: Result<ReleaseSearch, PluginError>) -> Grab {
    let found = match found {
        Ok(found) => found,
        Err(e) => return Grab { picked: None, failed: Some(format!("Search failed: {e}")) },
    };
    let unanswered = found.unanswered();
    let failed = (!unanswered.is_empty()).then(|| format!("Search failed: {}", crate::joined(&unanswered)));
    let picked = found.releases.into_iter().find(|j| j.rejected.is_none());
    Grab { picked, failed }
}

/// A person's pick: the release, for the title `id`.
#[derive(Clone, Debug, Deserialize)]
pub struct Pick {
    pub id: String,
    pub release: Release,
}

/// The app's routes for picking a release, for someone who manages
/// plugins: `GET releases?id=` (the query's other parameters, a part of the
/// title, passed on) answers what `search` found; `POST grab`
/// (`{"id", "release"}`) whether `grab` handed it off. `None` for another
/// route.
pub async fn route<S, SF, G, GF>(request: &AppRequest, search: S, grab: G) -> Option<Result<Value, PluginError>>
where
    S: FnOnce(Host, String, BTreeMap<String, String>) -> SF,
    SF: Future<Output = Result<ReleaseSearch, PluginError>>,
    G: FnOnce(Host, Pick) -> GF,
    GF: Future<Output = Result<bool, PluginError>>,
{
    let routed = match (request.method.to_ascii_uppercase().as_str(), request.path.trim_matches('/')) {
        ("GET", "releases") => Route::Releases,
        ("POST", "grab") => Route::Grab,
        _ => return None,
    };
    Some(routed.answer(request, search, grab).await)
}

enum Route {
    Releases,
    Grab,
}

impl Route {
    async fn answer<S, SF, G, GF>(self, request: &AppRequest, search: S, grab: G) -> Result<Value, PluginError>
    where
        S: FnOnce(Host, String, BTreeMap<String, String>) -> SF,
        SF: Future<Output = Result<ReleaseSearch, PluginError>>,
        G: FnOnce(Host, Pick) -> GF,
        GF: Future<Output = Result<bool, PluginError>>,
    {
        palantarr_sdk::runtime::require("manage_plugins")?;
        let host = crate::served()?;
        match self {
            Route::Releases => {
                let mut query = request.query.clone();
                let id = query.remove("id").unwrap_or_default();
                let found = search(host, id, query).await?;
                serde_json::to_value(found).map_err(|e| PluginError::Upstream(e.to_string()))
            }
            Route::Grab => {
                let pick: Pick = serde_json::from_value(request.body.clone().unwrap_or_default())
                    .map_err(|e| PluginError::BadRequest(format!("invalid grab payload: {e}")))?;
                Ok(json!({ "grabbed": grab(host, pick).await? }))
            }
        }
    }
}

/// A number the query names (`name`, e.g. a season), if it names one.
pub fn number(query: &BTreeMap<String, String>, name: &str) -> Result<Option<u32>, PluginError> {
    match query.get(name).map(|v| v.trim()).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) => v.parse().map(Some).map_err(|_| PluginError::BadRequest(format!("{name} {v:?} is not a number"))),
    }
}

impl<T: Fetched> Collection<T> {
    /// Hands `release` to a download client for `title` and keeps it as
    /// being fetched, in `history` too (`how` it was picked, `quality` as
    /// handed): whether it was. A hand-off that fails is recorded there.
    pub async fn grab(
        &self,
        host: &Host,
        history: &History,
        title: &mut T,
        release: &Release,
        quality: Option<String>,
        how: &str,
    ) -> Result<bool, PluginError> {
        let handed = self.hand(host, history, title, release, quality, how).await?;
        if let Err(why) = &handed {
            history.record_failure(title.name(), why.clone()).await;
        }
        Ok(handed.is_ok())
    }

    /// [`Self::grab`]s for `title` the [`best`] release `found`, the part
    /// of it searched for, or where it was found, `part` (e.g. a season):
    /// what came of it. A search or hand-off that failed is recorded in
    /// `history`, after the part.
    pub async fn grab_best(
        &self,
        host: &Host,
        history: &History,
        title: &mut T,
        part: Option<&str>,
        found: Result<ReleaseSearch, PluginError>,
    ) -> Result<Grab, PluginError> {
        let mut grab = best(found);
        if let Some(picked) = &grab.picked {
            let how = match part {
                Some(part) => format!("{part}, score {}", picked.score),
                None => format!("score {}", picked.score),
            };
            let quality = Some(picked.quality.clone());
            grab.failed = self.hand(host, history, title, &picked.candidate, quality, &how).await?.err();
        }
        if let Some(why) = &grab.failed {
            history.record_failure(title.name(), after(part, why)).await;
        }
        Ok(grab)
    }

    /// [`Self::grab`], a failed hand-off not recorded: why it failed.
    async fn hand(
        &self,
        host: &Host,
        history: &History,
        title: &mut T,
        release: &Release,
        quality: Option<String>,
        how: &str,
    ) -> Result<Result<(), String>, PluginError> {
        // Never twice at once, nor again while it's being fetched, however
        // stale the copy of the title asking (a search running beside
        // another, an event heard twice).
        let being_fetched = || Ok(Err(format!("{} is already being fetched", release.title)));
        let Some(_handing) = Handing::claim(host.server(), T::COLLECTION, title.key(), &release.title) else {
            return being_fetched();
        };
        let from = palantarr_sdk::FileRelease {
            name: release.title.clone(),
            indexer: Some(release.indexer.trim()).filter(|i| !i.is_empty()).map(str::to_owned),
            quality: quality.clone(),
            external_ids: release.external_ids.clone(),
            grabbed_at: Some(chrono::Utc::now().to_rfc3339()),
            imported_at: None,
        };
        // Kept as being fetched before it's handed off: a client that has
        // it already finishes it, and it's heard, before the hand-off
        // returns.
        if !self.fetching_from(title, from).await? {
            return being_fetched();
        }
        let seed_goal = crate::seed::read(&palantarr_sdk::runtime::settings());
        let handed = crate::hand_off(
            host,
            T::MEDIA_TYPE,
            release,
            title.key(),
            T::CATEGORY,
            quality.clone(),
            seed_goal.as_ref(),
        )
        .await;
        if let Err(why) = handed {
            self.not_fetching(title, &release.title).await?;
            return Ok(Err(why));
        }
        history.append("grabbed", title.name(), quality, Some(format!("Grabbed {} ({how})", release.title))).await;
        Ok(Ok(()))
    }

    /// `title` kept as fetching the release `from` names, onto the title
    /// as it's kept now: what was written since this copy was read (an
    /// import finishing beside the search) stays, and the copy learns it.
    /// False, nothing written, if it's fetching that release already.
    async fn fetching_from(&self, title: &mut T, from: palantarr_sdk::FileRelease) -> Result<bool, PluginError> {
        let _held = self.held_as_kept(title).await?;
        let already = title.grabs().grabbed.contains(&from.name);
        title.grabs_mut().grabbed_from(from);
        title.fetching();
        if !already {
            self.put(title).await?;
        }
        Ok(!already)
    }

    /// `title`, held ([`Self::held`]) and read again as it's kept now.
    pub(crate) async fn held_as_kept(&self, title: &mut T) -> Result<crate::Held, PluginError> {
        let held = self.held(title.key()).await?;
        if let Some(kept) = self.get(title.key()).await? {
            *title = kept;
        }
        Ok(held)
    }

    /// `title` no longer fetching `release`, its hand-off failed, onto the
    /// title as it's kept now ([`Self::fetching_from`]): stopped, if it
    /// fetches nothing else.
    async fn not_fetching(&self, title: &mut T, release: &str) -> Result<(), PluginError> {
        let _held = self.held_as_kept(title).await?;
        title.grabs_mut().let_go(release);
        if title.grabs().grabbed.is_empty() {
            title.stopped();
        }
        self.put(title).await
    }

    /// [`Self::grab`]s `release` for the title `id`, as a person picked it:
    /// whatever its profile would say.
    pub async fn grab_picked(
        &self,
        host: &Host,
        history: &History,
        id: &str,
        release: &Release,
        quality: Option<String>,
    ) -> Result<bool, PluginError> {
        let mut title = self.kept(id).await?;
        self.grab(host, history, &mut title, release, quality, "picked by hand").await
    }

    /// The title kept as `id`; a bad request if there's none.
    pub async fn kept(&self, id: &str) -> Result<T, PluginError> {
        self.get(id).await?.ok_or_else(|| PluginError::BadRequest(format!("no {} {id}", T::MEDIA_TYPE)))
    }
}

/// A release being handed off for a title, in this process: held until the
/// hand-off is over. A title is the store's it's kept in, so the claim is
/// the server's too: another server's title of the same key is another.
struct Handing(String);

static HANDING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

impl Handing {
    /// `release`, for the title `key` in `collection` on `server`; none if
    /// it's being handed off already.
    fn claim(server: &str, collection: &str, key: &str, release: &str) -> Option<Self> {
        let at = format!("{server}\0{collection}\0{key}\0{release}");
        let mut handing = HANDING.lock().unwrap_or_else(|e| e.into_inner());
        handing.insert(at.clone()).then(|| Handing(at))
    }
}

impl Drop for Handing {
    fn drop(&mut self) {
        HANDING.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// `why`, after the `part` it's about, if it's about one.
fn after(part: Option<&str>, why: &str) -> String {
    match part {
        Some(part) => format!("{part}: {why}"),
        None => why.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_indexers_ids_decide_where_they_share_a_catalogue_with_the_title() {
        let ids = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs.iter().map(|(s, i)| ((*s).to_owned(), (*i).to_owned())).collect()
        };
        let title = ids(&[("tmdb", "949"), ("imdb", "tt0113277")]);
        let release = |pairs: &[(&str, &str)]| Release { external_ids: ids(pairs), ..Default::default() };
        assert_eq!(by_ids(&title, &release(&[("tmdb", "949")]), &ids(&[])), Some(true));
        assert_eq!(by_ids(&title, &release(&[("imdb", "tt0000001")]), &ids(&[])), Some(false));
        // Over the ids its name carries.
        assert_eq!(by_ids(&title, &release(&[("tmdb", "949")]), &ids(&[("tmdb", "1")])), Some(true));
        assert_eq!(by_ids(&title, &release(&[("tmdb", "1")]), &ids(&[("tmdb", "949")])), Some(false));
        // A catalogue the title lacks is passed over: its name's ids, else nothing.
        assert_eq!(by_ids(&title, &release(&[("tvdb", "5")]), &ids(&[("tmdb", "1")])), Some(false));
        assert_eq!(by_ids(&title, &release(&[("tvdb", "5")]), &ids(&[])), None);
    }

    #[test]
    fn a_hand_off_is_claimed_once_per_server_not_once_per_process() {
        let held = Handing::claim("http://server-a", "films", "tmdb-1", "Some.Film.2001.1080p");
        assert!(held.is_some());
        assert!(Handing::claim("http://server-a", "films", "tmdb-1", "Some.Film.2001.1080p").is_none());
        // Another server's store, its own title of the same id: its own claim.
        assert!(Handing::claim("http://server-b", "films", "tmdb-1", "Some.Film.2001.1080p").is_some());
        drop(held);
        assert!(Handing::claim("http://server-a", "films", "tmdb-1", "Some.Film.2001.1080p").is_some());
    }
}
