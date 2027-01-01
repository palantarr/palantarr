//! A plugin's settings: declared in its manifest, and resolved the same way
//! for every plugin: its environment, then what an admin stored in
//! palantarr, then the declared default.
//!
//! A setting's environment variable is `PALANTARR_<PLUGIN>_<SETTING>`, both
//! parts in SCREAMING_SNAKE_CASE: setting `apiKey` of plugin `acme` is
//! `PALANTARR_ACME_API_KEY`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ParamOption;

mod choices;

/// A setting a plugin declares.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Setting {
    /// e.g. `apiKey`, `api_key` or `api-key`: letters, digits, `_` and `-`,
    /// starting with a letter.
    pub id: String,
    pub label: String,
    pub kind: SettingKind,
    /// The plugin can't work without it.
    #[serde(default)]
    pub required: bool,
    /// Required with the other settings of this group: the plugin can't
    /// work until any one of them has a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_group: Option<String>,
    /// The value when nothing else sets it. Never for a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A value to show where it's asked for: the form's placeholder, the
    /// deployment files' examples. Never for a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Sub-fields for a [`SettingKind::List`] setting (each list item is a JSON
    /// object whose keys match these sub-fields).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Setting>,
    /// Whether the plugin implements `POST /v1/settings/test/{id}` so the UI
    /// can offer a per-entry Test action.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub testable: bool,
    /// Its text may be of several lines (a key file's), which a form's
    /// one-line field would lose.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiline: bool,
    /// The only values a text setting may have, each with the label it's
    /// picked by; none, any text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ParamOption>,
    /// Any number of the `options` at once: text, with commas between.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub several: bool,
}

impl Setting {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: SettingKind) -> Self {
        Setting {
            id: id.into(),
            label: label.into(),
            kind,
            required: false,
            required_group: None,
            default: None,
            description: None,
            example: None,
            fields: vec![],
            testable: false,
            multiline: false,
            options: vec![],
            several: false,
        }
    }
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    optional_setters!(
        required_group => required_group: String,
        default_value => default: Value,
        describe => description: String,
        example => example: String,
    );
    pub fn fields(mut self, fields: Vec<Setting>) -> Self {
        self.fields = fields;
        self
    }
    pub fn testable(mut self) -> Self {
        self.testable = true;
        self
    }
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    /// True if this setting itself is a secret or is a list containing any secret sub-field.
    pub fn has_secrets(&self) -> bool {
        self.kind == SettingKind::Secret || self.fields.iter().any(|f| f.kind == SettingKind::Secret)
    }

    /// Validates and normalizes `value` against this setting's kind and (for
    /// [`SettingKind::List`]) its declared sub-fields.
    pub fn accept(&self, value: &Value) -> Option<Value> {
        if self.kind != SettingKind::List {
            return self.accept_one(value);
        }
        let parsed_owned;
        let arr = match value {
            Value::Array(a) => a,
            // A JSON array, or text: one entry per comma- or line-separated
            // item, each its first field's value (`a, b` from the environment).
            Value::String(s) => {
                parsed_owned = match serde_json::from_str::<Value>(s.trim()) {
                    Ok(v @ Value::Array(_)) => v,
                    _ => {
                        let first = &self.fields.first()?.id;
                        let items = s.split([',', '\n']).map(str::trim).filter(|i| !i.is_empty());
                        Value::Array(items.map(|i| json!({ first.as_str(): i })).collect())
                    }
                };
                parsed_owned.as_array()?
            }
            _ => return None,
        };
        let mut out = Vec::with_capacity(arr.len());
        for entry in arr {
            out.push(self.accept_entry(entry)?);
        }
        Some(Value::Array(out))
    }

    /// Validates and normalizes a single object entry for a
    /// [`SettingKind::List`] setting. A field left out is its default, but
    /// for a folder or an address: nothing here says whose word a value
    /// was, and those are opened to a plugin only on an admin's.
    pub fn accept_entry(&self, entry: &Value) -> Option<Value> {
        let obj = entry.as_object()?;
        let mut clean = serde_json::Map::new();
        for f in &self.fields {
            match obj.get(&f.id) {
                Some(v) if !v.is_null() && v.as_str() != Some("") => {
                    let accepted = f.accept_one(v)?;
                    clean.insert(f.id.clone(), accepted);
                }
                _ => {
                    if let Some(d) = f.default.as_ref().filter(|d| !names_a_place(f.kind, d)) {
                        clean.insert(f.id.clone(), d.clone());
                    } else if f.required {
                        return None;
                    }
                }
            }
        }
        Some(Value::Object(clean))
    }

    /// Why `value` isn't one of this setting's, naming it by its label (a
    /// list's entry by its place, and the field); `None` when it is one.
    pub fn refusal(&self, value: &Value) -> Option<String> {
        if self.accept(value).is_some() {
            return None;
        }
        let entry = value.as_array().and_then(|list| {
            let said = |(n, e)| Some(format!("{}, entry {}: {}", self.label, n + 1, self.entry_refusal(e)?));
            list.iter().enumerate().find_map(said)
        });
        Some(entry.unwrap_or_else(|| format!("{} must be {}", self.label, self.wanted())))
    }

    /// Why `entry` isn't one of this list's, naming its field; `None` when
    /// it is one.
    pub fn entry_refusal(&self, entry: &Value) -> Option<String> {
        if self.accept_entry(entry).is_some() {
            return None;
        }
        let given = |f: &Setting| entry.get(&f.id).filter(|v| !v.is_null() && v.as_str() != Some(""));
        let field = self.fields.iter().find_map(|f| match given(f) {
            Some(v) => f.accept_one(v).is_none().then(|| format!("{} must be {}", f.label, f.wanted())),
            None => (f.required && f.default.as_ref().is_none_or(|d| names_a_place(f.kind, d)))
                .then(|| format!("{} is needed", f.label)),
        });
        Some(field.unwrap_or_else(|| "it isn't an entry with fields".into()))
    }
}

