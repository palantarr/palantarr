//! Which title holds each file of the library through a run: a file stays
//! its title's, and is recycled only for another of that title's or because
//! a person asked.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use palantarr_manager::testing::ledger::Recycled;
use serde_json::Value;

use super::files_in;

/// The records of a manager's titles, by id.
type Records = BTreeMap<String, Value>;

/// Who holds what, as of the last look.
pub(super) struct Holders {
    library: PathBuf,
    /// Whether the library's disk ignores case.
    pub(super) ignores_case: bool,
    /// The ids of the titles each of the library's paths is held by.
    held: BTreeMap<String, BTreeSet<String>>,
    /// Each of the library's files, by its path: its digest, and the ids of
    /// the titles the last scan had it held by.
    files: BTreeMap<String, (String, BTreeSet<String>)>,
    /// The ids of the titles a file new to the library was brought for since
    /// the last scan.
    brought: BTreeSet<String>,
    /// The titles a person said a file is of, by the name it was written
    /// under.
    said: BTreeMap<String, BTreeSet<usize>>,
}

/// Whether `folder`'s disk takes two names that differ in case for one.
fn ignores_case(folder: &Path) -> bool {
    let probe = folder.join("probe");
    std::fs::write(&probe, "").expect("a probe");
    let ignores = folder.join("PROBE").exists();
    std::fs::remove_file(probe).expect("removed");
    ignores
}

impl Holders {
    pub(super) fn new(library: &Path) -> Self {
        Self {
            library: library.into(),
            ignores_case: ignores_case(library),
            held: BTreeMap::new(),
            files: BTreeMap::new(),
            brought: BTreeSet::new(),
            said: BTreeMap::new(),
        }
    }

    /// A person says the file written as `name` is title `of`.
    pub(super) fn say(&mut self, name: String, of: usize) {
        self.said.entry(name).or_default().insert(of);
    }

    /// A person puts `file` with another title's: it's its last one's no
    /// longer.
    pub(super) fn let_go(&mut self, file: &Path) {
        self.files.remove(&self.path(file));
    }

    /// The titles a person said the file written as `name` is of.
    pub(super) fn said(&self, name: &str) -> BTreeSet<usize> {
        self.said.get(name).cloned().unwrap_or_default()
    }

    /// `path`, as the library's disk has it.
    fn path(&self, path: &Path) -> String {
        let path = path.strip_prefix(&self.library).unwrap_or(path).to_string_lossy().replace('\\', "/");
        if self.ignores_case { path.to_lowercase() } else { path }
    }

    /// Holds a step to what it did with the library's files, `library` now,
    /// each by its digest: of `recycled`, each made way for another its
    /// title has (beside each, the ids of those it's rightly of), or was a
    /// title's a person `removed`.
    pub(super) fn look(
        &mut self,
        records: &Records,
        library: &BTreeMap<PathBuf, String>,
        recycled: &[(BTreeSet<String>, Recycled)],
        removed: bool,
    ) -> Result<(), String> {
        let mut held: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (id, record) in records {
            let mut files = vec![];
            files_in(record, &mut files);
            for (path, _) in files {
                held.entry(self.path(Path::new(&path))).or_default().insert(id.clone());
            }
        }
        let has_one = |id: &str| library.keys().any(|f| held.get(&self.path(f)).is_some_and(|h| h.contains(id)));
        for (fits, gone) in recycled {
            let holders = self.holders(gone);
            let left: Vec<&String> = holders.iter().filter(|id| records.contains_key(*id)).collect();
            let replaced = match left.as_slice() {
                [] if removed && !holders.is_empty() => true,
                [] => fits.iter().any(|id| has_one(id)),
                [id] => has_one(id),
                _ => false,
            };
            if !replaced {
                return Err(format!(
                    "recycled though nothing took its place: {gone:?}, held by {holders:?}: {records:#?}"
                ));
            }
        }
        self.held = held;
        self.follow(library);
        Ok(())
    }

    /// Has each file of the `library` be whose it was: at its place still, or
    /// moved from one now empty. One brought there since is no one's yet.
    fn follow(&mut self, library: &BTreeMap<PathBuf, String>) {
        let mut before = std::mem::take(&mut self.files);
        let now: Vec<_> = library.iter().map(|(file, digest)| (self.path(file), digest)).collect();
        let (stayed, new): (Vec<_>, Vec<_>) =
            now.into_iter().partition(|(at, digest)| before.get(at).is_some_and(|(had, _)| had == *digest));
        self.files = stayed.into_iter().filter_map(|(at, _)| before.remove_entry(&at)).collect();
        for (at, digest) in new {
            let from = before.iter().find(|(_, (had, _))| had == digest).map(|(from, _)| from.clone());
            if from.is_none() {
                self.brought.extend(self.held.get(&at).into_iter().flatten().cloned());
            }
            let whose = from.and_then(|from| before.remove(&from)).map(|(_, whose)| whose).unwrap_or_default();
            self.files.insert(at, (digest.clone(), whose));
        }
    }

    /// The ids of the titles whose `gone` was: as the last scan had it, else
    /// by where it was.
    fn holders(&self, gone: &Recycled) -> BTreeSet<String> {
        let from: Vec<String> = gone.from.iter().map(|f| self.path(f)).collect();
        let scanned = from.iter().filter_map(|at| self.files.get(at).filter(|(had, _)| *had == gone.sha1));
        let scanned: BTreeSet<String> = scanned.flat_map(|(_, whose)| whose.clone()).collect();
        if !scanned.is_empty() {
            return scanned;
        }
        from.iter().filter_map(|at| self.held.get(at)).flatten().cloned().collect()
    }

    /// Holds a scan to leaving each file of the library its title's, while
    /// that's kept. What a person moved is known only then. One left by a
    /// title brought another since is what its name says.
    pub(super) fn scanned(&mut self, records: &Records) -> Result<(), String> {
        let brought = std::mem::take(&mut self.brought);
        for (at, (_, whose)) in &mut self.files {
            let Some(now) = self.held.get(at) else { continue };
            let replaced = !whose.is_disjoint(&brought);
            if whose.iter().any(|id| records.contains_key(id)) && whose.is_disjoint(now) && !replaced {
                return Err(format!("{at} was {whose:?}'s, and is {now:?}'s now: {records:#?}"));
            }
            whose.clone_from(now);
        }
        Ok(())
    }
}
