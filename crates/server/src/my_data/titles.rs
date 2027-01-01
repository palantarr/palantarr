//! Which item here one named elsewhere is: the user's libraries, and what
//! a plugin answers of an item in none (asked for, not held). Ids are
//! compared as the merge does, as opaque pairs.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use palantarr_sdk::{Failure, Item, ItemRef, UserItem, external_id, service};

use super::{format::TitleLine, tables::fields_of};
use crate::{
    api::AppState,
    auth::User,
    broker::Types,
    media::{self, Deadline, Who},
};

/// How long the libraries, or one item, get to answer.
const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// The titles the user is shown here.
pub struct Titles {
    all: Vec<TitleLine>,
    /// By a plugin's own id, whatever its media type.
    by_item: HashMap<(String, String), Vec<usize>>,
    /// By media type and one external id.
    by_id: HashMap<(String, String, String), usize>,
    /// The fields found with them, by media type.
    wanted: HashMap<String, BTreeSet<String>>,
    /// The plugins whose library couldn't be read.
    pub failures: Vec<Failure>,
}

/// What an item named elsewhere is here.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Here(UserItem),
    /// Nothing, and why.
    No(String),
}

impl Titles {
    /// As the libraries are now, by what the policies let `user` see.
    /// Each with the fields `wanted` of its media type.
    pub async fn read(s: &AppState, user: &User, wanted: HashMap<String, BTreeSet<String>>) -> Titles {
        let deadline = Deadline::after(WAIT);
        let plugins = media::with(s, service::LIBRARY, &Types::All, user).await;
        let who = Who { http: s.registry.http(), user, grants: &s.grants };
        let (answers, mut failures) = media::libraries(s, who, &plugins, deadline).await;
        let items = media::visible_merged(s, user, deadline, &answers, &mut failures).await;
        let mut titles = Titles { all: vec![], by_item: HashMap::new(), by_id: HashMap::new(), wanted, failures };
        for i in items {
            for (plugin, item_id) in i.everywhere() {
                titles.add(TitleLine {
                    item: UserItem {
                        plugin: plugin.to_owned(),
                        media_type: i.media_type().to_owned(),
                        item_id: item_id.to_owned(),
                    },
                    title: i.title().to_owned(),
                    external_ids: i.external_ids().map(|(s, v)| (s.to_owned(), v.to_owned())).collect(),
                    fields: fields_of(titles.wanted.get(i.media_type()), |id| i.field(id)),
                });
            }
        }
        titles
    }

    fn add(&mut self, title: TitleLine) {
        let at = self.all.len();
        let UserItem { plugin, media_type, item_id } = &title.item;
        self.by_item.entry((plugin.clone(), item_id.clone())).or_default().push(at);
        for (scheme, value) in ids(&title.external_ids) {
            self.by_id.entry((media_type.clone(), scheme, value)).or_insert(at);
        }
        self.all.push(title);
    }

    /// The item `plugin` has by its own id, in a library or as it answers.
    pub async fn of(&self, s: &AppState, user: &User, item: &UserItem) -> Option<TitleLine> {
        let named = self.by_item.get(&(item.plugin.clone(), item.item_id.clone()));
        let is_it = |t: &&TitleLine| item.media_type.is_empty() || t.item.media_type == item.media_type;
        match named.into_iter().flatten().map(|&at| &self.all[at]).find(is_it) {
            Some(t) => Some(t.clone()),
            None => looked_up(s, user, item, &self.wanted).await,
        }
    }

    /// A title by one of its external ids.
    pub fn by_ids(&self, media_type: &str, external_ids: &BTreeMap<String, String>) -> Option<&TitleLine> {
        ids(external_ids)
            .find_map(|(scheme, value)| self.by_id.get(&(media_type.to_owned(), scheme, value)))
            .map(|&at| &self.all[at])
    }

    /// The item here that `there` is: the one of the same id, unless it's
    /// another title's now, or one sharing an external id.
    pub async fn find(&self, s: &AppState, user: &User, there: &TitleLine) -> Found {
        if let Some(same) = self.of(s, user, &there.item).await
            && agree(&same, there)
        {
            return Found::Here(same.item);
        }
        if let Some(t) = self.by_ids(&there.item.media_type, &there.external_ids) {
            return Found::Here(t.item.clone());
        }
        let unread: Vec<&str> = self.failures.iter().map(|f| f.plugin.as_str()).collect();
        Found::No(match (unread.is_empty(), there.external_ids.is_empty()) {
            (false, _) => format!("not found here, and {} couldn't be asked", unread.join(", ")),
            (true, false) => "no title here has one of its ids".into(),
            (true, true) => "it isn't here, and it has no ids to find it by".into(),
        })
    }
}

fn ids(external_ids: &BTreeMap<String, String>) -> impl Iterator<Item = (String, String)> {
    external_ids.iter().filter_map(|(s, v)| external_id(s, v))
}

/// Whether two items of the same plugin's same id are one title: they
/// share an external id, or, where either has none, their name.
fn agree(a: &TitleLine, b: &TitleLine) -> bool {
    let (of_a, of_b): (Vec<_>, Vec<_>) = (ids(&a.external_ids).collect(), ids(&b.external_ids).collect());
    if of_a.is_empty() || of_b.is_empty() {
        return a.title.trim().to_lowercase() == b.title.trim().to_lowercase();
    }
    of_a.iter().any(|id| of_b.contains(id))
}

/// `item` as its plugin answers of it now, if the user may see it.
async fn looked_up(
    s: &AppState,
    user: &User,
    item: &UserItem,
    wanted: &HashMap<String, BTreeSet<String>>,
) -> Option<TitleLine> {
    let p = s.registry.find(&item.plugin).filter(|p| p.manifest.offers(service::LOOKUP))?;
    let types: Vec<String> = match item.media_type.as_str() {
        "" => p.manifest.media_types.iter().map(|t| t.id.clone()).collect(),
        one => vec![one.to_owned()],
    };
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    for media_type in types.into_iter().filter(|t| user.types.has(t)) {
        let asked = ItemRef::new(media_type, &item.item_id);
        let answer = s.breaker.call::<Option<Item>, _>(who, &p, service::LOOKUP, &asked, Deadline::after(WAIT)).await;
        match answer {
            Ok(Some(found)) => {
                let seen = media::may_see(s, user, &p, &asked).await;
                return seen.is_ok_and(|seen| seen.allowed).then(|| TitleLine {
                    fields: fields_of(wanted.get(&found.media_type), |id| found.fields.get(id)),
                    item: UserItem { media_type: found.media_type, ..item.clone() },
                    title: found.title,
                    external_ids: found.external_ids,
                });
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(plugin = %item.plugin, error = %e, "my data: an item couldn't be looked up");
                return None;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(name: &str, ids: &[(&str, &str)]) -> TitleLine {
        TitleLine {
            title: name.into(),
            external_ids: ids.iter().map(|(s, v)| ((*s).to_owned(), (*v).to_owned())).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_same_id_is_the_same_title_only_when_its_ids_or_name_agree() {
        let here = title("Orbit Line", &[("filmref", "7"), ("other", "x")]);
        assert!(agree(&here, &title("Renamed", &[("FilmRef ", " 7")])));
        assert!(!agree(&here, &title("Orbit Line", &[("filmref", "8")])), "another title has its id now");
        assert!(agree(&here, &title("orbit line ", &[])));
        assert!(!agree(&here, &title("Cinder", &[])));
    }
}