/// Whether a default of `kind` is a folder, or holds an address: what a
/// plugin host opens once it's set.
fn names_a_place(kind: SettingKind, default: &Value) -> bool {
    matches!(kind, SettingKind::Directory | SettingKind::Url) || default.as_str().is_some_and(|d| d.contains("://"))
}

/// What a setting holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Text,
    /// An `http` or `https` URL.
    Url,
    Number,
    Bool,
    /// Text that's never shown back: an API key, a password.
    Secret,
    /// A list of structured entries described by [`Setting::fields`].
    List,
    /// An absolute directory on the machine the plugin runs on, which it
    /// reads and writes. A hosted Wasm plugin is given the one an admin set
    /// (not its default), opened by [`local_path`]; so is one in a list's
    /// entry, which has no default.
    Directory,
    /// A media type, by its id: picked by name from those there are.
    MediaType,
    /// A kind from a newer contract: held as text.
    #[serde(other)]
    Unknown,
}

impl SettingKind {
    /// What a value of this kind is, as an admin is told it.
    fn wanted(self) -> &'static str {
        match self {
            SettingKind::Url => "an address starting http:// or https://",
            SettingKind::Number => "a number",
            SettingKind::Bool => "yes or no",
            SettingKind::List => "a list of entries",
            SettingKind::Directory => "a folder's whole path",
            SettingKind::MediaType => "a media type",
            SettingKind::Text | SettingKind::Secret | SettingKind::Unknown => "text",
        }
    }

    /// `value` as this kind, if it is one. Text from the environment is
    /// read as the kind (`"8"` as a number, `"yes"` as true).
    pub fn accept(self, value: &Value) -> Option<Value> {
        match (self, value) {
            (SettingKind::Number, Value::Number(_)) | (SettingKind::Bool, Value::Bool(_)) => Some(value.clone()),
            (SettingKind::Number, Value::String(s)) => s.trim().parse::<f64>().ok().and_then(|n| {
                if n.fract() == 0.0 && n.abs() < 9.0e15 {
                    Some(Value::from(n as i64))
                } else {
                    serde_json::Number::from_f64(n).map(Value::Number)
                }
            }),
            (SettingKind::Bool, Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" | "on" => Some(Value::Bool(true)),
                "false" | "no" | "0" | "off" => Some(Value::Bool(false)),
                _ => None,
            },
            (SettingKind::Url, Value::String(s)) => {
                let s = s.trim();
                crate::outbound::http_scheme(s).is_some().then(|| Value::String(s.trim_end_matches('/').to_owned()))
            }
            (SettingKind::Text | SettingKind::Secret | SettingKind::Unknown, Value::String(s)) => {
                (!s.is_empty()).then(|| Value::String(s.clone()))
            }
            (SettingKind::Directory | SettingKind::MediaType, Value::String(s)) => {
                let s = s.trim();
                (!s.is_empty()).then(|| Value::String(s.to_owned()))
            }
            _ => None,
        }
    }
}

/// The name a hosted Wasm plugin opens the host's `path` by. WASI paths
/// are absolute and `/`-separated, so a Windows drive path (`C:\media`) is
/// `/C:/media`; any other is itself.
pub fn wasi_path(path: &str) -> String {
    let b = path.as_bytes();
    let drive =
        b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b.get(2).is_none_or(|&c| c == b'\\' || c == b'/');
    if drive { format!("/{}", path.replace('\\', "/")) } else { path.to_owned() }
}

