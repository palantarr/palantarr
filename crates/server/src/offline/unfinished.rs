//! What the user asked to keep and isn't kept yet ([`UNFINISHED`], in the
//! data folder): the server stopped meanwhile, each is there at the next
//! start as failed, to be tried again or dismissed. What the rules keep is
//! theirs to begin again.

use std::{collections::BTreeMap, path::Path};

use palantarr_api::KeepProgress;
use palantarr_sdk::{sync::Locked as _, under_way::CUT_OFF};
use serde::{Deserialize, Serialize};

use super::{ItemKey, Keeping, Offline, write_whole};

const UNFINISHED: &str = "keeping.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Unfinished {
    key: ItemKey,
    title: String,
    /// Why it failed; none, it's under way.
    error: Option<String>,
}

/// As kept in `dir`; none, or unreadable (said), none.
pub(super) fn read(dir: &Path) -> Vec<Unfinished> {
    let read = match std::fs::read(dir.join(UNFINISHED)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
        read => read.map_err(|e| e.to_string()),
    };
    read.and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())).unwrap_or_else(|error| {
        tracing::warn!(%error, "what was being kept offline can't be read: ask for it again");
        vec![]
    })
}

/// Each of `all`, failed.
pub(super) fn failed(all: &[Unfinished]) -> BTreeMap<ItemKey, Keeping> {
    let failed = |u: &Unfinished| {
        let error = Some(u.error.clone().unwrap_or_else(|| CUT_OFF.into()));
        let progress = KeepProgress { error, ..KeepProgress::default() };
        (u.key.clone(), Keeping { title: u.title.clone(), dir: String::new(), progress, rule: None })
    };
    all.iter().map(failed).collect()
}

impl Offline {
    /// Writes down what the user asked for that isn't kept, if it changed.
    pub(super) async fn note_unfinished(&self) {
        let mut written = self.unfinished.lock().await;
        let now: Vec<Unfinished> = {
            let keeping = self.keeping.locked();
            let theirs = keeping.iter().filter(|(_, k)| k.rule.is_none());
            let one = |(key, k): (&ItemKey, &Keeping)| Unfinished {
                key: key.clone(),
                title: k.title.clone(),
                error: k.progress.error.clone(),
            };
            theirs.map(one).collect()
        };
        if *written == now {
            return;
        }
        let text = serde_json::to_vec(&now).expect("what's being kept is plain JSON");
        match write_whole(&self.dir.join(UNFINISHED), &text).await {
            Ok(()) => *written = now,
            Err(error) => tracing::warn!(%error, "what's being kept offline isn't written down"),
        }
    }
}
