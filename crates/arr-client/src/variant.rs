//! An *arr instance's variant ([`palantarr_sdk::variant`]): the tag (`4k`)
//! every title it holds carries, so a second instance of the same *arr
//! (its own copy of the plugin) merges with the first.

use std::collections::BTreeMap;

use palantarr_sdk::{CalendarEntry, Item, ItemRef, Resolved, Setting, runtime::PluginError, variant};
use serde_json::Value;

/// The variant of one instance of the *arr `arr` (`"Radarr"`): none, or
/// the tag its settings give it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    arr: &'static str,
    tag: Option<String>,
}

impl Variant {
    /// `arr`'s instance tagged `tag` (none for `None`).
    pub fn new(arr: &'static str, tag: Option<&str>) -> Self {
        Variant { arr, tag: tag.map(str::to_owned) }
    }

    /// The setting, for `arr`'s `titles` (each a `title`): e.g.
    /// `("Radarr", "films", "film")`.
    pub fn setting(arr: &str, titles: &str, title: &str) -> Setting {
        variant::setting(arr, titles, title)
    }

    /// `arr`'s instance as its `settings` tag it; blank is none.
    pub fn read(arr: &'static str, settings: &Resolved) -> Self {
        Variant { arr, tag: variant::read(settings) }
    }

    /// The tag, if it has one.
    pub fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }

    /// Refuses a reference to a variant this instance doesn't hold: one
    /// naming none is its own.
    pub fn serves(&self, asked: Option<&str>) -> Result<(), PluginError> {
        variant::serves(self.tag(), asked, self.arr)
    }

    /// Whether `item` is this instance's to answer for.
    pub fn holds(&self, item: &ItemRef) -> bool {
        self.serves(item.variant.as_deref()).is_ok()
    }

    /// `item` as this instance has it ([`variant::tagged`]).
    pub fn tagged(&self, item: Item) -> Item {
        variant::tagged(self.tag(), item)
    }

    /// `entry` as this instance dates it ([`variant::dated`]).
    pub fn dated(&self, entry: CalendarEntry) -> CalendarEntry {
        variant::dated(self.tag(), entry)
    }

    /// Each of `entries` as this instance dates it.
    pub fn dated_all(&self, entries: impl IntoIterator<Item = CalendarEntry>) -> Vec<CalendarEntry> {
        entries.into_iter().map(|e| self.dated(e)).collect()
    }

    /// A dataset `row` with this instance's tag, if it has one.
    pub fn put(&self, row: &mut BTreeMap<String, Value>) {
        variant::put(self.tag(), row);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_is_read_from_its_setting_trimmed_and_blank_is_none() {
        let read_as = |v: &str| {
            let stored = BTreeMap::from([(variant::FIELD.to_owned(), json!(v))]);
            let setting = Variant::setting("Acme", "films", "film");
            Variant::read("Acme", &Resolved::resolve("p", &[setting], &stored, |_| None))
        };
        assert_eq!(read_as(" 4k ").tag(), Some("4k"));
        assert_eq!(read_as("  "), Variant::new("Acme", None));
    }

    #[test]
    fn it_holds_its_own_and_refuses_another_by_its_name() {
        let plain = Variant::new("Acme", None);
        let four_k = Variant::new("Acme", Some("4k"));
        let asked = |v: Option<&str>| ItemRef { variant: v.map(str::to_owned), ..ItemRef::new("film", "1") };
        assert!(plain.holds(&asked(None)) && four_k.holds(&asked(None)) && four_k.holds(&asked(Some("4K"))));
        assert!(!plain.holds(&asked(Some("4k"))) && !four_k.holds(&asked(Some("hd"))));
        let refused = four_k.serves(Some("hd")).unwrap_err();
        assert!(matches!(refused, PluginError::BadRequest(m) if m == "no Acme instance for variant \"hd\""));
    }

    #[test]
    fn what_it_answers_carries_its_tag() {
        let four_k = Variant::new("Acme", Some("4k"));
        let item = Item { subtitle: Some("1999".into()), available: true, ..Default::default() };
        assert_eq!(four_k.tagged(item.clone()).available_variants, ["4k"]);
        assert_eq!(Variant::new("Acme", None).tagged(item.clone()), item);
        let entry = CalendarEntry { subtitle: Some("S01E01".into()), ..Default::default() };
        assert_eq!(four_k.dated(entry.clone()).subtitle.as_deref(), Some("S01E01 · 4k"));
        assert_eq!(
            four_k.dated_all([entry]),
            [four_k.dated(CalendarEntry { subtitle: Some("S01E01".into()), ..Default::default() })]
        );
        let mut row = BTreeMap::new();
        four_k.put(&mut row);
        assert_eq!(row[variant::FIELD], "4k");
    }
}
