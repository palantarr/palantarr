//! A series' parts: the season a part names, as reports and requests give
//! it, and its seasons and episodes as an item lists them.

use palantarr_sdk::ItemPart;
use palantarr_titles::episode::{episode_id, episode_item_part, season_item_part, season_part};

#[test]
fn a_part_names_its_season_by_its_number() {
    assert_eq!(season_part("s2"), Some(2));
    assert_eq!(season_part(" S03 "), Some(3));
    assert_eq!(season_part("s0"), None, "no season 0 to search");
    assert_eq!(season_part("ep1"), None);
    assert_eq!(season_part("s1e2"), None, "an episode, not a season");
}

#[test]
fn an_episodes_id_is_its_season_and_number() {
    assert_eq!(episode_id(1, 3), "s1e3");
    assert_eq!(episode_id(0, 1), "s0e1", "a special is season 0's");
}

#[test]
fn an_episode_part_is_labelled_by_its_number_and_title() {
    let pilot = episode_item_part(1, 1, Some("Pilot"), true, true, Some("2008-01-20".into()));
    assert_eq!(
        pilot,
        ItemPart {
            id: "s1e1".into(),
            label: "E01 · Pilot".into(),
            kind: Some("episode".into()),
            number: Some(1),
            available: true,
            released: Some("2008-01-20".into()),
            ..Default::default()
        }
    );
    let untitled = episode_item_part(2, 13, Some(""), false, false, None);
    assert_eq!(untitled.label, "Episode 13 (unmonitored)");
    assert!(!untitled.available && untitled.released.is_none());
}

#[test]
fn a_season_part_holds_its_episodes_and_is_on_hand_when_all_are() {
    let episodes = vec![episode_item_part(1, 1, None, true, true, None)];
    let whole = season_item_part(1, 1, 1, episodes.clone());
    assert_eq!((whole.id.as_str(), whole.label.as_str()), ("s1", "Season 1 (1/1)"));
    assert_eq!((whole.kind.as_deref(), whole.number), (Some("season"), Some(1)));
    assert!(whole.available);
    assert_eq!(whole.parts, episodes);
    let partly = season_item_part(2, 3, 7, vec![]);
    assert_eq!(partly.label, "Season 2 (3/7)");
    assert!(!partly.available);
    let uncounted = season_item_part(0, 0, 0, vec![]);
    assert_eq!(uncounted.label, "Season 0");
    assert!(!uncounted.available, "nothing to have is not all of it");
}
