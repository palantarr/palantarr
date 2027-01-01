//! A setting whose values are fixed: its [`Setting::options`], one or
//! [`Setting::several`] of them, for a setting and a list's field alike.

use serde_json::Value;

use super::{Setting, SettingKind};
use crate::ParamOption;

impl Setting {
    /// Its value is one of these, picked by label: `(value, label)` each.
    pub fn options<V: Into<String>, L: Into<String>>(mut self, options: impl IntoIterator<Item = (V, L)>) -> Self {
        self.options = options.into_iter().map(|(value, label)| ParamOption::new(value, label)).collect();
        self
    }

    /// Any number of its options at once, held as text with commas between.
    pub fn several(mut self) -> Self {
        self.several = true;
        self
    }

    /// `value` as this setting's kind and, if it has options, as one of
    /// them (or several, once each), written as the option is.
    pub(super) fn accept_one(&self, value: &Value) -> Option<Value> {
        let value = self.kind.accept(value)?;
        if self.options.is_empty() {
            return Some(value);
        }
        let text = value.as_str()?;
        if !self.several {
            return self.option(text).map(Value::from);
        }
        let mut picked: Vec<&str> = vec![];
        for named in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            let option = self.option(named)?;
            if !picked.contains(&option) {
                picked.push(option);
            }
        }
        (!picked.is_empty()).then(|| Value::from(picked.join(",")))
    }

    /// The option `text` names, whatever its case.
    fn option(&self, text: &str) -> Option<&str> {
        let text = text.trim();
        self.options.iter().map(|o| o.value.as_str()).find(|v| v.eq_ignore_ascii_case(text))
    }

    /// What a value of it is, as an admin is told it: its options by name,
    /// if it has them.
    pub(super) fn wanted(&self) -> String {
        if self.options.is_empty() {
            return self.kind.wanted().to_owned();
        }
        let named = |o: &ParamOption| {
            if o.label.eq_ignore_ascii_case(&o.value) { o.value.clone() } else { format!("{} ({})", o.value, o.label) }
        };
        let options: Vec<String> = self.options.iter().map(named).collect();
        let options = options.join(", ");
        if self.several {
            format!("any of these, with commas between: {options}")
        } else {
            format!("one of: {options}")
        }
    }

    /// What's wrong with its options, and with a default or an example of
    /// them.
    pub(super) fn option_problems(&self) -> Vec<String> {
        if self.options.is_empty() {
            return if self.several { vec!["several of no options".into()] } else { vec![] };
        }
        if self.kind != SettingKind::Text {
            return vec![format!("options are for a Text setting, not a {:?}", self.kind)];
        }
        let mut p = vec![];
        let mut seen = std::collections::HashSet::new();
        for o in &self.options {
            let value = o.value.as_str();
            if value.is_empty() || value.trim() != value || o.label.trim().is_empty() {
                p.push(format!("option {value:?}: a value without spaces around it, and a label"));
            }
            if self.several && value.contains(',') {
                p.push(format!("option {value:?}: no comma in one of several"));
            }
            if !seen.insert(value.to_ascii_lowercase()) {
                p.push(format!("option {value:?} is declared twice"));
            }
        }
        let example = self.example.as_ref().map(|e| Value::from(e.as_str()));
        for (what, given) in [("default", self.default.as_ref()), ("example", example.as_ref())] {
            if given.is_some_and(|v| self.accept_one(v).is_none()) {
                p.push(format!("the {what} isn't {}", self.wanted()));
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::super::{Resolved, SettingSource, problems};
    use super::*;

    fn cover() -> Setting {
        Setting::new("cover", "Cover", SettingKind::Text).options([("hard", "Hardback"), ("soft", "Soft")])
    }

    fn shades() -> Setting {
        Setting::new("shades", "Shades", SettingKind::Text)
            .options([("red", "Red"), ("green", "Green"), ("blue", "Blue")])
            .several()
    }

    fn shelves(field: Setting) -> Setting {
        Setting::new("shelves", "Shelves", SettingKind::List)
            .fields(vec![Setting::new("name", "Name", SettingKind::Text).required(), field])
    }

    #[test]
    fn a_value_is_one_of_the_options_as_the_option_is_written() {
        assert_eq!(cover().accept(&json!("hard")), Some(json!("hard")));
        assert_eq!(cover().accept(&json!(" Soft ")), Some(json!("soft")));
        for outside in [json!("paper"), json!("Hardback"), json!("hard,soft"), json!(""), json!(1)] {
            assert_eq!(cover().accept(&outside), None, "{outside}");
        }
    }

    #[test]
    fn several_are_each_one_of_the_options_once_and_in_the_order_given() {
        assert_eq!(shades().accept(&json!("blue, Red,,blue")), Some(json!("blue,red")));
        for outside in [json!("red,pink"), json!(","), json!(["red"])] {
            assert_eq!(shades().accept(&outside), None, "{outside}");
        }
    }

    #[test]
    fn a_lists_field_is_held_to_its_options_too() {
        let s = shelves(cover().default_value("hard"));
        assert_eq!(s.accept(&json!([{"name": "One"}])), Some(json!([{"name": "One", "cover": "hard"}])));
        assert_eq!(s.accept(&json!([{"name": "One", "cover": "SOFT"}])).unwrap()[0]["cover"], "soft");
        assert_eq!(s.accept(&json!([{"name": "One", "cover": "paper"}])), None);
    }

    #[test]
    fn a_refusal_names_the_options() {
        assert_eq!(cover().refusal(&json!("soft")), None);
        assert_eq!(cover().refusal(&json!("paper")).as_deref(), Some("Cover must be one of: hard (Hardback), soft"));
        assert_eq!(
            shades().refusal(&json!("pink")).as_deref(),
            Some("Shades must be any of these, with commas between: red, green, blue")
        );
        assert_eq!(
            shelves(cover()).refusal(&json!([{"name": "One", "cover": "paper"}])).as_deref(),
            Some("Shelves, entry 1: Cover must be one of: hard (Hardback), soft")
        );
    }

    #[test]
    fn one_set_outside_the_options_is_invalid_wherever_it_was_set() {
        let s = [cover().default_value("hard")];
        let env = |v: &'static str| move |_: &str| Some(v.to_owned());
        let paper = Resolved::resolve("acme", &s, &BTreeMap::new(), env("paper"));
        assert_eq!((paper.str("cover"), paper.sources["cover"]), (None, SettingSource::Invalid));
        let soft = Resolved::resolve("acme", &s, &BTreeMap::new(), env("Soft"));
        assert_eq!((soft.str("cover"), soft.sources["cover"]), (Some("soft"), SettingSource::Env));
    }

    #[test]
    fn a_default_and_an_example_are_among_the_options() {
        let said = |s: Setting| problems("acme", &[s]).join("\n");
        assert_eq!(said(cover().default_value("soft").example("hard")), "");
        assert_eq!(said(shades().default_value("red,blue")), "");
        assert_eq!(said(shelves(cover().default_value("hard"))), "");
        assert!(said(cover().default_value("paper")).contains("the default isn't one of: hard (Hardback), soft"));
        assert!(said(cover().example("paper")).contains("the example isn't one of"));
        assert!(said(shades().default_value("red,pink")).contains("the default isn't any of these"));
        let field = said(shelves(cover().default_value("paper")));
        assert!(field.contains("field \"cover\": the default isn't one of"), "{field}");
    }

    #[test]
    fn options_that_cant_be_picked_apart_are_problems() {
        let said = |s: Setting| problems("acme", &[s]).join("\n");
        let of = |options: &[(&str, &str)]| Setting::new("x", "X", SettingKind::Text).options(options.iter().copied());
        assert!(said(of(&[("a", "A"), ("A", "Again")])).contains("option \"A\" is declared twice"));
        assert!(said(of(&[("", "None")])).contains("option \"\""));
        assert!(said(of(&[("a", " ")])).contains("option \"a\""));
        assert!(said(of(&[("a,b", "Both")]).several()).contains("no comma"));
        assert!(said(Setting::new("x", "X", SettingKind::Text).several()).contains("several of no options"));
        let number = Setting::new("x", "X", SettingKind::Number).options([("1", "One")]);
        assert!(said(number).contains("options are for a Text setting"));
    }

    #[test]
    fn options_are_absent_unless_declared_and_text_to_an_older_reader() {
        let plain = serde_json::to_value(Setting::new("x", "X", SettingKind::Text)).unwrap();
        assert!(plain.get("options").is_none() && plain.get("several").is_none(), "{plain}");
        let told = serde_json::to_value(shades()).unwrap();
        assert_eq!((&told["kind"], &told["several"]), (&json!("text"), &json!(true)));
        assert_eq!(told["options"][0], json!({"value": "red", "label": "Red"}));
        assert_eq!(serde_json::from_value::<Setting>(told).unwrap(), shades());
    }
}
