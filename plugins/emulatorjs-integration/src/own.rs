//! What a user takes away of what's kept for them: which game each save and
//! state is of, and the bytes as the file another emulator opens. Brought
//! back, a game with another id here has its keys made of that.

use palantarr_sdk::{
    BringDoc, BroughtDoc, CONFLICT_INFIX, NamesUsers, PlainFile, StoredDoc, UserData, UserDocOf, UserItem,
    runtime::{PluginError, PluginStore},
};

use crate::{KEPT, Kept, KeptDoc, SRAM, conflict_of, files, sanitize_key};

/// Its own collections that name users.
pub(crate) fn names_users() -> Vec<NamesUsers> {
    vec![NamesUsers::not_theirs("state", "whose the Saves folder on that machine was, to keep it from others")]
}

/// The caller's documents, each as what it is.
pub(crate) async fn take(store: &PluginStore) -> Result<UserData, PluginError> {
    let mut docs = vec![];
    for kept in &KEPT {
        for doc in store.list_all::<KeptDoc>(kept.collection, "", None).await? {
            docs.extend(said(kept, doc));
        }
    }
    Ok(UserData { docs, records: vec![] })
}

/// What a kept document is; none, it's of no game.
fn said(kept: &Kept, doc: StoredDoc<KeptDoc>) -> Option<UserDocOf> {
    let (game, slot) = game_of(kept, &doc.key)?;
    let (plugin, item_id) = game.split_once(':')?;
    let title = doc.value.title.clone().filter(|t| !t.trim().is_empty());
    let stem = doc.value.rom().map(files::stem).or_else(|| title.clone()).unwrap_or_else(|| item_id.to_owned());
    // Beside the save it's a copy of, by when it was written.
    let when = doc.key.split_once(CONFLICT_INFIX).map(|(_, at)| format!(" ({at})")).unwrap_or_default();
    let plain = match slot {
        None => PlainFile { name: format!("{stem}{when}.srm"), field: Some("data".into()) },
        Some(slot) => PlainFile { name: format!("{stem} slot {slot}{when}.state.gz"), field: None },
    };
    let item = UserItem { plugin: plugin.into(), media_type: String::new(), item_id: item_id.into() };
    let collection = kept.collection.into();
    Some(UserDocOf { collection, title, item: Some(item), plain: Some(plain), key: doc.key })
}

/// The game a key is of, and its slot, a state's.
fn game_of<'k>(kept: &Kept, key: &'k str) -> Option<(&'k str, Option<&'k str>)> {
    let of = conflict_of(key).map_or(key, |(of, _)| of);
    match kept.collection {
        c if c == SRAM.collection => Some((of, None)),
        _ if kept.files => of.rsplit_once(':').map(|(game, slot)| (game, Some(slot))),
        _ => None,
    }
}

/// A document as it's kept here, under its game's id here.
pub(crate) fn fit(doc: BringDoc) -> Result<BroughtDoc, PluginError> {
    let (of, moved) = (doc.key.clone(), doc.moved().is_some());
    let says_game = |doc: &BringDoc| {
        let kept = KEPT.iter().find(|k| k.collection == doc.collection)?;
        game_of(kept, &doc.key).map(|(game, _)| game.len())
    };
    let brought = doc.rekeyed(says_game);
    let brought = brought.ok_or_else(|| PluginError::BadRequest(format!("{of} isn't a game's")))?;
    let key = if moved { sanitize_key(&brought.key)? } else { brought.key };
    Ok(BroughtDoc { key, value: brought.value })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn doc(collection: &str, key: &str) -> BringDoc {
        let item = |plugin: &str, item_id: &str| {
            Some(UserItem { plugin: plugin.into(), media_type: String::new(), item_id: item_id.into() })
        };
        let (from, to) = (item("games", "g1"), item("shelf", "77"));
        BringDoc { collection: collection.into(), key: key.into(), value: json!({}), from, to }
    }

    #[test]
    fn a_save_a_state_and_a_copy_go_to_the_games_id_here() {
        let key = |collection: &str, of: &str| fit(doc(collection, of)).map(|d| d.key).ok();
        assert_eq!(key("sram", "games:g1").as_deref(), Some("shelf:77"));
        assert_eq!(key("saves", "games:g1:2").as_deref(), Some("shelf:77:2"));
        let copy = "#conflict-20261214T101112.345Z";
        let beside = format!("games:g1{copy}");
        assert_eq!(key("sram", &beside), Some(format!("shelf:77{copy}")));
        assert_eq!(key("settings", "all"), None, "of no game");
    }
}
