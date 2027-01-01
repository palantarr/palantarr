//! Identifying files: named by the manager, weighed with outside hints,
//! held to the catalogue, and asked of the assistant.

use palantarr_sdk::{
    BrokerRequest, CatalogueTitle, DispatchMode, NeededCapability,
    runtime::{self, HostError, PluginError, blocking},
    service,
};
use serde_json::{Value, json};

use crate::{
    Asking, Weighed, assist,
    catalogue::{Unanswered, ids_question, lookup_ids, search_titles},
};

/// How many items are identified together, and one `identify.hints` call
/// asks about: a first scan's hundreds in one would outlast a provider's
/// deadline.
pub const HINTS_PER_CALL: usize = 25;

/// A file a manager scans or imports, and the ids already known of it.
pub type OnDisk = (std::path::PathBuf, std::collections::BTreeMap<String, String>);

/// The signal of a [`Doubt`]'s evidence that a file reads as another
/// title than the one it's imported as.
pub const READS_AS: &str = "reads_as";
/// The signal of a [`Doubt`]'s evidence that a file says another year.
const YEAR: &str = "year";

/// What a file being imported as a title says of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doubt {
    /// The title it's imported as.
    pub title: String,
    /// What it disagrees with (its candidate's evidence against it, a year
    /// other than the title's), and what it reads as when that's another
    /// title ([`READS_AS`]): none when it's all of a piece.
    pub said: Vec<palantarr_sdk::Evidence>,
    /// How sure its candidate for the title is: 0 when it has none.
    pub sure: u8,
    /// Every candidate, best first.
    pub candidates: Vec<palantarr_sdk::Candidate>,
    /// Whether a year other than the title's is doubted, not only said
    /// ([`Doubt::minding_year`]).
    pub by_year: bool,
}

impl Doubt {
    /// Why a person is asked: it was read, and not as its title surely
    /// enough (below [`assist::ASK_BELOW`]). None when nothing read it:
    /// nothing says it isn't.
    pub fn doubted(&self) -> Option<String> {
        if let Some(year) = self.said.iter().find(|e| self.by_year && e.signal == YEAR) {
            return Some(year.detail.clone());
        }
        if self.candidates.is_empty() || self.sure >= assist::ASK_BELOW {
            return None;
        }
        let reads = self.said.iter().find(|e| e.signal == READS_AS);
        Some(reads.map_or_else(|| format!("not sure it's {}: {}", self.title, self.sure), |e| e.detail.clone()))
    }

    /// What `file` may be, a `media_type` title whose name isn't known yet:
    /// its candidates, best first, found as [`doubts`] finds them (`name`,
    /// the manager's identify, first), to weigh once it is ([`Doubt::of`]).
    pub async fn candidates_of(
        media_type: &str,
        file: &OnDisk,
        name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
    ) -> Vec<palantarr_sdk::Candidate> {
        let items = on_disk(media_type, std::iter::once((0, file))).await;
        let answered = logged(identified(&items, name, &mut Asking::default()).await);
        answered.into_iter().next().map(|i| i.candidates).unwrap_or_default()
    }

    /// What `candidates` (best first) say of a file being taken as `asked`:
    /// the evidence against the candidate of its title (one of its year
    /// first), a year other than its own, and the title it reads as when
    /// that's another. A year is reported, and doubted only by a manager
    /// [minding it](Self::minding_year).
    pub fn of(asked: &palantarr_sdk::Candidate, candidates: Vec<palantarr_sdk::Candidate>) -> Self {
        let titled = |c: &&palantarr_sdk::Candidate| palantarr_titles::same_title(&c.title, &asked.title);
        let dated = |c: &palantarr_sdk::Candidate| asked.year.is_none() || c.year.is_none() || c.year == asked.year;
        let mine = candidates.iter().filter(titled).find(|c| dated(c)).or_else(|| candidates.iter().find(titled));
        let mut said: Vec<_> = mine.into_iter().flat_map(|c| &c.evidence).filter(|e| !e.agrees).cloned().collect();
        if let (Some(c), Some(theirs), Some(own)) = (mine, mine.and_then(|c| c.year), asked.year)
            && !dated(c)
        {
            said.push(against(YEAR, format!("it reads as {theirs}, not {own}")));
        }
        if let Some(best) = candidates.first().filter(|best| !titled(best)) {
            let year = best.year.map(|y| format!(" ({y})")).unwrap_or_default();
            said.push(against(READS_AS, format!("it reads as {}{year}", best.title)));
        }
        let sure = mine.map_or(0, |c| c.confidence);
        Doubt { title: asked.title.clone(), said, sure, candidates, by_year: false }
    }

