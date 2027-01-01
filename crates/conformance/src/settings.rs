//! A plugin's settings that take any text: each either holds what the
//! plugin has no list of (it's open), or, given what's on no list, has its
//! `settings` check say so by the setting's label
//! ([`PluginCheck::settings`]). One of `options` is refused by its server.

use std::{collections::BTreeMap, time::Duration};

use palantarr_sdk::{CheckOutcome, Manifest, PluginCheck, Setting, SettingKind};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{Finding, Findings, Plugin, STAND_IN_KEY};

/// On no list, however it's read: a name, a number, a `{placeholder}`, a
/// `field:value` or a `name=score`.
const ON_NO_LIST: &str = "source:{nonsense}=5";

/// The settings of `manifest` that take any text, a list's fields too:
/// each one's name (`list.field`) and label.
pub fn free_text(manifest: &Manifest) -> Vec<(String, String)> {
    let free = |s: &&Setting| s.kind == SettingKind::Text && s.options.is_empty();
    let own = manifest.settings.iter().filter(free).map(|s| (s.id.clone(), s.label.clone()));
    let fields = manifest
        .settings
        .iter()
        .flat_map(|s| s.fields.iter().filter(free).map(move |f| (format!("{}.{}", s.id, f.id), f.label.clone())));
    own.chain(fields).collect()
}

/// Values for `manifest`'s settings: [`ON_NO_LIST`] in each that takes any
/// text and isn't `open`, and in a list's entry whatever else it needs.
pub fn mistyped(manifest: &Manifest, open: &[&str]) -> BTreeMap<String, Value> {
    let closed = |name: &str| !open.contains(&name);
    let mut values = BTreeMap::new();
    for s in &manifest.settings {
        if s.kind == SettingKind::Text && s.options.is_empty() && closed(&s.id) {
            values.insert(s.id.clone(), json!(ON_NO_LIST));
        }
        let mistakes =
            |f: &Setting| f.kind == SettingKind::Text && f.options.is_empty() && closed(&format!("{}.{}", s.id, f.id));
        if s.fields.iter().any(mistakes) {
            let entry: BTreeMap<_, _> = s
                .fields
                .iter()
                .filter_map(
                    |f| if mistakes(f) { Some((&f.id, json!(ON_NO_LIST))) } else { sound(f).map(|v| (&f.id, v)) },
                )
                .collect();
            values.insert(s.id.clone(), json!([entry]));
        }
    }
    values
}

/// A value `f` takes, if an entry needs one.
fn sound(f: &Setting) -> Option<Value> {
    if !f.required || f.default.is_some() {
        return f.default.clone();
    }
    Some(match f.kind {
        SettingKind::Text => json!(f.options.first().map_or("one", |o| o.value.as_str())),
        SettingKind::Url => json!("https://example.invalid"),
        SettingKind::Number => json!(1),
        SettingKind::Bool => json!(true),
        SettingKind::Directory => json!(std::env::temp_dir()),
        SettingKind::MediaType => json!("film"),
        SettingKind::Secret => json!("secret"),
        SettingKind::List | SettingKind::Unknown => return None,
    })
}

/// Whether the plugin at `url`, given [`mistyped`] settings by its
/// [`StandIn`](crate::StandIn), says each: in its `settings` check, and in a
/// testable list's own test.
pub async fn said(url: &str, manifest: &Manifest, open: &[&str], within: Duration) -> Vec<Finding> {
    let plugin = Plugin::at(url, Some(STAND_IN_KEY));
    let closed: Vec<_> = free_text(manifest).into_iter().filter(|(name, _)| !open.contains(&name.as_str())).collect();
    let mut findings = Findings::default();
    let check = format!("/v1/checks/{}", PluginCheck::SETTINGS);
    let deadline = tokio::time::Instant::now() + within;
    let labels = |outcome: &CheckOutcome, label: &str| !outcome.ok && outcome.message.contains(&format!("{label}: "));
    // It reads its settings once it's registered.
    let outcome = loop {
        let outcome = plugin.answer::<CheckOutcome>(Method::GET, &check, None).await;
        let all = matches!(&outcome, Ok(Some(o)) if closed.iter().all(|(_, label)| labels(o, label)));
        if all || tokio::time::Instant::now() > deadline {
            break outcome;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    for (name, label) in &closed {
        let result = match &outcome {
            Ok(Some(o)) if labels(o, label) => Ok(()),
            other => Err(format!(
                "takes any text, and {ON_NO_LIST:?} in it isn't said by the \"settings\" check ({other:?}): give it \
                 its `options`, say it, or list it as open"
            )),
        };
        findings.note(&format!("setting {name}"), result);
    }
    let values = mistyped(manifest, open);
    for s in manifest.settings.iter().filter(|s| s.testable) {
        let Some(entry) = values.get(&s.id).and_then(|v| v.get(0)) else { continue };
        let tested = plugin
            .answer::<CheckOutcome>(Method::POST, &format!("/v1/settings/test/{}", s.id), Some(entry.clone()))
            .await;
        let of_list = |name: &str| name.split_once('.').is_some_and(|(list, _)| list == s.id);
        let says = |o: &CheckOutcome| closed.iter().filter(|(n, _)| of_list(n)).all(|(_, label)| labels(o, label));
        let result = match tested {
            Ok(Some(o)) if says(&o) => Ok(()),
            other => Err(format!("the test of an entry doesn't say what isn't known in it: {other:?}")),
        };
        findings.note(&format!("setting {} tested", s.id), result);
    }
    findings.0
}
