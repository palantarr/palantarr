//! A hosted plugin's context: its settings resolved, and the hosts and
//! directories an admin opened to it, synced into its bridge.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, RwLock},
};

use palantarr_sdk::{ManagedBy, Manifest, Resolved, sync::RwLocked as _};
use palantarr_store::Store;

use super::{
    bridge::BridgeContext,
    outbound::{Outbound, manifest_rules},
};
use crate::registry::Registry;

/// The address a URL names: its host and port (its scheme's, when it
/// gives none), so it opens that one port.
pub(super) fn host_port_from_url(raw: &str) -> Option<String> {
    let u = reqwest::Url::parse(raw).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    Some(format!("{host}:{}", u.port_or_known_default()?))
}

/// A hosted plugin's settings: what an admin stored, then its defaults.
/// It has no environment of its own; the server's holds palantarr's
/// secrets, so it's never read for a plugin (principle 6).
fn guest_settings(
    plugin: &str,
    settings: &[palantarr_sdk::Setting],
    stored: &BTreeMap<String, serde_json::Value>,
) -> Resolved {
    Resolved::resolve(plugin, settings, stored, |_| None)
}

/// The hosts of URLs an admin set (list entries included, and each of
/// several written as text): a default is the plugin's own word, and opens
/// nothing.
fn admin_hosts(resolved: &Resolved) -> Vec<String> {
    fn collect(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => {
                let urls = s.split([',', ';', ' ', '\n']).map(str::trim);
                for url in urls.filter(|u| palantarr_sdk::outbound::http_scheme(u).is_some()) {
                    if let Some(hp) = host_port_from_url(url)
                        && !out.contains(&hp)
                    {
                        out.push(hp);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|it| collect(it, out)),
            serde_json::Value::Object(map) => map.values().for_each(|val| collect(val, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for (id, val) in &resolved.values {
        let source = resolved.sources.get(id);
        if matches!(source, Some(palantarr_sdk::SettingSource::Env | palantarr_sdk::SettingSource::Stored)) {
            collect(val, &mut out);
        }
    }
    out
}

/// The directories an admin set in a plugin's [`SettingKind::Directory`]
/// settings, and in the entries of its lists, by their WASI names
/// ([`palantarr_sdk::wasi_path`]): its own defaults open nothing (a list's
/// entry is never filled with one). One that isn't an absolute path is left
/// out.
///
/// [`SettingKind::Directory`]: palantarr_sdk::SettingKind::Directory
fn admin_folders(plugin: &str, settings: &[palantarr_sdk::Setting], resolved: &Resolved) -> Vec<(PathBuf, String)> {
    use palantarr_sdk::{SettingKind, SettingSource};
    let mut out: Vec<(PathBuf, String)> = vec![];
    let mut open = |setting: &str, dir: &str| {
        let host = PathBuf::from(dir);
        if !host.is_absolute() {
            tracing::warn!(plugin, setting, dir, "not an absolute path: not given to the plugin");
            return;
        }
        let given = (host, palantarr_sdk::wasi_path(dir));
        if !out.contains(&given) {
            out.push(given);
        }
    };
    let set = |id: &str| matches!(resolved.sources.get(id), Some(SettingSource::Env | SettingSource::Stored));
    for s in settings.iter().filter(|s| set(&s.id)) {
        match s.kind {
            SettingKind::Directory => resolved.text(&s.id).into_iter().for_each(|dir| open(&s.id, dir)),
            SettingKind::List => {
                let fields = s.fields.iter().filter(|f| f.kind == SettingKind::Directory);
                for f in fields {
                    let entries = resolved.list(&s.id).unwrap_or_default().iter();
                    let dirs = entries.filter_map(|e| e.get(&f.id)?.as_str());
                    dirs.for_each(|dir| open(&format!("{}.{}", s.id, f.id), dir));
                }
            }
            _ => {}
        }
    }
    out
}

/// Those of `folders` that are there: one that isn't answering may be, and
/// is asked again at each call.
async fn existing(plugin: &str, folders: Vec<(PathBuf, String)>) -> Vec<(PathBuf, String)> {
    const ANSWERED_IN: std::time::Duration = std::time::Duration::from_secs(2);
    let mut there = vec![];
    for (host, guest) in folders {
        let at = host.clone();
        // told: the call it's given to says what it can't read.
        if palantarr_sdk::answering::within(&host, ANSWERED_IN, move || at.is_dir()).await.unwrap_or(true) {
            there.push((host, guest));
        } else {
            tracing::warn!(plugin, dir = %host.display(), "not an existing directory: not given to the plugin");
        }
    }
    there
}

/// The hosts a plugin's own manifest opens to it: none to one taken from
/// the server followed, which nobody chose here for what it names.
fn declared_hosts(manifest: &Manifest, managed_by: ManagedBy) -> Vec<String> {
    if managed_by == ManagedBy::Followed { vec![] } else { manifest_rules(&manifest.allowed_hosts) }
}

pub(super) async fn sync_plugin_context(
    manifest: &Manifest,
    managed_by: ManagedBy,
    store: &Store,
    sealer: Option<&crate::secrets::Sealer>,
    registry: &Registry,
    server_plugin_url: Option<&str>,
    ctx: &Arc<RwLock<BridgeContext>>,
) -> BTreeMap<String, palantarr_sdk::SettingSource> {
    let stored = crate::plugin_settings::stored_values_with(store, sealer, &manifest.id, Some(&manifest.settings))
        .await
        .inspect_err(|e| tracing::error!(plugin = %manifest.id, error = %e, "its stored settings can't be read: it runs without them"))
        .unwrap_or_default();
    let resolved = guest_settings(&manifest.id, &manifest.settings, &stored);
    let mut outbound = Outbound { declared: declared_hosts(manifest, managed_by), configured: vec![] };
    if let Some(hp) = server_plugin_url.and_then(host_port_from_url) {
        outbound.configure(hp);
    }
    for hp in admin_hosts(&resolved) {
        outbound.configure(hp);
    }
    let folders = existing(&manifest.id, admin_folders(&manifest.id, &manifest.settings, &resolved)).await;
    let sources = resolved.sources.clone();
    let settings_json = serde_json::to_string(&resolved).ok();
    let host_key = registry.key_of(&manifest.id);
    {
        let mut guard = ctx.writing();
        guard.plugin = manifest.id.clone();
        guard.host_url = server_plugin_url.map(str::to_owned);
        guard.host_key = host_key;
        guard.settings_json = settings_json;
        guard.outbound = outbound;
        guard.folders = folders;
    }
    registry.update_settings_sources(&manifest.id, sources.clone());
    sources
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::outbound::Reach;

    use super::*;

    fn url_setting(id: &str) -> palantarr_sdk::Setting {
        palantarr_sdk::Setting::new(id, id, palantarr_sdk::SettingKind::Url)
    }

    #[test]
    fn the_hosts_a_followed_servers_plugin_names_stay_shut() {
        let manifest = Manifest { allowed_hosts: vec!["films.example".into()], ..Manifest::new("acme", "Acme", "1") };
        let reach = |managed_by| {
            let outbound = Outbound { declared: declared_hosts(&manifest, managed_by), configured: vec![] };
            outbound.reach("films.example", None, Reach::Upstream)
        };
        assert_eq!(reach(ManagedBy::Ui), Some(Reach::Public));
        assert_eq!(reach(ManagedBy::Followed), None);
    }

    #[test]
    fn a_plugins_own_defaults_open_no_host() {
        // A default is the plugin's word, not an admin's: pointing one at
        // the server's app port mustn't let the plugin reach it.
        let settings = vec![
            url_setting("upstream").default_value("http://127.0.0.1:8080"),
            url_setting("mirror"),
            url_setting("cdn").default_value("http://10.96.0.1:443"),
        ];
        let stored = BTreeMap::from([("mirror".to_owned(), serde_json::json!("http://films:7878/"))]);
        let resolved = guest_settings("acme", &settings, &stored);
        assert_eq!(admin_hosts(&resolved), ["films:7878"]);
    }

    #[tokio::test]
    async fn a_plugin_is_given_only_the_existing_directories_an_admin_set() {
        let tmp = palantarr_sdk::testing::TempDir::new("host-folders");
        let dir = |id: &str| palantarr_sdk::Setting::new(id, id, palantarr_sdk::SettingKind::Directory);
        let given = tmp.path().to_string_lossy().into_owned();
        let missing = tmp.path().join("missing").to_string_lossy().into_owned();
        let settings = vec![
            dir("set").default_value("/"),
            dir("defaulted").default_value(given.clone()),
            dir("gone"),
            dir("relative"),
        ];
        let stored = BTreeMap::from([
            ("set".to_owned(), serde_json::json!(given)),
            ("gone".to_owned(), serde_json::json!(missing)),
            ("relative".to_owned(), serde_json::json!("media")),
        ]);
        let resolved = guest_settings("acme", &settings, &stored);
        assert_eq!(
            existing("acme", admin_folders("acme", &settings, &resolved)).await,
            [(tmp.path().to_owned(), palantarr_sdk::wasi_path(&given))]
        );
    }

    #[tokio::test]
    async fn a_folder_in_a_list_is_opened_only_when_set() {
        use palantarr_sdk::{Setting, SettingKind};
        let tmp = palantarr_sdk::testing::TempDir::new("host-list-folders");
        let of = |name: &str| {
            let dir = tmp.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            dir.to_string_lossy().into_owned()
        };
        let (one, two, plugins_own) = (of("one"), of("two"), of("own"));
        let missing = tmp.path().join("missing").to_string_lossy().into_owned();
        let places = |id: &str| {
            Setting::new(id, id, SettingKind::List).fields(vec![
                Setting::new("name", "Name", SettingKind::Text),
                Setting::new("folder", "Folder", SettingKind::Directory).default_value(plugins_own.clone()),
            ])
        };
        let defaulted = places("defaulted").default_value(serde_json::json!([{ "folder": plugins_own }]));
        let settings = [places("places"), defaulted];
        let stored = BTreeMap::from([(
            "places".to_owned(),
            serde_json::json!([
                { "name": "a", "folder": one },
                { "name": "none set" },
                { "name": plugins_own },
                { "folder": two },
                { "folder": one },
                { "folder": missing },
                { "folder": "media" },
            ]),
        )]);
        let resolved = guest_settings("acme", &settings, &stored);
        let opened = |dir: &str| (PathBuf::from(dir), palantarr_sdk::wasi_path(dir));
        let given = existing("acme", admin_folders("acme", &settings, &resolved)).await;
        assert_eq!(given, [opened(&one), opened(&two)]);
    }

    #[test]
    fn an_address_in_a_list_is_opened_only_when_set() {
        use palantarr_sdk::{Setting, SettingKind};
        let feeds = Setting::new("feeds", "Feeds", SettingKind::List).fields(vec![
            Setting::new("name", "Name", SettingKind::Text).default_value("http://named.example"),
            Setting::new("url", "URL", SettingKind::Url).default_value("https://own.example"),
        ]);
        let stored = BTreeMap::from([(
            "feeds".to_owned(),
            serde_json::json!([{ "name": "a" }, { "url": "https://set.example" }]),
        )]);
        let resolved = guest_settings("acme", &[feeds], &stored);
        assert_eq!(admin_hosts(&resolved), ["set.example:443"]);
    }

    #[test]
    fn an_admins_url_without_a_port_opens_its_schemes_port_only() {
        let settings = vec![url_setting("upstream"), url_setting("feed")];
        let stored = BTreeMap::from([
            ("upstream".to_owned(), serde_json::json!("https://films.example/")),
            ("feed".to_owned(), serde_json::json!("http://feeds.example")),
        ]);
        let resolved = guest_settings("acme", &settings, &stored);
        assert_eq!(admin_hosts(&resolved), ["feeds.example:80", "films.example:443"]);
        let out = Outbound { declared: vec![], configured: admin_hosts(&resolved) };
        assert_eq!(out.reach("films.example", Some(443), Reach::Upstream), Some(Reach::Upstream));
        assert_eq!(out.reach("films.example", Some(22), Reach::Upstream), None);
    }

    #[test]
    fn each_url_an_admin_wrote_in_text_opens_its_host() {
        let settings = vec![palantarr_sdk::Setting::new("allowed", "a", palantarr_sdk::SettingKind::Text)];
        let stored = BTreeMap::from([(
            "allowed".to_owned(),
            serde_json::json!("https://files.example, http://127.0.0.1:8081/x; books.example HTTPS://Up.Example"),
        )]);
        let resolved = guest_settings("acme", &settings, &stored);
        assert_eq!(admin_hosts(&resolved), ["files.example:443", "127.0.0.1:8081", "up.example:443"]);
    }

    #[test]
    fn a_hosted_plugin_reads_none_of_the_servers_environment() {
        // The server's environment holds palantarr's own secrets: a plugin
        // named so its setting's variable is one of them must not see it.
        let name = palantarr_sdk::env_name("hosttest", "secretKey");
        // SAFETY: a variable only this test reads or writes.
        unsafe { std::env::set_var(&name, "the-servers-own") };
        let settings = vec![palantarr_sdk::Setting::new("secretKey", "k", palantarr_sdk::SettingKind::Text)];
        let resolved = guest_settings("hosttest", &settings, &BTreeMap::new());
        unsafe { std::env::remove_var(&name) };
        assert_eq!(resolved.text("secretKey"), None);
        assert_eq!(resolved.sources.get("secretKey"), Some(&palantarr_sdk::SettingSource::Missing));
    }
}