    /// Doubted for its year too: for a manager whose titles of one name
    /// are told apart by it.
    pub fn minding_year(self) -> Self {
        Doubt { by_year: true, ..self }
    }
}

/// Evidence against: `signal` said `detail`.
fn against(signal: &str, detail: String) -> palantarr_sdk::Evidence {
    palantarr_sdk::Evidence { signal: signal.into(), detail, agrees: false }
}

/// Answers `identify`: each item, `name`d by `each` or not the manager's,
/// weighed with what outside services know of it (`identify.hints`, once a
/// call), then held to the catalogue (each title asked once a call); those
/// still unsettled are asked of the assistant ([`assist`]).
pub async fn identify(
    payload: Value,
    each: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
) -> Result<palantarr_sdk::Identified, PluginError> {
    let req: palantarr_sdk::IdentifyRequest = serde_json::from_value(payload)
        .map_err(|e| PluginError::BadRequest(format!("invalid identify payload: {e}")))?;
    Ok(palantarr_sdk::Identified { items: logged(identified(&req.items, each, &mut Asking::default()).await) })
}

/// What [`identified`] answered for some items, in their order.
#[derive(Debug, Default)]
pub(crate) struct Answered {
    pub(crate) items: Vec<palantarr_sdk::IdentifiedItem>,
    /// What failed of the hints asked ([`weigh_hints`]), each once.
    pub(crate) failures: Vec<String>,
    /// Each item's: whether the catalogue couldn't be asked about it
    /// ([`Asking`]), so it waits for a later scan.
    pub(crate) waiting: Vec<bool>,
}

impl Answered {
    /// `facts` (each `named` so far) not identified: each the manager names
    /// waits.
    fn unasked(facts: &[palantarr_sdk::IdentifyItem], named: Vec<Vec<palantarr_sdk::Candidate>>) -> Self {
        let waiting = named.iter().map(|c| !c.is_empty()).collect();
        let items = facts
            .iter()
            .zip(named)
            .map(|(i, candidates)| palantarr_sdk::IdentifiedItem { key: i.key.clone(), candidates })
            .collect();
        Answered { items, failures: vec![], waiting }
    }

    /// This, then `more`.
    fn join(&mut self, more: Answered) {
        self.items.extend(more.items);
        self.waiting.extend(more.waiting);
        for f in more.failures {
            if !self.failures.contains(&f) {
                self.failures.push(f);
            }
        }
    }
}

/// `answered`'s items, what failed logged: for an answer with no failures
/// of its own to report them in.
pub(crate) fn logged(answered: Answered) -> Vec<palantarr_sdk::IdentifiedItem> {
    for f in answered.failures {
        tracing::warn!(failure = %f, "identifying: hints failed");
    }
    answered.items
}

/// [`identify`]'s answer for `facts`, in their order, [`HINTS_PER_CALL`]
/// identified together at a time while `asking` asks the catalogue; once
/// it stops ([`Asking::stopped`]), the rest wait, named by `each` alone.
/// Counted in `asking`: each the manager names, and whether it waits.
pub(crate) async fn identified(
    facts: &[palantarr_sdk::IdentifyItem],
    mut each: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
    asking: &mut Asking,
) -> Answered {
    let mut answered = Answered::default();
    for chunk in facts.chunks(HINTS_PER_CALL) {
        let named: Vec<Vec<_>> = chunk.iter().map(&mut each).map(|c| c.into_iter().collect()).collect();
        let part = match asking.stopped() {
            true => Answered::unasked(chunk, named),
            false => identified_together(chunk, named, asking).await,
        };
        answered.join(part);
    }
    let asked = answered.items.iter().filter(|i| !i.candidates.is_empty()).count();
    asking.count(asked, answered.waiting.iter().filter(|w| **w).count());
    answered
}

/// `facts`, each `named` by the manager, weighed with the hints, their
/// headers, the catalogue (as `asking` asks it) and the assistant.
async fn identified_together(
    facts: &[palantarr_sdk::IdentifyItem],
    mut named: Vec<Vec<palantarr_sdk::Candidate>>,
    asking: &mut Asking,
) -> Answered {
    let failures = weigh_hints(facts, &mut named, asking).await;
    let mut items = Vec::with_capacity(facts.len());
    let mut runs = Vec::with_capacity(facts.len());
    let mut waiting = Vec::with_capacity(facts.len());
    for (i, mut candidates) in facts.iter().zip(named) {
        let (ran, held) = weigh_further(i, &mut candidates, asking).await;
        runs.push(ran);
        waiting.push(!held);
        items.push(palantarr_sdk::IdentifiedItem { key: i.key.clone(), candidates });
    }
    ask_the_assistant(facts, &runs, &mut waiting, &mut items, asking).await;
    Answered { items, failures, waiting }
}

