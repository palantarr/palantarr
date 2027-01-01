//! A plugin instance's variant: a tag (`4k`) every title it holds carries,
//! so its copy of a title merges with another instance's. A second
//! variant is a second copy of the plugin, under its own
//! `PALANTARR_PLUGIN_ID`; the server merges their items by `external_ids`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::plugin::PluginError;
use crate::{CalendarEntry, Field, FieldKind, Item, Resolved, Setting, SettingKind};

/// The setting's id, and the field its titles carry it in.
pub const FIELD: &str = "variant";

/// The setting, for `who`'s `titles` (each a `title`): e.g. `("Acme Films",
/// "films", "film")`.
pub fn setting(who: &str, titles: &str, title: &str) -> Setting {
    Setting::new(FIELD, "Variant", SettingKind::Text).describe(format!(
        "A tag this {who}'s {titles} carry as a variant, e.g. 4k, so they merge with another {who}'s copy \
         of the same {title}. A second {who} is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID"
    ))
}

/// The variant `settings` give the instance; blank is none.
pub fn read(settings: &Resolved) -> Option<String> {
    settings.text(FIELD).map(str::to_owned)
}

/// The field its titles carry it in.
pub fn field() -> Field {
    Field::new(FIELD, "Variant", FieldKind::Enum)
}

/// What of the variant `asked` is left for `who`'s own use once the
/// instance's variant (`mine`) has claimed it. Without one, all of it;
/// with one, nothing, and naming another is refused.
pub fn claim<'a>(mine: Option<&str>, asked: Option<&'a str>, who: &str) -> Result<Option<&'a str>, PluginError> {
    match (mine, asked) {
        (None, asked) => Ok(asked),
        (Some(m), Some(a)) if !m.eq_ignore_ascii_case(a) => Err(refused(who, a)),
        (Some(_), _) => Ok(None),
    }
}

/// Refuses a reference to a variant `who` doesn't hold: one naming none is
/// its own, and one naming any is refused when it holds none.
pub fn serves(mine: Option<&str>, asked: Option<&str>, who: &str) -> Result<(), PluginError> {
    claim(mine, asked, who)?.map_or(Ok(()), |a| Err(refused(who, a)))
}

/// `fields` with the instance's variant, if it has one.
pub fn put(mine: Option<&str>, fields: &mut BTreeMap<String, Value>) {
    if let Some(v) = mine {
        fields.insert(FIELD.into(), json!(v));
    }
}

/// `subtitle` followed by the instance's variant, if it has one.
pub fn subtitled(subtitle: Option<String>, mine: Option<&str>) -> Option<String> {
    match (subtitle, mine) {
        (Some(s), Some(v)) => Some(format!("{s} · {v}")),
        (None, Some(v)) => Some(v.to_owned()),
        (s, None) => s,
    }
}

/// `entry` as the instance holding `mine` dates it: its subtitle followed
/// by that variant.
pub fn dated(mine: Option<&str>, mut entry: CalendarEntry) -> CalendarEntry {
    entry.subtitle = subtitled(entry.subtitle.take(), mine);
    entry
}

/// `item` as the instance holding `mine` has it: that variant, on hand
/// when the item is, its files that variant, among its fields and after
/// its subtitle. Without one, as it was.
pub fn tagged(mine: Option<&str>, mut item: Item) -> Item {
    let Some(v) = mine else {
        return item;
    };
    put(mine, &mut item.fields);
    for f in &mut item.files {
        f.variant = Some(v.to_owned());
    }
    item.subtitle = subtitled(item.subtitle.take(), mine);
    item.variants = vec![v.to_owned()];
    item.available_variants = if item.available { vec![v.to_owned()] } else { vec![] };
    item
}

fn refused(who: &str, asked: &str) -> PluginError {
    PluginError::BadRequest(format!("no {who} instance for variant {asked:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemFile;

    #[test]
    fn an_instance_with_a_variant_claims_its_own_and_refuses_another() {
        assert_eq!(claim(Some("4k"), Some("4K"), "x").unwrap(), None);
        assert_eq!(claim(Some("4k"), None, "x").unwrap(), None);
        let refused = claim(Some("4k"), Some("hd"), "Films").unwrap_err();
        assert!(matches!(refused, PluginError::BadRequest(m) if m == "no Films instance for variant \"hd\""));
        // Without one, the variant asked is left whole for the plugin.
        assert_eq!(claim(None, Some("hd-1080p"), "x").unwrap(), Some("hd-1080p"));
        assert_eq!(claim(None, None, "x").unwrap(), None);
    }

    #[test]
    fn serving_refuses_any_variant_but_its_own() {
        assert!(serves(None, None, "x").is_ok() && serves(Some("4k"), None, "x").is_ok());
        assert!(serves(Some("4k"), Some("4K"), "x").is_ok());
        assert!(matches!(serves(None, Some("4k"), "x"), Err(PluginError::BadRequest(_))));
        assert!(matches!(serves(Some("4k"), Some("hd"), "x"), Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn its_variant_is_read_trimmed_and_blank_is_none() {
        let read_as = |v: &str| {
            let stored = BTreeMap::from([(FIELD.to_owned(), json!(v))]);
            read(&Resolved::resolve("p", &[setting("P", "films", "film")], &stored, |_| None))
        };
        assert_eq!(read_as(" 4k ").as_deref(), Some("4k"));
        assert_eq!(read_as("  "), None);
    }

    #[test]
    fn an_item_carries_the_variant_on_hand_only_when_it_is() {
        let item = |available| Item {
            subtitle: Some("1999".into()),
            available,
            files: vec![ItemFile::new("a.mkv", None)],
            ..Default::default()
        };
        let on_hand = tagged(Some("4k"), item(true));
        assert_eq!(
            (on_hand.variants.as_slice(), on_hand.available_variants.as_slice()),
            (&["4k".into()][..], &["4k".into()][..])
        );
        assert_eq!(on_hand.files[0].variant.as_deref(), Some("4k"));
        assert_eq!(on_hand.fields[FIELD], "4k");
        assert_eq!(on_hand.subtitle.as_deref(), Some("1999 · 4k"));
        let wanted = tagged(Some("4k"), item(false));
        assert_eq!(wanted.variants, ["4k"]);
        assert!(wanted.available_variants.is_empty());
        // Without one, as it was.
        assert_eq!(tagged(None, item(true)), item(true));
    }

    #[test]
    fn a_subtitle_is_followed_by_the_variant() {
        assert_eq!(subtitled(Some("S01E01".into()), Some("4k")).as_deref(), Some("S01E01 · 4k"));
        assert_eq!(subtitled(None, Some("4k")).as_deref(), Some("4k"));
        assert_eq!(subtitled(Some("1999".into()), None).as_deref(), Some("1999"));
        assert_eq!(subtitled(None, None), None);
        let entry = CalendarEntry { subtitle: Some("2026".into()), ..Default::default() };
        assert_eq!(dated(Some("4k"), entry).subtitle.as_deref(), Some("2026 · 4k"));
    }
}
