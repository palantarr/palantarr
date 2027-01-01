//! The files of a library that can't be whole, by their own structure
//! ([`palantarr_probe::broken`]): a scan looks at each once, until it
//! changes, and its title says so, for a person to put right. Nothing is
//! removed, moved or fetched again for it, and its title stands as it did.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use palantarr_probe::Broken;
use palantarr_sdk::runtime::{PluginError, blocking};
use palantarr_sdk::{CheckOutcome, DocFilter, DocQuery, Field, FieldKind, FilterOp, Item, PluginCheck};
use serde_json::{Value, json};

use crate::file_tags::FileRecord;
use crate::jobs::a_few;
use crate::{Collection, path};

/// The field of a title with such a file: why, in a word or two, of each.
pub const FIELD: &str = "broken";
/// The check that says which there are.
pub const CHECK: &str = "whole-files";
/// How many files are looked at before what's found is kept.
const FILES_AT_ONCE: usize = 50;

/// [`FIELD`], as a media type declares it.
pub fn field() -> Field {
    Field::new(FIELD, "Broken file", FieldKind::Tags).unsorted()
}

/// [`CHECK`], as a manifest declares it.
pub fn declared() -> PluginCheck {
    PluginCheck { id: CHECK.into(), label: "Files that can be whole".into() }
}

/// Looks at each file of the library at `root` that's kept
/// ([`FileRecord`]) and hasn't been since it changed. One that can't be read
/// now is left for the next scan.
pub async fn look_over(root: &Path) -> Result<(), PluginError> {
    let records = Collection::<FileRecord>::default();
    let new = DocQuery::default().and(DocFilter::new("looked", FilterOp::Ne, true));
    let new: Vec<String> = records.query(&new).await?.into_iter().map(|r| r.path).collect();
    for (n, batch) in new.chunks(FILES_AT_ONCE).enumerate() {
        tracing::info!(done = n * FILES_AT_ONCE, of = new.len(), "looking whether files are whole");
        let (at, files) = (root.to_owned(), batch.to_vec());
        let look = move || {
            let said = |file: String| {
                let found = palantarr_probe::broken(&at.join(&file));
                (file, found)
            };
            files.into_iter().map(said).collect::<Vec<_>>()
        };
        for (file, found) in blocking(look).await.map_err(PluginError::upstream)? {
            match found {
                Ok(broken) => keep(&records, &file, broken).await?,
                Err(e) => tracing::warn!(file, error = %e, "not looked at for whether it's whole"),
            }
        }
    }
    Ok(())
}

async fn keep(records: &Collection<FileRecord>, file: &str, broken: Option<Broken>) -> Result<(), PluginError> {
    let id = path::id(file);
    let _held = records.held(&id).await?;
    if let Some(r) = records.get(&id).await? {
        records.put(&FileRecord { looked: true, broken, ..r }).await?;
    }
    Ok(())
}

/// The library's files that can't be whole, each with why, by path.
async fn found() -> Result<BTreeMap<String, Broken>, PluginError> {
    let asked = DocQuery::default().and(DocFilter::new("broken", FilterOp::Ne, Value::Null));
    let kept = Collection::<FileRecord>::default().query(&asked).await?;
    Ok(kept.into_iter().filter_map(|r| Some((r.path, r.broken?))).collect())
}

/// Each file of the library that can't be whole, and why.
pub async fn said() -> Result<Vec<String>, PluginError> {
    Ok(found().await?.into_iter().map(|(file, broken)| format!("{file}: {}", broken.why())).collect())
}

/// Gives each of `items` with such a file its [`FIELD`].
pub async fn overlay<'a>(items: impl IntoIterator<Item = &'a mut Item>) -> Result<(), PluginError> {
    let broken = found().await?;
    for item in items {
        let why: BTreeSet<&str> =
            item.files.iter().filter_map(|f| broken.get(&f.name)).map(|broken| broken.label()).collect();
        if !why.is_empty() {
            item.fields.insert(FIELD.into(), json!(why));
        }
    }
    Ok(())
}

/// [`CHECK`]'s outcome: failed while there's any such file, naming a few.
pub async fn check() -> Result<CheckOutcome, PluginError> {
    let said = said().await?;
    if said.is_empty() {
        return Ok(CheckOutcome::ok("No file is unfinished, cut short or without its index"));
    }
    Ok(CheckOutcome::failed(format!(
        "{} file(s) can't be whole: {}. Each one's title says so (Broken file, a library's filter). They're left as \
         they are: put a whole file in its place, or pick another release",
        said.len(),
        a_few(&said)
    )))
}
