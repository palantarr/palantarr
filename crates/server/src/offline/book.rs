//! The rules as the user set them on this device, what they passed over
//! and why, and what they did ([`RULES`], in the data folder): kept
//! between starts, so what the user removed by hand stays removed, and
//! what made room for something else doesn't come back to take it again.

use std::path::Path;

use chrono::Utc;
use palantarr_api::{KeepRules, PassedOver, RuleAct};
use serde::{Deserialize, Serialize};

use super::{ItemKey, write_whole};

/// Where it's kept, in the data folder.
pub(super) const RULES: &str = "keep-rules.json";
/// What the rules did, lately: the most said.
const DID_MAX: usize = 30;

/// An item a rule matches that isn't kept, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Passed {
    pub key: ItemKey,
    pub title: String,
    pub why: String,
    /// The user removed it: no rule keeps it again.
    #[serde(default)]
    pub by_hand: bool,
    /// What it takes, once known: at least this.
    #[serde(default)]
    pub needs: Option<u64>,
    /// It had its turn to have room made for it: from now it's kept only
    /// in room there is, so two titles never put each other out in turn.
    #[serde(default)]
    pub settled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Book {
    /// As the user set them, or their frontend started them; none, neither yet.
    pub rules: Option<KeepRules>,
    passed: Vec<Passed>,
    did: Vec<RuleAct>,
}

impl Book {
    /// As kept in `dir`; none yet, or unreadable (said), the defaults:
    /// every rule off.
    pub(super) fn open(dir: &Path) -> Book {
        match std::fs::read(dir.join(RULES)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::error!(error = %e, "the rules for what's kept offline can't be read: every one is off");
                Book::default()
            }),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::error!(error = %e, "the rules for what's kept offline can't be read: every one is off");
                }
                Book::default()
            }
        }
    }

    pub(super) async fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        write_whole(&dir.join(RULES), &text).await
    }

    /// What's noted of an item by any of its `copies`.
    pub(super) fn passed(&self, copies: &[ItemKey]) -> Option<&Passed> {
        self.passed.iter().find(|p| copies.contains(&p.key))
    }

    /// Notes `passed`, over what was said of the item before.
    pub(super) fn pass(&mut self, passed: Passed) {
        match self.passed.iter_mut().find(|p| p.key == passed.key) {
            Some(p) => *p = passed,
            None => self.passed.push(passed),
        }
    }

    /// Forgets what was noted of the item of these `copies`: it's kept.
    pub(super) fn forget(&mut self, copies: &[ItemKey]) {
        self.passed.retain(|p| !copies.contains(&p.key));
    }

    /// Only the notes `still` says to keep.
    pub(super) fn keep_notes(&mut self, still: impl Fn(&Passed) -> bool) {
        self.passed.retain(still);
    }

    /// Notes what a rule did with `title`.
    pub(super) fn did(&mut self, title: &str, what: String) {
        self.did.insert(0, RuleAct { at: Utc::now(), title: title.to_owned(), what });
        self.did.truncate(DID_MAX);
    }

    /// What was passed over, by title, and what was done, latest first: as
    /// the user is shown them.
    pub(super) fn shown(&self) -> (Vec<PassedOver>, Vec<RuleAct>) {
        let mut passed: Vec<PassedOver> = self
            .passed
            .iter()
            .map(|p| PassedOver {
                plugin: p.key.plugin.clone(),
                media_type: p.key.media_type.clone(),
                item_id: p.key.item_id.clone(),
                title: p.title.clone(),
                why: p.why.clone(),
            })
            .collect();
        passed.sort_by_key(|p| p.title.to_lowercase());
        (passed, self.did.clone())
    }
}
