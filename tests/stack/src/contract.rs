//! What every plugin is held to: the contract, as its server reaches it, and
//! what the plugin store's listing says it asks for.

use std::{collections::BTreeSet, ops::Range, time::Duration};

use palantarr_conformance::{Many, Reading, StandIn, Writes, settings};
use palantarr_sdk::{
    Manifest, PluginCheck,
    index::Index,
    runtime::{self, Bound, Plugin, Served},
    testing::{COMES_IN, memory::Counting},
};
use serde_json::Value;

use crate::{Server, components::repo};

/// The conformance check's findings with a problem, for `plugin` run by a
/// server: registered, called with its key, and refusing calls without it.
pub async fn problems<P: Plugin>(plugin: P) -> Vec<String> {
    let s = Server::start(None, true).await;
    let id = plugin.manifest().id;
    s.run(plugin).await;
    let key = s.state.registry.key_of(&id).unwrap();
    let url = s.state.registry.by_key(&key).unwrap().url.clone();
    let findings = palantarr_conformance::check(&url, Some(&key), Writes::Send).await;
    let problems = findings.into_iter().filter_map(|f| f.problem.map(|p| format!("{id} {}: {p}", f.check)));
    let many = keeps_within_bounds(async |titles| palantarr_conformance::many(&url, Some(&key), titles).await).await;
    let files =
        passes_files_on(async || palantarr_conformance::read_slowly(&url, Some(&key), READERS).await, || 0).await;
    problems.chain(many.err()).chain(files.err()).collect()
}

/// Counted, so [`keeps_within_bounds`] can say what a plugin keeps.
#[global_allocator]
static COUNTING: Counting = Counting;

const MIB: usize = 1 << 20;
/// The most a plugin may keep of the titles it's asked for, however many: a
/// tenth of what its container has (`limits.memory` of
/// `deploy/helm/palantarr-plugin`), the rest for itself and what it's
/// answering.
const KEPT_AT_MOST: usize = 6 * MIB;
/// How many titles a plugin is asked for, past the first few.
const TITLES: usize = 1_500;
/// How many tell one that keeps next to nothing of them, asked for no more.
const FIRST: usize = 100;

/// Whether a plugin asked for many titles, each new to it, keeps no more of
/// them than [`KEPT_AT_MOST`]; `ask` asks it. Run by one test at a time: it
/// counts the whole process.
pub async fn keeps_within_bounds(ask: impl AsyncFn(Range<usize>) -> Result<Many, String>) -> Result<Many, String> {
    // What's made once (its client, its tables) isn't of the titles.
    ask(0..5).await?;
    let before = Counting::held();
    assert!(before > 0, "the test's allocations aren't counted");
    let many = ask(5..5 + FIRST).await?;
    let kept = Counting::held().saturating_sub(before);
    if kept * TITLES / FIRST < KEPT_AT_MOST / 4 {
        return Ok(many);
    }
    let many = ask(5 + FIRST..5 + TITLES).await?;
    let kept = Counting::held().saturating_sub(before);
    if kept > KEPT_AT_MOST {
        return Err(format!(
            "keeps {} MiB of its answers about {TITLES} titles, over {} MiB: what it holds has no bound",
            kept / MIB,
            KEPT_AT_MOST / MIB
        ));
    }
    Ok(many)
}

/// How many read a file at once.
pub const READERS: usize = 8;
/// The most a plugin may hold of a file for each who reads it: eight are
/// half of what its container has.
const HELD_FOR_EACH: usize = 4 * MIB;

