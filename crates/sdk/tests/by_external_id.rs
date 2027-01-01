//! A library is indexed once per artwork request, and each title asked for
//! is one lookup in it.

use palantarr_sdk::{ArtworkLookup, ByExternalId};
use std::collections::BTreeMap;

fn ids(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
}

fn lookup(media_type: &str, pairs: &[(&str, &str)]) -> ArtworkLookup {
    ArtworkLookup { media_type: media_type.into(), external_ids: ids(pairs), roles: vec![], ..Default::default() }
}

#[test]
fn a_title_is_found_by_any_of_its_ids_of_its_own_media_type() {
    let library =
        [("a", "film", ids(&[("filmref", "1"), ("titleref", "T9")])), ("b", "show", ids(&[("filmref", "1")]))];
    let index = ByExternalId::new(library.iter().map(|(t, mt, ids)| (t, *mt, ids)));

    assert_eq!(index.find(&lookup("film", &[("titleref", "t9")])), Some(&"a"), "case aside");
    assert_eq!(index.find(&lookup("film", &[("showref", "5"), ("filmref", "1")])), Some(&"a"), "any id");
    assert_eq!(index.find(&lookup("show", &[("filmref", "1")])), Some(&"b"), "the same id, another type");
    assert_eq!(index.find(&lookup("film", &[("filmref", "2")])), None);
    assert_eq!(index.find(&lookup("book", &[("filmref", "1")])), None);
}

#[test]
fn the_first_title_holding_an_id_keeps_it() {
    let library = [("first", "film", ids(&[("filmref", "1")])), ("second", "film", ids(&[("filmref", "1")]))];
    let index = ByExternalId::new(library.iter().map(|(t, mt, ids)| (t, *mt, ids)));
    assert_eq!(index.find(&lookup("film", &[("filmref", "1")])), Some(&"first"));
}