/// Where a plugin opens the host's `path` (a [`SettingKind::Directory`], or
/// a path under one another plugin reported): as a Wasm component, by its
/// [`wasi_path`]; natively, as it is.
pub fn local_path(path: &str) -> std::path::PathBuf {
    if cfg!(target_arch = "wasm32") { wasi_path(path).into() } else { path.into() }
}

/// The host's name for `local`, a path a plugin opened by [`local_path`]:
/// what it reports, for the server and other plugins to find it by.
pub fn host_path(local: &std::path::Path) -> String {
    let local = local.to_string_lossy();
    if cfg!(target_arch = "wasm32") { from_wasi_path(&local) } else { local.into_owned() }
}

/// The host path [`wasi_path`] named `path`.
fn from_wasi_path(path: &str) -> String {
    let b = path.as_bytes();
    let drive = b.len() >= 3
        && b[0] == b'/'
        && b[1].is_ascii_alphabetic()
        && b[2] == b':'
        && b.get(3).is_none_or(|&c| c == b'/');
    if drive { path[1..].to_owned() } else { path.to_owned() }
}

/// Where a setting's value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SettingSource {
    /// The plugin's environment: it wins, and can't be changed in the app.
    Env,
    /// What an admin stored in palantarr.
    Stored,
    /// The declared default.
    Default,
    /// Nothing sets it.
    Missing,
    /// Something set it, but not to a value of its kind.
    Invalid,
    /// A source from a newer contract.
    #[serde(other)]
    Unknown,
}

/// The words of an id, whatever its case: `apiKey`, `ApiKey`, `api_key` and
/// `api-key` are all `api`, `key`.
fn words(id: &str) -> Vec<String> {
    let mut out = vec![];
    let mut word = String::new();
    let chars: Vec<char> = id.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        // A new word at an upper-case letter after a lower-case one or a
        // digit, or before a lower-case one in a run of capitals (`URLPath`).
        let starts = c.is_ascii_uppercase()
            && !word.is_empty()
            && (chars[i - 1].is_ascii_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase()));
        if starts {
            out.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The environment variable for a plugin's setting: `PALANTARR_`, the
/// plugin's id (less a `palantarr-` it starts with), then the setting's.
pub fn env_name(plugin: &str, setting: &str) -> String {
    let plugin = plugin.strip_prefix("palantarr-").unwrap_or(plugin);
    let mut parts = vec!["PALANTARR".to_owned()];
    parts.extend(words(plugin).into_iter().chain(words(setting)).map(|w| w.to_ascii_uppercase()));
    parts.join("_")
}

/// Each setting's id and environment variable, in order.
pub fn env_names(plugin: &str, settings: &[Setting]) -> Vec<(String, String)> {
    settings.iter().map(|s| (s.id.clone(), env_name(plugin, &s.id))).collect()
}

/// What a plugin needs set to work, in declared order: each required
/// setting alone, and each group's settings together. A need is met once
/// any setting in it has a value.
pub fn needs(settings: &[Setting]) -> Vec<Vec<&Setting>> {
    let mut out: Vec<Vec<&Setting>> = vec![];
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for s in settings {
        if s.required {
            out.push(vec![s]);
        }
        if let Some(g) = &s.required_group {
            match groups.get(g.as_str()) {
                Some(&i) => out[i].push(s),
                None => {
                    groups.insert(g, out.len());
                    out.push(vec![s]);
                }
            }
        }
    }
    out
}

/// What's wrong with a plugin's declared settings, for `Manifest::problems`.
pub(crate) fn problems(plugin: &str, settings: &[Setting]) -> Vec<String> {
    let mut p = vec![];
    let mut names: BTreeMap<String, &str> = BTreeMap::new();
    for s in settings {
        let what = format!("setting {:?}", s.id);
        if !is_id(&s.id) {
            p.push(format!("{what}: letters, digits, _ and -, starting with a letter"));
            continue;
        }
        let name = env_name(plugin, &s.id);
        if let Some(other) = names.insert(name.clone(), &s.id) {
            p.push(format!("{what} and {other:?} are both {name}"));
        }
        match (&s.default, s.kind) {
            (Some(_), SettingKind::Secret) => p.push(format!("{what}: a secret has no default")),
            (Some(d), _) if s.options.is_empty() && s.accept(d).is_none() => {
                p.push(format!("{what}: the default isn't a {:?}", s.kind))
            }
            _ => {}
        }
        p.extend(s.option_problems().into_iter().map(|why| format!("{what}: {why}")));
        if s.example.is_some() && s.kind == SettingKind::Secret {
            p.push(format!("{what}: a secret has no example"));
        }
        if s.kind == SettingKind::List {
            p.extend(field_problems(&s.fields).into_iter().map(|why| format!("{what}: {why}")));
        }
    }
    p
}

/// What's wrong with a list setting's `fields`.
fn field_problems(fields: &[Setting]) -> Vec<String> {
    if fields.is_empty() {
        return vec!["a list setting must declare at least one field".into()];
    }
    let mut p = vec![];
    let mut ids = std::collections::HashSet::new();
    for f in fields {
        let mut wrong = |why: String| p.push(format!("field {:?}{why}", f.id));
        if !is_id(&f.id) {
            wrong(": letters, digits, _ and -, starting with a letter".into());
        }
        if !ids.insert(f.id.as_str()) {
            wrong(" is declared twice".into());
        }
        if f.kind == SettingKind::List {
            wrong(": nested list settings are not supported".into());
        }
        f.option_problems().into_iter().for_each(|why| wrong(format!(": {why}")));
        match (&f.default, f.kind) {
            (Some(_), SettingKind::Secret) => wrong(": a secret has no default".into()),
            (Some(_), SettingKind::Directory) => wrong(": a directory in a list has no default".into()),
            (Some(d), k) if names_a_place(k, d) => wrong(": an address in a list has no default".into()),
            (Some(d), k) if k.accept(d).is_none() => wrong(format!(": the default isn't a {k:?}")),
            _ => {}
        }
    }
    p
}

/// Whether `id` can be a setting's: it's part of a variable's name.
fn is_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphabetic())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A plugin's settings, resolved.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    /// The values, by setting id: only those set.
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    /// Where each came from, by setting id: every declared setting.
    #[serde(default)]
    pub sources: BTreeMap<String, SettingSource>,
    /// [`needs`], as setting ids.
    #[serde(default)]
    needs: Vec<Vec<String>>,
}