/// Asks the plugins offering `identify.hints` about the items named (the
/// rest aren't the manager's, and aren't sent), at most [`HINTS_PER_CALL`],
/// each with its file's hash where it can be read, and weighs each hint
/// into the candidates for its item. What failed, each once: a provider, an
/// answer that isn't hints, the server. Not asked again of `asking` when
/// nobody offers them or they aren't granted (neither a failure), or the
/// server fails.
async fn weigh_hints(
    facts: &[palantarr_sdk::IdentifyItem],
    candidates: &mut [Vec<palantarr_sdk::Candidate>],
    asking: &mut Asking,
) -> Vec<String> {
    let mut failures = vec![];
    let named: Vec<_> =
        facts.iter().zip(candidates.iter()).filter(|(_, c)| !c.is_empty()).map(|(f, _)| f.clone()).collect();
    let Some(host) = runtime::host().filter(|_| !named.is_empty() && !asking.hints_stopped) else { return failures };
    let media_type = candidates.iter().find_map(|c| c.first()).map(|c| c.media_type.clone());
    let Ok(items) = blocking(move || named.iter().map(hashed).collect::<Vec<_>>()).await else { return failures };
    let asked = BrokerRequest::new(service::IDENTIFY_HINTS)
        .media_type(media_type)
        .payload(json!(palantarr_sdk::IdentifyRequest { items }));
    let resp = match host.call_capability(&asked).await {
        Ok(resp) if resp.answers.is_empty() && resp.failures.is_empty() => None,
        Ok(resp) => Some(resp),
        Err(HostError::PermissionDenied { .. }) => None,
        Err(e) => {
            failures.push(format!("identify.hints: {e}"));
            None
        }
    };
    let Some(resp) = resp else {
        asking.hints_stopped = true;
        return failures;
    };
    failures.extend(resp.failures.iter().map(ToString::to_string));
    for a in resp.answers {
        match serde_json::from_value::<palantarr_sdk::IdentifyHints>(a.payload) {
            Ok(hints) => weigh_hints_from(facts, candidates, &a.plugin, &hints),
            Err(e) => failures.push(format!("{}: unreadable hints: {e}", a.plugin)),
        }
    }
    failures
}

/// `plugin`'s `hints`, each weighed into the candidates for its item.
fn weigh_hints_from(
    facts: &[palantarr_sdk::IdentifyItem],
    candidates: &mut [Vec<palantarr_sdk::Candidate>],
    plugin: &str,
    hints: &palantarr_sdk::IdentifyHints,
) {
    for h in &hints.items {
        for (f, cs) in facts.iter().zip(candidates.iter_mut()) {
            if f.key == h.key {
                cs.iter_mut().for_each(|c| weigh_hint(c, plugin, h));
            }
        }
    }
}

/// `item`, with its file's size and hash if its path can be read (file
/// work: [`blocking`]).
fn hashed(item: &palantarr_sdk::IdentifyItem) -> palantarr_sdk::IdentifyItem {
    let mut item = item.clone();
    let Some(path) = item.path.clone() else { return item };
    let unread = |e: &std::io::Error| tracing::warn!(path, error = %e, "identifying: its size and hash can't be read");
    // told: by the hash, below.
    item.size_bytes = item.size_bytes.or_else(|| std::fs::metadata(&path).ok().map(|m| m.len()));
    if let Ok(h) = palantarr_probe::hash_file(std::path::Path::new(&path)).inspect_err(unread) {
        item.hashes.insert(palantarr_sdk::file_hash::SIZE_ENDS_64K.into(), format!("{h:016x}"));
    }
    item
}

