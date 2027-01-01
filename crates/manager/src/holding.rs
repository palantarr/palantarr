//! Which title holds a file of the library: one is recycled only when no
//! other title does, and one renamed in its case alone is still its
//! title's.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use palantarr_sdk::runtime::PluginError;

use crate::files::{self, holder_of};
use crate::{Collection, Fetched, History, Shelved, Shelves, off_runtime};

impl<T: Shelved> Collection<T> {
    /// Has each title kept with a file whose name was changed in its case
    /// alone, on a disk that ignores case, keep it as it's called now among
    /// the `listed` files of the library at `root`. By what the disk says is
    /// one file: where it heeds case, the two are two.
    pub(crate) async fn respelled(&self, root: &Path, listed: &[PathBuf]) -> Result<(), PluginError> {
        let rel = |f: &PathBuf| Some(f.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"));
        let listed: HashSet<String> = listed.iter().filter_map(rel).collect();
        let kept = self.list().await?;
        let held = kept.iter().flat_map(|t| t.held().into_iter().map(|f| (t.key().to_owned(), f)));
        let unlisted: Vec<(String, String)> = held.filter(|(_, f)| !listed.contains(f)).collect();
        if unlisted.is_empty() {
            return Ok(());
        }
        let root = root.to_path_buf();
        let now = off_runtime(move || {
            let mut named: HashMap<String, Vec<String>> = HashMap::new();
            for f in listed {
                named.entry(f.to_lowercase()).or_default().push(f);
            }
            let called = |f: &str| {
                let same = |n: &&String| palantarr_file_ops::same_entry(&root.join(f), &root.join(n));
                named.get(&f.to_lowercase())?.iter().find(same).cloned()
            };
            unlisted.into_iter().filter_map(|(key, f)| Some((key, called(&f)?, f))).collect::<Vec<_>>()
        })
        .await?;
        for (key, to, from) in now {
            let _held = self.held(&key).await?;
            let Some(mut title) = self.get(&key).await? else { continue };
            title.respelled(&from, &to);
            self.put(&title).await?;
        }
        Ok(())
    }
}

impl<T: Shelved + Fetched> Collection<T> {
    /// The title but `key` that holds the file at `path` in the library at
    /// `library_root`: its name, and its id.
    pub async fn holder(&self, library_root: &str, path: &str, key: &str) -> Result<Option<String>, PluginError> {
        let kept = self.list().await?;
        let others = kept.iter().filter(|t| t.key() != key);
        let files: Vec<(String, String)> = others
            .flat_map(|t| t.held().into_iter().map(move |f| (f, format!("{} ({})", t.name(), t.key()))))
            .collect();
        let files = files.iter().map(|(file, whose)| (file.as_str(), whose.clone())).collect();
        holder_of(library_root, path, files).await
    }

    /// Those of `files`, `key`'s, recycled from `shelves`: where each went.
    /// One another title holds is left where it is.
    pub async fn recycle(
        &self,
        shelves: Shelves<'_>,
        key: &str,
        files: Vec<String>,
    ) -> Result<Vec<String>, PluginError> {
        let mut own = vec![];
        for file in files {
            match self.holder(shelves.library_root, &file, key).await? {
                Some(whose) => tracing::info!(%file, %whose, "not recycled: another title has it"),
                None => own.push(file),
            }
        }
        files::recycle(shelves.library_root, shelves.recycle_dir, &own).await
    }

    /// `old`, the file of `title` that `new` replaced: recycled from
    /// `shelves`, unless another title holds it. What can't be, or isn't, is
    /// said in the title's history.
    pub async fn recycle_replaced(&self, history: &History, shelves: Shelves<'_>, title: &T, old: &str, new: &str) {
        let left = match self.holder(shelves.library_root, old, title.key()).await {
            Ok(None) => {
                let Shelves { library_root, recycle_dir } = shelves;
                return files::recycle_replaced(history, title.name(), library_root, recycle_dir, old, new).await;
            }
            Ok(Some(whose)) => format!("Left the replaced {old} where it is: it's the file of {whose} too"),
            Err(e) => format!("Couldn't recycle the replaced {old}: {e}"),
        };
        history.record_failure(title.name(), left).await;
    }
}
