//! What waits in the downloads folder, as a scan imports it: the best file
//! for a title wanted, and in a held file's place only an upgrade of it by
//! the title's own profile.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use palantarr_sdk::{Release, ReleaseScore, ReleaseToScore, answering::Patience, runtime::PluginError};
use palantarr_titles::quality::{ParsedQuality, parse_quality};

use crate::{
    Collection, Graded, Judge, Keeper, MISSING, OWNED, Requestable, Says, ScanSummary, Whose, any_of, ask_which,
    extras::without_extras,
};

/// What's on hand, as its profile is asked about it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OnHand {
    pub quality: Option<String>,
    /// The name of the release it came from, when it's known.
    pub release: Option<String>,
    /// A person picked it: a scan leaves it, whatever's waiting.
    pub picked: bool,
}

/// A file in the downloads folder, as a title's profile is asked about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub path: PathBuf,
    /// The release its name, or its folder's, says it is.
    release: String,
    /// Its quality, as an import would record it.
    quality: String,
}

impl Arrival {
    /// The file at `path` under `downloads`, of `quality` as read. Its
    /// release is the nearest name that says a quality: its own, else a
    /// folder's; its own when none does.
    pub fn new(downloads: &Path, path: PathBuf, quality: &ParsedQuality) -> Self {
        let own = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let folders = path.ancestors().skip(1).take_while(|dir| *dir != downloads);
        let release = std::iter::once(own.clone())
            .chain(folders.filter_map(|dir| Some(dir.file_name()?.to_string_lossy().into_owned())))
            .find(|name| parse_quality(name).named().is_some())
            .unwrap_or(own);
        Self { path, release, quality: quality.label() }
    }

    fn to_score(&self) -> ReleaseToScore {
        ReleaseToScore {
            release: Release { title: self.release.clone(), ..Default::default() },
            file_quality: Some(self.quality.clone()),
            ..Default::default()
        }
    }
}

/// What a scan does with the files waiting for a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Imports this one.
    Take(usize),
    /// Imports none: why, for each.
    Leave(Vec<String>),
}

impl Choice {
    /// `taken`, if there is one; else each left, for its `why`.
    fn of(taken: Option<usize>, why: impl FnOnce() -> Vec<String>) -> Self {
        taken.map_or_else(|| Choice::Leave(why()), Choice::Take)
    }
}

impl Judge {
    /// Which of `waiting` a scan imports for a title of the profile
    /// `named` with `have` on hand: while that's below the profile's
    /// cutoff, the best the profile takes over it. With nothing on hand,
    /// the best there is, whatever the profile makes of it; one alone is
    /// taken unasked.
    pub async fn choose(
        &mut self,
        named: Option<&str>,
        have: Option<OnHand>,
        waiting: &[Arrival],
    ) -> Result<Choice, PluginError> {
        let asked = || waiting.iter().map(Arrival::to_score).collect::<Vec<_>>();
        if have.as_ref().is_some_and(|h| h.picked) {
            return Ok(Choice::Leave(vec!["the file here was picked by a person".into(); waiting.len()]));
        }
        let as_taken = |i: usize| OnHand { quality: Some(waiting[i].quality.clone()), ..Default::default() };
        let (mut taken, mut have) = match (have, waiting.len()) {
            (_, 0) => return Ok(Choice::Leave(vec![])),
            (None, 1) => return Ok(Choice::Take(0)),
            (Some(have), _) => (None, have),
            (None, _) => {
                let scores = self.score(named, None, None, asked()).await?.scores;
                let first = best_scored(&scores).unwrap_or_else(|| best_named(waiting));
                (Some(first), as_taken(first))
            }
        };
        // An upgrade of the one taken is taken in its place, so the next
        // scan has none to find. Each is one more of those waiting.
        for _ in waiting {
            let (quality, release) = (have.quality.as_deref(), have.release.as_deref());
            if self.known_for(named, None, quality, release).await?.1 {
                let known = quality.filter(|q| parse_quality(q).named().is_some());
                let what = known.unwrap_or("a file of no known quality");
                let why = format!("{what} is here already, and enough for its profile");
                return Ok(Choice::of(taken, || vec![why; waiting.len()]));
            }
            let scores = self.score(named, quality, release, asked()).await?.scores;
            let Some(better) = best_scored(&scores) else {
                return Ok(Choice::of(taken, || scores.into_iter().map(|s| s.reasons.join("; ")).collect()));
            };
            taken = Some(better);
            have = as_taken(better);
        }
        Ok(Choice::of(taken, Vec::new))
    }
}