impl Resolved {
    /// Resolves `settings` for `plugin`: `env` (a variable's value, by
    /// name), then `stored` (by setting id), then each default.
    pub fn resolve(
        plugin: &str,
        settings: &[Setting],
        stored: &BTreeMap<String, Value>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let mut r = Resolved::default();
        for s in settings {
            let from_env = env(&env_name(plugin, &s.id)).filter(|v| !v.is_empty());
            let (value, source) = if let Some(v) = from_env {
                (s.accept(&Value::String(v)), SettingSource::Env)
            } else if let Some(v) = stored.get(&s.id) {
                (s.accept(v), SettingSource::Stored)
            } else if let Some(d) = &s.default {
                (s.accept(d), SettingSource::Default)
            } else {
                (None, SettingSource::Missing)
            };
            let source = match &value {
                // An empty list is no value: nothing sets it.
                Some(Value::Array(a)) if a.is_empty() => SettingSource::Missing,
                None if source != SettingSource::Missing => SettingSource::Invalid,
                _ => source,
            };
            if let Some(v) = value.filter(|_| source != SettingSource::Missing) {
                r.values.insert(s.id.clone(), v);
            }
            r.sources.insert(s.id.clone(), source);
        }
        r.needs = needs(settings).into_iter().map(|n| n.into_iter().map(|s| s.id.clone()).collect()).collect();
        r
    }

    /// From the process's environment and `stored`.
    pub fn from_env(plugin: &str, settings: &[Setting], stored: &BTreeMap<String, Value>) -> Self {
        Self::resolve(plugin, settings, stored, |name| std::env::var(name).ok())
    }

    /// The [`needs`] not met: each a required setting with no good value,
    /// or a group none of whose settings has one.
    pub fn missing(&self) -> Vec<Vec<&str>> {
        self.needs
            .iter()
            .filter(|need| need.iter().all(|id| !self.values.contains_key(id)))
            .map(|need| need.iter().map(String::as_str).collect())
            .collect()
    }

    pub fn str(&self, id: &str) -> Option<&str> {
        self.values.get(id).and_then(Value::as_str)
    }
    /// A text setting, trimmed; blank is unset.
    pub fn text(&self, id: &str) -> Option<&str> {
        self.str(id).map(str::trim).filter(|v| !v.is_empty())
    }
    /// A URL setting, trimmed and without a trailing `/`; blank is unset.
    pub fn url(&self, id: &str) -> Option<&str> {
        self.text(id).map(|u| u.trim_end_matches('/')).filter(|u| !u.is_empty())
    }
    pub fn number(&self, id: &str) -> Option<f64> {
        self.values.get(id).and_then(Value::as_f64)
    }
    pub fn bool(&self, id: &str) -> Option<bool> {
        self.values.get(id).and_then(Value::as_bool)
    }
    pub fn list(&self, id: &str) -> Option<&[Value]> {
        self.values.get(id).and_then(Value::as_array).map(Vec::as_slice)
    }
}

/// What the server hands a plugin from its stored settings (on the plugin
/// port, `GET /api/v1/settings/plugin`): secrets decrypted, for the plugin
/// alone.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoredSettings {
    pub version: u64,
    pub values: BTreeMap<String, Value>,
}