/// One service's hint, weighed into `c`: ids clashing with its own
/// disagree; otherwise those it hasn't are taken, and those it has agree.
fn weigh_hint(c: &mut palantarr_sdk::Candidate, plugin: &str, h: &palantarr_sdk::IdentifyHint) {
    if h.external_ids.is_empty() {
        return;
    }
    let said = if h.detail.is_empty() { plugin.to_owned() } else { format!("{plugin}: {}", h.detail) };
    let clash = h.external_ids.iter().find_map(|(scheme, id)| {
        c.external_ids.get(scheme).filter(|mine| *mine != id).map(|mine| format!("{scheme} {id}, not {mine}"))
    });
    if let Some(clash) = clash {
        Weighed::adjust(c, "hint", format!("{said}: {clash}"), -25);
        return;
    }
    let confirms = h.external_ids.keys().any(|scheme| c.external_ids.contains_key(scheme));
    for (scheme, id) in &h.external_ids {
        c.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
    }
    Weighed::adjust(c, "hint", said, if confirms { 20 } else { 10 });
}

/// What [`identify`]'s hints need declared.
pub fn hints_need(media_type: &str) -> NeededCapability {
    NeededCapability::new(service::IDENTIFY_HINTS)
        .media_type(media_type)
        .mode(DispatchMode::All)
        .reason("What outside services know of files it identifies (their names and hashes are sent)")
}

/// Asks the assistant about the items whose best candidate is short of
/// [`assist::ASK_BELOW`], their names once each (not those `waiting` for
/// the catalogue: they're asked once it's been); each answer is another
/// candidate, held to the catalogue (one it can't be, `waiting`) and to how
/// long the file `runs`, and ranked by confidence with the rest. An
/// assistant that can't be asked changes nothing.
async fn ask_the_assistant(
    facts: &[palantarr_sdk::IdentifyItem],
    runs: &[Option<f64>],
    waiting: &mut [bool],
    items: &mut [palantarr_sdk::IdentifiedItem],
    asking: &mut Asking,
) {
    let unsettled: Vec<usize> = (0..items.len())
        .filter(|&n| !waiting[n] && items[n].candidates.first().is_some_and(|c| c.confidence < assist::ASK_BELOW))
        .collect();
    let Some(host) = runtime::host().filter(|_| !unsettled.is_empty()) else { return };
    for chunk in unsettled.chunks(assist::MAX_ASKED) {
        let mut names: Vec<String> = chunk.iter().map(|&n| facts[n].name.clone()).collect();
        names.sort();
        names.dedup();
        let media_type = items[chunk[0]].candidates[0].media_type.clone();
        let reply = host.call_capability(&assist::question(&media_type, &names).brokered()).await;
        let Some(first) = reply.ok().and_then(|r| palantarr_sdk::LlmAnswer::first(r).ok()) else { return };
        let answers = assist::answers(first.json.as_ref().unwrap_or(&Value::Null), &names);
        for &n in chunk {
            let Some((_, a)) = answers.iter().find(|(name, _)| *name == facts[n].name) else { continue };
            let best = &items[n].candidates[0];
            let mut c = palantarr_sdk::Candidate {
                media_type: best.media_type.clone(),
                title: a.title.clone(),
                year: a.year,
                parts: best.parts.clone(),
                ..Default::default()
            };
            let year = a.year.map(|y| format!(" ({y})")).unwrap_or_default();
            let why = a.reason.as_deref().map(|r| format!(": {r}")).unwrap_or_default();
            Weighed::adjust(&mut c, "llm", format!("the assistant names {}{year}{why}", a.title), a.weight());
            waiting[n] |= !held_to_catalogue(&mut c, asking, runs[n]).await;
            items[n].candidates.push(c);
            items[n].candidates.sort_by_key(|x| std::cmp::Reverse(x.confidence));
        }
    }
}

/// The `files`, each a `media_type` title, as one [`identify`] call names
/// them (`name`, the manager's identify, first): the outside services and
/// the assistant asked once for all of them. Each its best candidate, in
/// order; none when it isn't the manager's, or wasn't asked about (a file
/// it has already, `None`).
pub async fn identify_files(
    media_type: &str,
    files: &[Option<OnDisk>],
    name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
) -> Vec<Option<palantarr_sdk::Candidate>> {
    let found = files_identified(media_type, files, name, &mut Asking::default()).await;
    found.into_iter().map(|(c, _)| c).collect()
}

/// [`identify_files`], the catalogue asked as `asking` asks it: each its
/// best candidate, and whether it waits for a later scan's catalogue.
pub(crate) async fn files_identified(
    media_type: &str,
    files: &[Option<OnDisk>],
    name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
    asking: &mut Asking,
) -> Vec<(Option<palantarr_sdk::Candidate>, bool)> {
    let asked = files.iter().enumerate().filter_map(|(n, f)| Some((n, f.as_ref()?)));
    let answered = identified(&on_disk(media_type, asked).await, name, asking).await;
    let waiting = answered.waiting.clone();
    let mut named = vec![(None, false); files.len()];
    for (i, waits) in logged(answered).into_iter().zip(waiting) {
        if let Ok(n) = i.key.parse::<usize>() {
            named[n] = (i.candidates.into_iter().next(), waits);
        }
    }
    named
}