/// The one of `scores` accepted that scores the most; of equals, the first.
fn best_scored(scores: &[ReleaseScore]) -> Option<usize> {
    let accepted = scores.iter().enumerate().filter(|(_, s)| s.accepted);
    accepted.min_by_key(|(_, s)| std::cmp::Reverse(s.score)).map(|(i, _)| i)
}

/// The one of `waiting` of the best quality; of equals, the first.
fn best_named(waiting: &[Arrival]) -> usize {
    let ranks = waiting.iter().map(|a| parse_quality(&a.quality).rank());
    ranks.enumerate().min_by_key(|(_, rank)| std::cmp::Reverse(*rank)).map_or(0, |(i, _)| i)
}

/// A manager's downloads folder, as a scan finds it.
#[derive(Clone, Debug)]
pub struct Downloads<'a> {
    root: &'a Path,
    files: Vec<PathBuf>,
}

impl<'a> Downloads<'a> {
    /// The files under `root` that `wanted` takes, in order, but for the
    /// extras a download brought with its title; none when
    /// there's no such folder. A folder that can't be read is one of the
    /// scan's `failures`.
    pub async fn under(
        root: &'a str,
        wanted: impl Fn(&Path) -> bool + Send + 'static,
        failures: &mut Vec<String>,
    ) -> Self {
        let root = Path::new(root);
        let at = root.to_path_buf();
        let patience = Patience::default();
        let listed = patience.with(root, async {
            match crate::off_runtime(move || at.is_dir()).await {
                Ok(true) => crate::files_in(root, 3, wanted, failures).await,
                Ok(false) | Err(_) => vec![],
            }
        });
        let mut files = match listed.await {
            Ok(files) => files,
            Err(silent) => {
                failures.push(silent.to_string());
                vec![]
            }
        };
        files.sort();
        Self { root, files: without_extras(root, files, |_| true) }
    }

    /// Its files, in order.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Those of its files that `is` says are a title's each; the others
    /// come with one of them.
    pub fn only(mut self, is: impl Fn(&Path) -> bool) -> Self {
        self.files.retain(|f| is(f));
        self
    }
}