/// Whether a plugin's file is passed on as it's read: `read` has
/// [`READERS`] take a part of one and no more, and little of it is held
/// meanwhile; once they're gone, so are the `open` readings of its source.
/// Whether it had a file. Run by one test at a time: it counts the whole
/// process.
pub async fn passes_files_on(
    read: impl AsyncFn() -> Result<Option<Reading>, String>,
    open: impl Fn() -> usize,
) -> Result<bool, String> {
    let before = Counting::from_here();
    let Some(reading) = read().await? else { return Ok(false) };
    let most = Counting::most().saturating_sub(before);
    let file = reading.asset.clone();
    if most > READERS * HELD_FOR_EACH {
        return Err(format!("the file {file}: {} MiB held for {READERS} slow readers: pass it on", most / MIB));
    }
    drop(reading);
    let let_go = async {
        while open() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let gone = tokio::time::timeout(COMES_IN, let_go).await;
    gone.map_err(|_| format!("the file {file}: read on from its source with its readers gone"))?;
    Ok(true)
}

/// Holds each plugin, by its folder, to the contract. The `contract.rs` of a
/// `tests/` package names it once
/// (`.github/scripts/tests/contract-held.test.mjs`).
#[macro_export]
macro_rules! keep_the_contract {
    ($($folder:literal => $plugin:expr,)*) => {{
        let open = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/open-settings.txt")).unwrap();
        let mut wrong = vec![];
        $(wrong.extend($crate::contract::problems($plugin).await.into_iter().map(|p| format!("{}: {p}", $folder)));)*
        $(wrong.extend($crate::contract::settings_unsaid_of($plugin, &open).await);)*
        assert!(wrong.is_empty(), "{wrong:#?}");
    }};
}

/// [`settings_unsaid`] of `plugin`.
pub async fn settings_unsaid_of<P: Plugin>(plugin: P, open: &str) -> Vec<String> {
    settings_unsaid(&plugin.manifest(), open, |bound, server| bound.serve(plugin, server, None)).await
}

/// What's wrong with the settings of the plugin `m` that `serve` runs: one
/// that takes any text, isn't `open` (lines of `plugin setting: why`, those
/// nobody has a list of values for) and names what's not known with nothing
/// said; one listed as open that isn't one; and what the dev stack gives it
/// (`deploy/dev/media.json`) that it refuses.
pub async fn settings_unsaid(m: &Manifest, open: &str, serve: impl FnOnce(Bound, &str) -> Served) -> Vec<String> {
    let free: BTreeSet<String> = settings::free_text(m).into_iter().map(|(name, _)| name).collect();
    let listed = open.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(": "));
    let open: Vec<&str> = listed.filter_map(|(s, _)| s.split_once(' ')).filter(|s| s.0 == m.id).map(|s| s.1).collect();
    let mut wrong: Vec<String> = open
        .iter()
        .filter(|o| !free.contains(**o))
        .map(|o| format!("{} {o}: listed as open, and isn't", m.id))
        .collect();
    wrong.extend(refused_of_the_dev_stack(m));
    if free.iter().all(|f| open.contains(&f.as_str())) {
        return wrong;
    }
    // One with nothing to say it by isn't run: a mistake may be sent on.
    if !m.checks.iter().any(|c| c.id == PluginCheck::SETTINGS) {
        let unsaid = free.iter().filter(|f| !open.contains(&f.as_str()));
        wrong.extend(unsaid.map(|f| {
            format!("{} {f}: takes any text: give it its options, a \"settings\" check, or list it as open", m.id)
        }));
        return wrong;
    }
    let server = StandIn::start("127.0.0.1:0", settings::mistyped(m, &open)).await.unwrap();
    let bound = runtime::bind().await.unwrap();
    let at = bound.url.clone();
    let served = serve(bound, server.url());
    let findings = settings::said(&at, m, &open, Duration::from_secs(5)).await;
    served.stop();
    wrong.extend(findings.into_iter().filter_map(|f| Some(format!("{} {}: {}", m.id, f.check, f.problem?))));
    wrong
}

/// What the dev stack sets of `m`'s that it wouldn't take.
fn refused_of_the_dev_stack(m: &Manifest) -> Vec<String> {
    // palantarr's own, whichever repository's test this is.
    let dev = concat!(env!("CARGO_MANIFEST_DIR"), "/../../deploy/dev/media.json");
    let media: Value = serde_json::from_str(&std::fs::read_to_string(dev).unwrap()).unwrap();
    let given = media["settings"][&m.id].as_object().cloned().unwrap_or_default();
    let refused = given.iter().filter_map(|(id, value)| match m.settings.iter().find(|s| &s.id == id) {
        Some(s) => s.refusal(value),
        None => Some(format!("no setting {id}")),
    });
    refused.map(|why| format!("{}, as the dev stack sets it: {why}", m.id)).collect()
}

/// What `m` asks for: its acting permissions and the capabilities it needs.
fn asks(m: &Manifest) -> Vec<String> {
    let acts = m.acts_with.iter().map(|p| palantarr_server::users::acts_with_grant(p));
    let mut asks: Vec<String> = acts.chain(m.needs.iter().map(|n| n.capability.clone())).collect();
    asks.sort();
    asks.dedup();
    asks
}

/// Holds what the store shows each plugin asks for before it's installed
/// (`registry/index.yaml`'s `permissions`) to what its manifest asks for
/// once it runs.
pub fn listed_with_what_they_ask(manifests: &[Manifest]) {
    let index = Index::parse(&std::fs::read_to_string(repo().join("registry/index.yaml")).unwrap()).unwrap();
    let mut wrong = vec![];
    for m in manifests {
        let listing = index.plugins.iter().find(|l| l.id == m.id).unwrap_or_else(|| panic!("{} isn't listed", m.id));
        for v in &listing.versions {
            let mut listed = v.permissions.clone();
            listed.sort();
            if listed != asks(m) {
                wrong.push(format!("{} {}: lists {listed:?}, asks for {:?}", m.id, v.version, asks(m)));
            }
        }
    }
    assert!(wrong.is_empty(), "registry/index.yaml's permissions:\n{}", wrong.join("\n"));
}