/// `files` as `identify` items, each keyed by its place, with its size.
pub(crate) async fn on_disk<'a>(
    media_type: &str,
    files: impl Iterator<Item = (usize, &'a OnDisk)>,
) -> Vec<palantarr_sdk::IdentifyItem> {
    let mut items: Vec<_> = files
        .map(|(n, (path, ids))| palantarr_sdk::IdentifyItem {
            key: n.to_string(),
            name: palantarr_titles::disc::file_name(path),
            path: Some(path.to_string_lossy().into_owned()),
            media_type: Some(media_type.into()),
            external_ids: ids.clone(),
            ..Default::default()
        })
        .collect();
    let paths: Vec<_> = items.iter().filter_map(|i| i.path.clone()).collect();
    let sizes = blocking(move || paths.iter().map(|p| crate::size_of(p.as_ref())).collect::<Vec<_>>()).await;
    for (item, size) in items.iter_mut().zip(sizes.unwrap_or_default()) {
        item.size_bytes = size;
    }
    items
}

/// What the evidence on each of `files`, being imported as the title
/// `asked` (of its media type), says of it (identified as
/// [`identify_files`] does). Reported in its history; held for a person
/// ([`held`](crate::held)) where it's doubted.
pub async fn doubts(
    asked: &palantarr_sdk::Candidate,
    files: &[OnDisk],
    name: impl FnMut(&palantarr_sdk::IdentifyItem) -> Option<palantarr_sdk::Candidate>,
) -> Vec<Doubt> {
    let items = on_disk(&asked.media_type, files.iter().enumerate()).await;
    let answered = logged(identified(&items, name, &mut Asking::default()).await);
    answered.into_iter().map(|i| Doubt::of(asked, i.candidates)).collect()
}

/// `item`'s candidates, weighed past their names: what the file's headers
/// say (its running time, its own title, its audio's languages) and the
/// catalogue, as `asking` asks it. How long the file runs, if it was read;
/// and whether every candidate was held to the catalogue.
async fn weigh_further(
    item: &palantarr_sdk::IdentifyItem,
    candidates: &mut [palantarr_sdk::Candidate],
    asking: &mut Asking,
) -> (Option<f64>, bool) {
    // told: by `probed`, in the log.
    let probed = match item.path.as_deref().filter(|_| !candidates.is_empty()) {
        Some(p) => probed(p).await,
        None => None,
    }
    .unwrap_or_default();
    let heard = heard(&item.name, &probed);
    let mut held = true;
    for c in candidates {
        // A title naming it counts; one that doesn't (often a release
        // group's) says nothing.
        if let Some(own) = &probed.title
            && palantarr_titles::names(own, &c.title)
        {
            Weighed::adjust(c, "title", format!("its own title is {own}"), 10);
        }
        if let Some((said, weight)) = &heard {
            Weighed::adjust(c, "language", said.clone(), *weight);
        }
        held &= held_to_catalogue(c, asking, probed.duration_secs).await;
    }
    (probed.duration_secs, held)
}

/// What `probe`'s audio says of the languages `name` tags (`German.DL`,
/// `MULTi`, [`palantarr_titles::release::languages`]): all heard (several,
/// for `Multi`), the name is the file's own; one not, it may be another's.
/// None when the name tags none, or the audio says none known.
fn heard(name: &str, probe: &palantarr_probe::Probe) -> Option<(String, i32)> {
    use palantarr_titles::release::languages;
    let tagged = languages(name);
    let mut heard: Vec<&str> = vec![];
    let audio = probe.streams.iter().filter(|s| s.kind == palantarr_probe::Kind::Audio);
    // An ISO 639-2 code (`ger`) reads as a release's tag does.
    for language in audio.filter_map(|s| s.language.as_deref()).flat_map(languages) {
        if language != "Multi" && !heard.contains(&language) {
            heard.push(language);
        }
    }
    if tagged.is_empty() || heard.is_empty() {
        return None;
    }
    let all = tagged.iter().all(|t| if *t == "Multi" { heard.len() > 1 } else { heard.contains(t) });
    let audio = heard.join(", ");
    Some(match all {
        true => (format!("its audio is {audio}, as its name says"), 5),
        false => (format!("its name says {}; its audio is {audio}", tagged.join(", ")), -10),
    })
}

