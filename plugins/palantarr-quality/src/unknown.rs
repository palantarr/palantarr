//! What the settings name that nothing here knows: a term no release's name
//! can match, a score for a custom format there isn't. Judging leaves each
//! out; the check and a list entry's test say it, and what is known. (What
//! has a fixed set of values, a quality or a language, is a choice of them:
//! the settings refuse any other.)

use palantarr_sdk::{CheckOutcome, Setting, runtime::Plugin, runtime::PluginError};
use serde_json::Value;

use crate::{
    CustomFormat, Quality,
    terms::{Term, formats_from, terms, unscored},
};

/// Everything the settings (each by its name) name that isn't known: where,
/// what, and what is.
pub fn unknown<'a>(setting: impl Fn(&str) -> Option<&'a Value>) -> Vec<String> {
    let formats = formats_from(setting("customFormats"));
    let settings = Quality.manifest().settings;
    let mut said = among(&settings, &setting, &formats);
    for s in settings.iter().filter(|s| !s.fields.is_empty()) {
        for entry in setting(&s.id).and_then(Value::as_array).into_iter().flatten() {
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("one with no name");
            let of_entry = among(&s.fields, |k| entry.get(k), &formats);
            said.extend(of_entry.into_iter().map(|why| format!("{}, {name}: {why}", s.label)));
        }
    }
    said
}

/// What `settings`, valued by `value`, name that isn't known, each by its
/// label.
fn among<'a>(settings: &[Setting], value: impl Fn(&str) -> Option<&'a Value>, formats: &[CustomFormat]) -> Vec<String> {
    let of = |s: &Setting| match s.id.as_str() {
        "formatScores" => unscored(value(&s.id), formats),
        "preferredWords" | "rejectWords" | "requiredWords" | "terms" | "exclude" => {
            terms(value(&s.id)).iter().filter_map(Term::unknown).collect()
        }
        _ => vec![],
    };
    settings.iter().flat_map(|s| of(s).into_iter().map(|why| format!("{}: {why}", s.label))).collect()
}

/// The check of one `entry` of the list setting `id`, beside the custom
/// formats that are saved.
pub fn tested(id: &str, entry: &Value, formats: Option<&Value>) -> Result<CheckOutcome, PluginError> {
    let settings = Quality.manifest().settings;
    let list = settings.iter().find(|s| s.id == id && s.testable);
    let list = list.ok_or_else(|| PluginError::BadRequest(format!("setting {id} is not testable")))?;
    Ok(CheckOutcome::known(&among(&list.fields, |k| entry.get(k), &formats_from(formats))))
}
