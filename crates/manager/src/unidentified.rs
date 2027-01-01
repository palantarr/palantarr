//! Kept titles the catalogue gave no ids for when their files were found:
//! their files identified again on later scans, a bounded few times.

use palantarr_sdk::{Candidate, IdentifyItem, runtime::PluginError};
use serde::{Deserialize, Serialize};

use crate::{Asking, Collection, Keyed, Named, OnDisk, Requestable, identify::files_identified, path};

/// How many scans identify a kept title's file again while its title has
/// no catalogue ids ([`identified_again`]): those the catalogue answered
/// about, not those it couldn't be asked about.
pub const IDENTIFY_TRIES: u32 = 3;

/// A kept title's file identified again ([`identified_again`]), and how
/// many scans have.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unidentified {
    /// [`path::id`] of its path.
    pub id: String,
    pub path: String,
    pub tries: u32,
}

impl Keyed for Unidentified {
    const COLLECTION: &'static str = "unidentified";
    fn key(&self) -> &str {
        &self.id
    }
}

/// The `kept` titles' files, each with what it's kept as: those whose
/// titles have no catalogue ids identified again, together, as
/// [`identify_files`](crate::identify_files) does (`name`, the manager's
/// identify, first), the catalogue asked as the scan's `asking` asks it;
/// each on at most [`IDENTIFY_TRIES`] scans that could ask about it. Each,
/// in order, its best candidate when that's the title it's kept as
/// ([`Named::is`]) and has the catalogue's ids; none otherwise. A file no
/// longer passed, or passed with ids, has its tries forgotten.
pub async fn identified_again(
    media_type: &str,
    kept: &[(std::path::PathBuf, Named)],
    name: impl FnMut(&IdentifyItem) -> Option<Candidate>,
    asking: &mut Asking,
) -> Result<Vec<Option<Candidate>>, PluginError> {
    let tried = Collection::<Unidentified>::default();
    let mut was: std::collections::HashMap<String, Unidentified> =
        tried.list().await?.into_iter().map(|u| (u.id.clone(), u)).collect();
    let mut asked: Vec<Option<OnDisk>> = Vec::with_capacity(kept.len());
    let mut trying = Vec::with_capacity(kept.len());
    for (file, named) in kept {
        let path = file.to_string_lossy().into_owned();
        let id = path::id(&path);
        let tries = match named.external_ids.is_empty() {
            true => was.remove(&id).map_or(0, |u| u.tries),
            false => IDENTIFY_TRIES,
        };
        let more = tries < IDENTIFY_TRIES;
        asked.push(more.then(|| (file.clone(), Default::default())));
        trying.push(more.then_some(Unidentified { id, path, tries: tries + 1 }));
    }
    for gone in was.into_keys() {
        tried.delete(&gone).await?;
    }
    if asked.iter().all(Option::is_none) {
        return Ok(vec![None; kept.len()]);
    }
    let found = files_identified(media_type, &asked, name, asking).await;
    let mut again = Vec::with_capacity(kept.len());
    for (((c, waits), (_, named)), tried_now) in found.into_iter().zip(kept).zip(trying) {
        // One it couldn't ask about hasn't been tried.
        if let Some(u) = tried_now.filter(|_| !waits) {
            tried.put(&u).await?;
        }
        again.push(c.filter(|c| !waits && !c.external_ids.is_empty() && named.is(&c.title, c.year)));
    }
    Ok(again)
}

/// The `kept` titles, each with its file, whose titles have no catalogue
/// ids (each `named` as it's kept), their files identified again
/// ([`identified_again`], as the scan's `asking` asks the catalogue):
/// those the catalogue now names, given its ids
/// ([`Described::took`](crate::Described::took)), to be kept.
pub async fn identify_kept<'a, T: Requestable + 'a>(
    media_type: &str,
    kept: impl IntoIterator<Item = (std::path::PathBuf, &'a T)>,
    named: impl Fn(&T) -> Named,
    name: impl FnMut(&IdentifyItem) -> Option<Candidate>,
    asking: &mut Asking,
) -> Result<Vec<T>, PluginError> {
    let (files, titles): (Vec<_>, Vec<_>) = kept.into_iter().map(|(file, t)| ((file, named(t)), t)).unzip();
    let found = identified_again(media_type, &files, name, asking).await?;
    Ok(found
        .into_iter()
        .zip(titles)
        .filter_map(|(c, t)| {
            let mut t = t.clone();
            t.about_mut().took(&c?);
            Some(t)
        })
        .collect())
}