/// What the headers of the file at `path` say (its running time, its own
/// title, its streams), read on a blocking thread; none if they can't be
/// read, which is logged: with why, or in a container the probe doesn't
/// read, with what it is.
pub async fn probed(path: &str) -> Option<palantarr_probe::Probe> {
    let p = path.to_owned();
    let read = blocking(move || palantarr_probe::probe(std::path::Path::new(&p))).await.ok()?;
    let unread = |e: &std::io::Error| tracing::warn!(path, error = %e, "identifying: its headers can't be read");
    match read.inspect_err(unread).ok()? {
        palantarr_probe::Probed::Read(probe) => Some(probe),
        palantarr_probe::Probed::Unread(kind) => {
            tracing::info!(path, kind = kind.unwrap_or("unknown"), "identifying: headers not read");
            None
        }
    }
}

/// What the catalogue says of `c`: by its ids, the title they name, which
/// agrees or not; without ids, the one title of its name and year, whose
/// ids it takes; and whether the file `runs` as long as the catalogue's
/// title does. Each question asked once, as `asking` asks the catalogue:
/// whether it was (asked, or answered already).
async fn held_to_catalogue(c: &mut palantarr_sdk::Candidate, asking: &mut Asking, runs: Option<f64>) -> bool {
    let by_ids = !c.external_ids.is_empty();
    let question = if by_ids {
        ids_question(&c.media_type, &c.external_ids)
    } else {
        format!("{} search {} {:?}", c.media_type, c.title, c.year)
    };
    let Some(answer) = asking.answer(question, catalogue_title(c, by_ids)).await else { return false };
    if let Some(t) = answer {
        weigh_catalogue(c, &t, by_ids, runs);
    }
    true
}

/// The catalogue's title for `c`: by its ids (`by_ids`), else by its
/// title. Why not, when the catalogue didn't answer.
async fn catalogue_title(c: &palantarr_sdk::Candidate, by_ids: bool) -> Result<Option<CatalogueTitle>, Unanswered> {
    if by_ids {
        return lookup_ids(&c.media_type, &c.external_ids).await;
    }
    // By its title: a catalogue finds titles, and a year in the query
    // finds nothing. The year picks among what it answers.
    let found: Vec<_> = search_titles(&c.media_type, &c.title, 20)
        .await?
        .into_iter()
        .filter(|t| palantarr_titles::same_title(&t.title, &c.title) && (c.year.is_none() || t.year == c.year))
        .collect();
    // Only one title answering: two (a remake, a namesake) settle nothing.
    Ok(if found.len() == 1 { found.into_iter().next() } else { None })
}

/// `c` weighed by `t`, the catalogue's title for it (found `by_ids`, or by
/// its name), and by how long the file `runs` against `t`'s.
fn weigh_catalogue(c: &mut palantarr_sdk::Candidate, t: &CatalogueTitle, by_ids: bool, runs: Option<f64>) {
    let agrees =
        palantarr_titles::same_title(&t.title, &c.title) && (c.year.is_none() || t.year.is_none() || t.year == c.year);
    let year = t.year.map(|y| format!(" ({y})")).unwrap_or_default();
    if !agrees {
        Weighed::adjust(c, "catalogue", format!("its ids name {}{year}", t.title), -25);
        return;
    }
    let said = if by_ids { "its ids name" } else { "it has one" };
    Weighed::adjust(c, "catalogue", format!("{said} {}{year}", t.title), 15);
    c.year = c.year.or(t.year);
    for (scheme, id) in &t.external_ids {
        c.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
    }
    if let (Some(secs), Some(minutes)) = (runs, t.runtime.filter(|m| *m > 0)) {
        let want = f64::from(minutes) * 60.0;
        let ran = (secs / 60.0).round();
        if (secs - want).abs() <= (want * 0.1).max(300.0) {
            Weighed::adjust(c, "runtime", format!("runs {ran} min, as its {minutes}"), 15);
        } else {
            Weighed::adjust(c, "runtime", format!("runs {ran} min, not its {minutes}"), -25);
        }
    }
}

/// What [`identify`]'s assistant needs declared; `also` says what else the
/// manager asks it, if anything.
pub fn assist_need(also: &str) -> NeededCapability {
    let reason = format!("Names files nothing else identifies, held to the catalogue{also}");
    NeededCapability::new(palantarr_sdk::LLM).mode(DispatchMode::One).reason(reason)
}