// Settings hold secrets: printed, they show which settings are set, never
// their values.
impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resolved")
            .field("values", &self.values.keys().collect::<Vec<_>>())
            .field("sources", &self.sources)
            .field("needs", &self.needs)
            .finish()
    }
}

impl std::fmt::Debug for StoredSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSettings")
            .field("version", &self.version)
            .field("values", &self.values.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_text_setting_is_read_trimmed_and_a_blank_one_is_unset() {
        let values = BTreeMap::from([
            ("root".to_owned(), json!("  /media/films ")),
            ("blank".to_owned(), json!("   ")),
            ("count".to_owned(), json!(3)),
        ]);
        let r = Resolved { values, ..Default::default() };
        assert_eq!(r.text("root"), Some("/media/films"));
        assert_eq!((r.text("blank"), r.text("count"), r.text("absent")), (None, None, None));
    }

    #[test]
    fn a_media_type_is_its_id_and_text_to_an_older_reader() {
        assert_eq!(serde_json::to_value(SettingKind::MediaType).unwrap(), json!("media_type"));
        assert_eq!(SettingKind::MediaType.accept(&json!(" book ")), Some(json!("book")));
        assert_eq!(SettingKind::MediaType.accept(&json!(" ")), None);
    }

    #[test]
    fn a_directory_is_trimmed_and_named_in_wasi_by_slashes() {
        assert_eq!(SettingKind::Directory.accept(&json!(" /media/films ")), Some(json!("/media/films")));
        assert_eq!(SettingKind::Directory.accept(&json!("  ")), None);
        assert_eq!(super::wasi_path("/media/films"), "/media/films");
        assert_eq!(super::wasi_path(r"C:\media\films"), "/C:/media/films");
        assert_eq!(super::wasi_path("d:/media"), "/d:/media");
        assert_eq!(super::wasi_path(r"films\a:b"), r"films\a:b");
        for host in ["/media/films", "C:/media/films", "d:/media", "C:"] {
            assert_eq!(super::from_wasi_path(&super::wasi_path(host)), host);
        }
        assert_eq!(super::from_wasi_path("/media/C:/films"), "/media/C:/films");
    }

    #[test]
    fn a_url_setting_loses_its_trailing_slash_and_a_blank_one_is_unset() {
        let values =
            BTreeMap::from([("url".to_owned(), json!(" http://films:7878/ ")), ("blank".to_owned(), json!(" / "))]);
        let r = Resolved { values, ..Default::default() };
        assert_eq!(r.url("url"), Some("http://films:7878"));
        assert_eq!((r.url("blank"), r.url("absent")), (None, None));
    }

    #[test]
    fn a_url_settings_scheme_is_read_in_any_case() {
        assert_eq!(SettingKind::Url.accept(&json!("HTTP://films:7878/")), Some(json!("HTTP://films:7878")));
        assert_eq!(SettingKind::Url.accept(&json!("Https://films")), Some(json!("Https://films")));
        assert_eq!(SettingKind::Url.accept(&json!("ftp://films")), None);
        assert_eq!(SettingKind::Url.accept(&json!("films")), None);
    }

    #[cfg(any(feature = "plugin", feature = "wasm"))]
    #[test]
    fn a_needed_setting_that_is_unset_says_which() {
        let values = BTreeMap::from([("url".to_owned(), json!("http://films/")), ("apiKey".to_owned(), json!(" "))]);
        let r = Resolved { values, ..Default::default() };
        assert_eq!(r.need("url").unwrap(), "http://films/");
        assert_eq!(r.need_url("url").unwrap(), "http://films");
        assert_eq!(r.need("apiKey").unwrap_err().to_string(), "upstream: apiKey isn't set");
    }

    #[cfg(any(feature = "plugin", feature = "wasm"))]
    #[test]
    fn an_upstream_is_its_url_its_credential_and_where_a_browser_reaches_it() {
        let values = BTreeMap::from([
            ("url".to_owned(), json!("http://shelf:80/")),
            ("token".to_owned(), json!(" hunter2 ")),
            ("publicUrl".to_owned(), json!("https://shelf.example/")),
        ]);
        let up = Resolved { values: values.clone(), ..Default::default() }.upstream("token").unwrap();
        assert_eq!(
            (up.url.as_str(), up.key.as_str(), up.public_url.as_deref()),
            ("http://shelf:80", "hunter2", Some("https://shelf.example"))
        );
        assert!(!format!("{up:?}").contains("hunter2"), "{up:?}");
        let unset = Resolved { values, ..Default::default() }.upstream("apiKey").unwrap_err();
        assert_eq!(unset.to_string(), "upstream: apiKey isn't set");
        assert_eq!(Resolved::default().upstream("token").unwrap_err().to_string(), "upstream: url isn't set");
    }

    #[test]
    fn settings_never_print_their_values() {
        let values = BTreeMap::from([("apiKey".to_owned(), Value::String("hunter2".into()))]);
        let resolved = Resolved { values: values.clone(), ..Default::default() };
        let shown = format!("{resolved:?}");
        assert!(!shown.contains("hunter2") && shown.contains("apiKey"), "{shown}");
        let stored = StoredSettings { version: 3, values };
        let shown = format!("{stored:?}");
        assert!(!shown.contains("hunter2") && shown.contains("apiKey"), "{shown}");
    }

    use serde_json::json;

    use super::*;

    #[test]
    fn env_names_are_the_same_whatever_the_case() {
        for id in ["apiKey", "ApiKey", "api_key", "api-key", "API_KEY"] {
            assert_eq!(env_name("acme", id), "PALANTARR_ACME_API_KEY", "{id}");
        }
        assert_eq!(env_name("demo-manga-comics", "rootFolder"), "PALANTARR_DEMO_MANGA_COMICS_ROOT_FOLDER");
        assert_eq!(env_name("x", "baseURLPath"), "PALANTARR_X_BASE_URL_PATH");
        assert_eq!(env_name("x", "v2Key"), "PALANTARR_X_V2_KEY");
    }

    #[test]
    fn a_native_plugins_variables_say_palantarr_once() {
        assert_eq!(env_name("palantarr-movies", "libraryRoot"), "PALANTARR_MOVIES_LIBRARY_ROOT");
    }

    #[test]
    fn each_setting_is_named_by_its_variable() {
        let s = [Setting::new("url", "U", SettingKind::Url), Setting::new("apiKey", "K", SettingKind::Secret)];
        assert_eq!(
            env_names("acme-integration", &s),
            [("url", "PALANTARR_ACME_INTEGRATION_URL"), ("apiKey", "PALANTARR_ACME_INTEGRATION_API_KEY")]
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .to_vec()
        );
    }

    #[test]
    fn an_example_is_shown_when_given_and_never_for_a_secret() {
        let s = Setting::new("root", "Root", SettingKind::Text).example("/media/films");
        assert_eq!(serde_json::to_value(&s).unwrap()["example"], "/media/films");
        assert!(serde_json::to_value(Setting::new("x", "X", SettingKind::Text)).unwrap().get("example").is_none());
        let p = problems("acme", &[Setting::new("token", "T", SettingKind::Secret).example("abc")]).join(
            "
",
        );
        assert!(p.contains("a secret has no example"), "{p}");
    }

    #[test]
    fn settings_that_share_a_name_or_misdeclare_are_problems() {
        let s = vec![
            Setting::new("apiKey", "A", SettingKind::Secret),
            Setting::new("api_key", "B", SettingKind::Secret),
            Setting::new("token", "T", SettingKind::Secret).default_value("x"),
            Setting::new("port", "P", SettingKind::Number).default_value("eight"),
            Setting::new("9lives", "N", SettingKind::Text),
        ];
        let p = problems("acme", &s).join("\n");
        assert!(p.contains("\"api_key\" and \"apiKey\" are both PALANTARR_ACME_API_KEY"), "{p}");
        assert!(p.contains("a secret has no default"));
        assert!(p.contains("the default isn't a Number"));
        assert!(p.contains("\"9lives\": letters"));
    }

    #[test]
    fn the_environment_wins_then_stored_then_the_default() {
        let s = vec![
            Setting::new("url", "URL", SettingKind::Url).required(),
            Setting::new("apiKey", "Key", SettingKind::Secret).required(),
            Setting::new("limit", "Limit", SettingKind::Number).default_value(10),
            Setting::new("verbose", "Verbose", SettingKind::Bool),
            Setting::new("folder", "Folder", SettingKind::Text),
        ];
        let stored: BTreeMap<String, Value> = [
            ("url".into(), json!("http://stored:7878/")),
            ("apiKey".into(), json!("from-store")),
            ("folder".into(), json!(3)),
        ]
        .into();
        let env = |name: &str| match name {
            "PALANTARR_ACME_URL" => Some("https://env.example".into()),
            "PALANTARR_ACME_VERBOSE" => Some("yes".into()),
            _ => None,
        };
        let r = Resolved::resolve("acme", &s, &stored, env);
        assert_eq!(r.str("url"), Some("https://env.example"));
        assert_eq!(r.sources["url"], SettingSource::Env);
        assert_eq!((r.str("apiKey"), r.sources["apiKey"]), (Some("from-store"), SettingSource::Stored));
        assert_eq!((r.number("limit"), r.sources["limit"]), (Some(10.0), SettingSource::Default));
        assert_eq!(r.bool("verbose"), Some(true));
        // Stored, but not text.
        assert_eq!(r.sources["folder"], SettingSource::Invalid);
        assert!(r.missing().is_empty());

        let bare = Resolved::resolve("acme", &s, &BTreeMap::new(), |_| None);
        assert_eq!(bare.missing(), [["url"], ["apiKey"]]);
        assert_eq!(bare.sources["url"], SettingSource::Missing);
        // A URL that isn't one is invalid, and so still missing.
        let bad = Resolved::resolve("acme", &s, &BTreeMap::new(), |n| {
            (n == "PALANTARR_ACME_URL").then(|| "acme:8080".into())
        });
        assert_eq!(bad.sources["url"], SettingSource::Invalid);
        assert_eq!(bad.missing(), [["url"], ["apiKey"]]);
    }

    #[test]
    fn a_required_group_is_absent_unless_declared() {
        let plain: Setting = serde_json::from_value(json!({"id": "url", "label": "U", "kind": "url"})).unwrap();
        assert_eq!(plain.required_group, None);
        assert!(serde_json::to_value(&plain).unwrap().get("required_group").is_none());
        let grouped = Setting::new("url", "U", SettingKind::Url).required_group("source");
        assert_eq!(serde_json::to_value(&grouped).unwrap()["required_group"], "source");
    }

    #[test]
    fn a_group_is_needed_until_any_of_it_has_a_value() {
        let s = vec![
            Setting::new("token", "Token", SettingKind::Secret).required(),
            Setting::new("feeds", "Feeds", SettingKind::List)
                .fields(vec![Setting::new("url", "URL", SettingKind::Url)])
                .required_group("source"),
            Setting::new("folder", "Folder", SettingKind::Text).required_group("source"),
            Setting::new("limit", "Limit", SettingKind::Number),
        ];
        let ids = |need: Vec<&Setting>| need.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            needs(&s).into_iter().map(ids).collect::<Vec<_>>(),
            [vec!["token"], vec!["feeds", "folder"]].map(|n| n.into_iter().map(String::from).collect::<Vec<_>>())
        );
        let bare = Resolved::resolve("acme", &s, &BTreeMap::new(), |_| None);
        assert_eq!(bare.missing(), [vec!["token"], vec!["feeds", "folder"]]);
        // An empty list is no value.
        let stored: BTreeMap<String, Value> = [("token".into(), json!("t")), ("feeds".into(), json!([]))].into();
        let empty = Resolved::resolve("acme", &s, &stored, |_| None);
        assert_eq!(empty.sources["feeds"], SettingSource::Missing);
        assert_eq!(empty.list("feeds"), None);
        assert_eq!(empty.missing(), [vec!["feeds", "folder"]]);
        // Either one sets the group up.
        let folder = Resolved::resolve("acme", &s, &stored, |n| (n == "PALANTARR_ACME_FOLDER").then(|| "/srv".into()));
        assert!(folder.missing().is_empty(), "{:?}", folder.missing());
    }

    #[test]
    fn a_list_written_as_text_is_one_entry_per_item_of_its_first_field() {
        let s = vec![Setting::new("sources", "Sources", SettingKind::List).fields(vec![
            Setting::new("url", "URL", SettingKind::Text).required(),
            Setting::new("open", "Open", SettingKind::Bool).default_value(false),
        ])];
        let env = |n: &str| {
            (n == "PALANTARR_P_SOURCES").then(|| {
                "https://a.example/i.yaml, file:///b.yaml
"
                .into()
            })
        };
        let r = Resolved::resolve("p", &s, &BTreeMap::new(), env);
        assert_eq!(
            r.list("sources").unwrap(),
            [
                json!({"url": "https://a.example/i.yaml", "open": false}),
                json!({"url": "file:///b.yaml", "open": false})
            ]
        );
        // A JSON array is one too.
        let stored: BTreeMap<String, Value> =
            [("sources".into(), json!("[{\"url\": \"file:///c.yaml\", \"open\": true}]"))].into();
        assert_eq!(Resolved::resolve("p", &s, &stored, |_| None).list("sources").unwrap()[0]["open"], true);
        // Text that isn't a value of the first field is invalid.
        let numbered = vec![
            Setting::new("ports", "Ports", SettingKind::List)
                .fields(vec![Setting::new("port", "Port", SettingKind::Number).required()]),
        ];
        let stored: BTreeMap<String, Value> = [("ports".into(), json!("80, eighty"))].into();
        assert_eq!(Resolved::resolve("p", &numbered, &stored, |_| None).sources["ports"], SettingSource::Invalid);
    }

    #[test]
    fn a_folder_in_a_list_is_never_its_default() {
        let folder = Setting::new("folder", "Folder", SettingKind::Directory).default_value("/etc");
        let s = Setting::new("places", "Places", SettingKind::List)
            .fields(vec![Setting::new("name", "Name", SettingKind::Text).default_value("a"), folder.clone()]);
        assert_eq!(s.accept(&json!([{}])), Some(json!([{ "name": "a" }])));
        assert_eq!(s.accept(&json!([{ "folder": "/media" }])), Some(json!([{ "name": "a", "folder": "/media" }])));
        let said = problems("acme", &[s]);
        assert!(said.iter().any(|p| p.contains("a directory in a list has no default")), "{said:?}");
        let needed = Setting::new("places", "Places", SettingKind::List).fields(vec![folder.required()]);
        assert_eq!(needed.accept(&json!([{}])), None, "one that's required is still asked for");
    }

    #[test]
    fn an_address_in_a_list_is_never_its_default() {
        let list = |f: Setting| {
            let name = Setting::new("name", "Name", SettingKind::Text).default_value("a");
            Setting::new("feeds", "Feeds", SettingKind::List).fields(vec![name, f])
        };
        for kind in [SettingKind::Url, SettingKind::Text] {
            let s = list(Setting::new("url", "URL", kind).default_value("https://feeds.example"));
            assert_eq!(s.accept(&json!([{}])), Some(json!([{ "name": "a" }])), "{kind:?}");
            let set = json!([{ "name": "a", "url": "https://mine.example" }]);
            assert_eq!(s.accept(&set), Some(set), "{kind:?}");
            let said = problems("acme", &[s]);
            assert!(said.iter().any(|p| p.contains("an address in a list has no default")), "{said:?}");
        }
    }

    #[test]
    fn a_refused_value_is_told_by_its_label_its_entry_and_what_it_should_be() {
        let url = Setting::new("apiUrl", "Shelf URL", SettingKind::Url);
        assert_eq!(url.refusal(&json!("http://shelf")), None);
        assert_eq!(
            url.refusal(&json!("shelf:80")).as_deref(),
            Some("Shelf URL must be an address starting http:// or https://")
        );
        let shelves = Setting::new("shelves", "Shelves", SettingKind::List).fields(vec![
            Setting::new("name", "Name", SettingKind::Text).required(),
            Setting::new("most", "Most", SettingKind::Number),
            Setting::new("place", "Place", SettingKind::Directory).required().default_value("/shelf"),
        ]);
        assert_eq!(shelves.refusal(&json!([{"name": "One", "place": "/a"}])), None);
        let told = |v| shelves.refusal(&v).unwrap();
        assert_eq!(told(json!([{"name": "One", "place": "/a"}, {"most": 2}])), "Shelves, entry 2: Name is needed");
        assert_eq!(told(json!([{"name": "One", "most": "lots"}])), "Shelves, entry 1: Most must be a number");
        assert_eq!(told(json!([{"name": "One"}])), "Shelves, entry 1: Place is needed");
        assert_eq!(told(json!(5)), "Shelves must be a list of entries");
        assert_eq!(told(json!(["x"])), "Shelves, entry 1: Name is needed");
    }

    #[test]
    fn list_settings_validate_entries_from_json_and_env() {
        let s = vec![
            Setting::new("instances", "Instances", SettingKind::List)
                .fields(vec![
                    Setting::new("name", "Name", SettingKind::Text).required(),
                    Setting::new("url", "URL", SettingKind::Url).required(),
                    Setting::new("apiKey", "API key", SettingKind::Secret).required(),
                    Setting::new("variant", "Variant", SettingKind::Text),
                ])
                .testable(),
        ];
        assert!(problems("films-integration", &s).is_empty());
        assert!(s[0].has_secrets());

        let stored: BTreeMap<String, Value> = [(
            "instances".into(),
            json!([
                {"name": "4K", "url": "http://films-4k:7878/", "apiKey": "k4k", "variant": "4k"}
            ]),
        )]
        .into();
        let r = Resolved::resolve("films-integration", &s, &stored, |_| None);
        let list = r.list("instances").expect("list resolved");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["url"], "http://films-4k:7878");
        assert_eq!(list[0]["variant"], "4k");

        // JSON array passed via environment variable also resolves cleanly.
        let r_env = Resolved::resolve("films-integration", &s, &BTreeMap::new(), |n| {
            (n == "PALANTARR_FILMS_INTEGRATION_INSTANCES")
                .then(|| r#"[{"name":"HD","url":"http://films:7878","apiKey":"khd"}]"#.into())
        });
        assert_eq!(r_env.sources["instances"], SettingSource::Env);
        assert_eq!(r_env.list("instances").unwrap()[0]["name"], "HD");

        // Missing required sub-field marks the list invalid.
        let bad: BTreeMap<String, Value> = [("instances".into(), json!([{"name": "broken"}]))].into();
        let r_bad = Resolved::resolve("films-integration", &s, &bad, |_| None);
        assert_eq!(r_bad.sources["instances"], SettingSource::Invalid);
    }
}