impl<T: Graded> Collection<T> {
    /// Imports `downloads`' files for the titles they name ([`Judge::choose`]):
    /// one not here yet before one that is. `names` a file, what it says and
    /// whether it's a title's by name; one that may be several titles' waits
    /// for a person to pick, as `keeper`'s ([`Says::whose`]), once the rest
    /// are in. `quality` a file, its quality as an import would record it;
    /// `import` puts one in the library as a title's (none, when it waits
    /// for a person). One that isn't imported leaves the title to the next
    /// best. What's left alone is `summary`'s skipped, with why.
    pub async fn import_arrivals<K, M, Q, I>(
        &self,
        keeper: &K,
        downloads: Downloads<'_>,
        names: impl Fn(&Path) -> (Says, M),
        quality: impl Fn(PathBuf) -> Q,
        import: impl Fn(PathBuf, T) -> I,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError>
    where
        K: Keeper<Title = T>,
        M: Fn(&T) -> bool,
        Q: Future<Output = ParsedQuality>,
        I: Future<Output = Result<Option<T>, PluginError>>,
    {
        let mut judge = Judge::new(T::MEDIA_TYPE);
        let mut files = downloads.files;
        while !files.is_empty() {
            let kept = self.list().await?;
            let mut waiting: BTreeMap<&str, Vec<Arrival>> = BTreeMap::new();
            let mut unsure = vec![];
            for path in std::mem::take(&mut files) {
                let (says, is) = names(&path);
                let says = Says { releases: names_under(downloads.root, &path), ..says };
                let left = match says.whose(&kept, is) {
                    Whose::One(title) => match settled(title) {
                        Some(why) => why,
                        None => {
                            let quality = quality(path.clone()).await;
                            let arrival = Arrival::new(downloads.root, path, &quality);
                            waiting.entry(title.key()).or_default().push(arrival);
                            continue;
                        }
                    },
                    Whose::Several(titles) if titles.iter().any(|t| t.coming()) => {
                        unsure.push((path, titles));
                        continue;
                    }
                    Whose::Several(titles) => format!("{}, and none is wanted", any_of(&titles)),
                    Whose::NoOne => format!("no wanted {} matches its name", T::MEDIA_TYPE),
                };
                summary.skipped.push(format!("{}: {left}", path.display()));
            }
            let before = summary.imported_downloads;
            for (key, arrivals) in waiting {
                self.import_best(&mut judge, key, arrivals, &import, summary).await?;
            }
            // What came in may leave one title it can be.
            if summary.imported_downloads > before {
                files = unsure.into_iter().map(|(path, _)| path).collect();
                continue;
            }
            for (path, titles) in unsure {
                summary.asked(ask_which(keeper, &path, &titles).await, &path, &titles);
            }
        }
        Ok(())
    }

    /// The best of `waiting` imported for the title `key`, and an upgrade
    /// of what it has then, if any's left.
    async fn import_best<I>(
        &self,
        judge: &mut Judge,
        key: &str,
        mut waiting: Vec<Arrival>,
        import: &impl Fn(PathBuf, T) -> I,
        summary: &mut ScanSummary,
    ) -> Result<(), PluginError>
    where
        I: Future<Output = Result<Option<T>, PluginError>>,
    {
        while let Some(title) = self.get(key).await? {
            let have = title.has_file().then(|| OnHand {
                quality: title.on_hand().map(str::to_owned),
                release: title.grabs().imported_name().map(str::to_owned),
                picked: title.grabs().picked,
            });
            match judge.choose(title.profile(), have, &waiting).await {
                Ok(Choice::Take(i)) => {
                    let path = waiting.remove(i).path;
                    match import(path.clone(), title).await {
                        Ok(imported) => summary.imported_downloads += usize::from(imported.is_some()),
                        Err(e) => summary.failures.push(format!("{}: {e}", path.display())),
                    }
                }
                Ok(Choice::Leave(why)) => {
                    let left = waiting.iter().zip(why).map(|(a, why)| format!("{}: {why}", a.path.display()));
                    summary.skipped.extend(left);
                    break;
                }
                Err(e) => {
                    summary.unjudged(&title.about().title, &e);
                    break;
                }
            }
        }
        Ok(())
    }
}

impl ScanSummary {
    /// `what` couldn't be judged ([`Judge`]): a failure, unless there's no
    /// one to judge, said once for all the scan left uncompared.
    pub fn unjudged(&mut self, what: &str, e: &PluginError) {
        if !crate::quality::nobody_judges(e) {
            return self.failures.push(format!("{what}: {e}"));
        }
        let said = format!("comparing files by quality: {e}");
        if !self.skipped.contains(&said) {
            self.skipped.push(said);
        }
    }

    /// Counts the file at `path`, which may be any of `titles`: held for a
    /// person, or else left.
    pub fn asked<T: Requestable>(&mut self, held: bool, path: &Path, titles: &[&T]) {
        if held {
            self.held += 1;
        } else {
            self.skipped.push(format!("{}: {}", path.display(), any_of(titles)));
        }
    }
}

/// Why a scan imports nothing for `title`: it's here, or a person deleted
/// it. None when it's not here yet, or below its cutoff.
fn settled<T: Graded>(title: &T) -> Option<String> {
    let name = &title.about().title;
    match title.status() {
        s if s == OWNED[0] => Some(format!("{name} is here already ({})", title.on_hand().unwrap_or("Unknown"))),
        MISSING => Some(format!("{name}'s file is gone from the library, and it isn't asked for again")),
        _ => None,
    }
}

/// The names `path` goes by under `downloads`: its own, with and without
/// its extension, and its folders'.
pub fn names_under(downloads: &Path, path: &Path) -> Vec<String> {
    let folders = path.ancestors().skip(1).take_while(|dir| *dir != downloads);
    let names = [path.file_name(), path.file_stem()].into_iter().chain(folders.map(Path::file_name));
    names.flatten().map(|n| n.to_string_lossy().into_owned()).collect()
}
