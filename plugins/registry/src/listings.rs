//! What the store shows: each listing beside what's installed here, its
//! state, what it provides and whether there's an update; and the plugins
//! dataset and updates stat over them.

use std::collections::BTreeMap;

use palantarr_sdk::{
    FillData, InstallSource, LivePlugin, Manifest, Tone, features,
    index::{self, Listing},
    runtime::{self, PluginError, host},
    uses::{self, Use},
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    Registry,
    installs::{Recorded, remember},
    sources::{Loaded, source_rows, sources},
};

/// A heartbeat comes every 30 seconds, and a plugin is forgotten after 90:
/// past this, it's not being heard.
const QUIET_SECS: u64 = 65;

/// Where a plugin stands here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Registered, and heard from lately.
    Running,
    /// Registered, but its heartbeat stopped.
    NotHeard,
    NotInstalled,
}

/// One thing an installed plugin adds: a media type, what it implements, a
/// view, its widgets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Provided {
    /// What kind it is, as the expanded card names it: `media type`,
    /// `capabilities`, `views`, `viewers`, `widgets`, `datasets` or `reports`.
    pub kind: String,
    /// The chip: a media type's name, a single item of a kind, or the kind
    /// with its count (`widgets ×5`).
    pub label: String,
    /// Its names, for the expanded card.
    pub details: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

/// What's known of a plugin installed here.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Installed {
    /// Its version, while it's running.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// How this plugin was deployed, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_secs: Option<u64>,
    pub provides: Vec<Provided>,
    /// Whether it's signed and by whom, while it's running.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust: Option<palantarr_sdk::PluginTrustView>,
    /// Why it's off, while it's running and adds nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<String>,
}

/// A listing as the Plugins page shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub listing: Listing,
    /// The registry it's from; empty for one installed here that no
    /// registry lists.
    pub registry: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Installed>,
    /// The registry's newest version, when it's newer than the one
    /// installed here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    /// The heading it's listed under on the Plugins page: the first of its
    /// uses in `Use::ALL`'s order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Use>,
    /// What its newest version can't do without that this server lacks: it
    /// can't be installed, nor updated.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lacks: Vec<String>,
}

impl Registry {
    pub(crate) async fn load_shown(&self, refresh: bool) -> Result<(Vec<Loaded>, Vec<Shown>), PluginError> {
        let registries = self.registries(refresh).await;
        let live = match host() {
            Some(h) => h.live_plugins().await.map_err(|e| PluginError::Upstream(e.to_string()))?,
            None => vec![],
        };
        let recorded = match host() {
            Some(h) => remember(&h, &registries, &live).await,
            None => vec![],
        };
        let listings = shown(&registries, &live, &recorded);
        Ok((registries, listings))
    }

    /// The store page: its sources, the listings, the host and the words
    /// for what plugins do; read afresh with `refresh`.
    pub(crate) async fn listings_page(&self, refresh: bool) -> Result<Value, PluginError> {
        let (registries, listings) = self.load_shown(refresh).await?;
        let settings = runtime::settings();
        let mut page = json!({
            "registries": source_rows(&registries, &sources(&settings)),
            // Set by the deployment's environment: not changed here.
            "sources_locked": settings.sources.get("indexes") == Some(&palantarr_sdk::SettingSource::Env),
            "listings": listings,
            "uses": use_choices(),
            "capabilities": capability_words(&listings),
        });
        if let (Some(page), Value::Object(host)) = (page.as_object_mut(), host_fields(host().as_ref()).await) {
            page.extend(host);
        }
        Ok(page)
    }
}

/// The server's installer as the store shows it: `host`, its status (null
/// when not registered with a server), and `host_error`, why the status
/// couldn't be read, so a failed read isn't shown as no installer.
async fn host_fields(h: Option<&runtime::Host>) -> Value {
    let Some(h) = h else {
        return json!({ "host": null, "host_error": null });
    };
    match h.host_status().await {
        Ok(status) => json!({ "host": status, "host_error": null }),
        Err(e) => json!({ "host": null, "host_error": e.to_string() }),
    }
}

/// The Plugins page's listings: what's installed here first (running, then
/// not heard from, starting, off), then every registry's other listings. A
/// plugin in two registries is shown from the first; one installed here that
/// no registry lists is shown from what it says of itself.
pub fn shown(registries: &[Loaded], live: &[LivePlugin], recorded: &[Recorded]) -> Vec<Shown> {
    let installed = |id: &str| -> Option<(State, Installed)> {
        let Some(p) = live.iter().find(|p| p.manifest.id == id) else {
            // Seen running before, not now: installed, not heard from.
            let r = recorded.iter().find(|r| r.listing.id == id)?;
            return Some((
                State::NotHeard,
                Installed { version: Some(r.version.clone()), install: r.install.clone(), ..Default::default() },
            ));
        };
        let state = if p.last_seen_secs > QUIET_SECS { State::NotHeard } else { State::Running };
        Some((
            state,
            Installed {
                version: Some(p.manifest.version.clone()),
                install: p.install.clone(),
                last_seen_secs: Some(p.last_seen_secs),
                provides: provides(&p.manifest),
                trust: p.trust.clone(),
                off: p.off.clone(),
            },
        ))
    };
    let mut out: Vec<Shown> = vec![];
    for r in registries {
        for l in &r.listings {
            if out.iter().any(|s| s.listing.id == l.id) {
                continue;
            }
            let (state, installed) = match installed(&l.id) {
                Some((state, i)) => (state, Some(i)),
                None => (State::NotInstalled, None),
            };
            out.push(Shown {
                listing: l.clone(),
                registry: r.url.clone(),
                state,
                installed,
                update: None,
                group: None,
                lacks: vec![],
            });
        }
    }
    // What's been seen running here that no registry lists now (or none can
    // be read): from what was recorded.
    for rec in recorded {
        if out.iter().any(|s| s.listing.id == rec.listing.id) {
            continue;
        }
        if let Some((state, i)) = installed(&rec.listing.id) {
            out.push(Shown {
                listing: rec.listing.clone(),
                registry: rec.registry.clone(),
                state,
                installed: Some(i),
                update: None,
                group: None,
                lacks: vec![],
            });
        }
    }
    let here = live.iter().map(|p| (p.manifest.id.clone(), p.manifest.name.clone()));
    for (id, name) in here {
        if out.iter().any(|s| s.listing.id == id) {
            continue;
        }
        let m = live.iter().find(|p| p.manifest.id == id).map(|p| &p.manifest);
        if let Some((state, i)) = installed(&id) {
            out.push(Shown {
                listing: unlisted(&id, &name, m),
                registry: String::new(),
                state,
                installed: Some(i),
                update: None,
                group: None,
                lacks: vec![],
            });
        }
    }
    // What a running plugin is for and offers is what it says now; a
    // registry's links are shown only when they're web addresses (an index
    // isn't checked as it's read).
    for s in &mut out {
        enrich_shown(s, live);
    }
    out.sort_by(|a, b| {
        a.state.cmp(&b.state).then_with(|| a.listing.name.to_lowercase().cmp(&b.listing.name.to_lowercase()))
    });
    out
}

fn enrich_shown(s: &mut Shown, live: &[LivePlugin]) {
    s.lacks = features::lacking(&s.listing.requires, runtime::server_has);
    s.listing.source.take_if(|l| !index::web_url(l));
    s.listing.docs.take_if(|l| !index::web_url(l));
    if !s.registry.is_empty() {
        for (i, shot) in s.listing.screenshots.iter_mut().enumerate() {
            shot.src = format!("/api/v1/plugins/{}/images/s/{}/{i}", crate::ID, s.listing.id);
        }
    }
    if let Some(p) = live.iter().find(|p| p.manifest.id == s.listing.id) {
        s.listing.uses = p.manifest.uses();
        s.listing.offers = offered(&p.manifest);
    }
    s.group = Use::ALL.into_iter().find(|u| s.listing.uses.contains(u));
    // An update: the registry's newest version is later than the one running
    // here (a missing plugin can't be updated here).
    if s.state == State::Running {
        let here = s.installed.as_ref().and_then(|i| i.version.clone());
        let newest = s.listing.versions.first().map(|v| v.version.clone());
        if let (Some(here), Some(newest)) = (here, newest)
            && is_newer(&newest, &here)
        {
            s.update = Some(newest);
        }
    }
}

/// Whether `newer` is a later version than `installed`: dotted numbers
/// compared in turn (`1.10.0` > `1.9.2`); a pre-release or build suffix is
/// ignored, and a part that isn't a number counts as 0.
pub fn is_newer(newer: &str, installed: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(newer), parts(installed));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// What a running plugin adds, in words.
fn provides(m: &Manifest) -> Vec<Provided> {
    let mut out: Vec<Provided> = m
        .media_types
        .iter()
        .map(|t| Provided {
            kind: "media type".into(),
            label: t.name.clone(),
            details: vec![],
            media_type: Some(t.id.clone()),
        })
        .collect();
    // One chip per kind, the same height on every card: a single one by
    // its name, several by their count.
    let mut kind = |kind: &str, one: &str, names: Vec<String>, single_by_name: bool| {
        let label = match names.len() {
            0 => return,
            1 if single_by_name => names[0].clone(),
            1 => one.to_owned(),
            n => format!("{kind} ×{n}"),
        };
        out.push(Provided { kind: kind.into(), label, details: names, media_type: None });
    };
    kind("views", "view", m.views.iter().map(|v| v.label.clone()).collect(), false);
    kind("viewers", "viewer", m.viewers.iter().map(|v| v.label.clone()).collect(), false);
    kind("widgets", "widget", m.fills.iter().map(|f| f.label.clone()).collect(), false);
    kind("datasets", "dataset", m.datasets.iter().map(|d| d.label.clone()).collect(), false);
    kind("reports", "report", m.reports.iter().map(|r| r.name.clone()).collect(), false);
    let offers = offered(m).iter().map(|o| uses::service_label(o).to_owned()).collect();
    kind("offers", "offers", offers, true);
    out
}

/// The services a plugin offers others, by name, once each.
fn offered(m: &Manifest) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for o in &m.offers {
        if !out.contains(&o.capability) {
            out.push(o.capability.clone());
        }
    }
    out
}

/// Every use, in words: what the Plugins page shows and filters by.
pub fn use_choices() -> Vec<Value> {
    Use::ALL.iter().map(|u| json!({ "id": u, "label": u.label(), "describe": u.describe() })).collect()
}

/// Every capability and service the listings name, in words: what the
/// Plugins page filters by.
pub fn capability_words(listings: &[Shown]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for l in listings.iter().map(|s| &s.listing) {
        for o in &l.offers {
            out.insert(o.clone(), uses::service_label(o).to_owned());
        }
    }
    out.remove("unknown");
    out
}

/// A listing for a plugin installed here that no registry lists, from what
/// it says of itself.
pub(crate) fn unlisted(id: &str, name: &str, m: Option<&Manifest>) -> Listing {
    let kind = if id.ends_with("-integration") {
        index::Kind::Integration
    } else if id.starts_with("demo-") {
        index::Kind::Demo
    } else {
        index::Kind::Native
    };
    let icon = m
        .and_then(|m| {
            m.views.iter().find_map(|v| v.icon.clone()).or_else(|| m.media_types.iter().find_map(|t| t.icon.clone()))
        })
        .unwrap_or_default();
    Listing {
        id: id.into(),
        name: name.into(),
        description: "Installed here; no registry lists it.".into(),
        kind,
        // Proven as far as no registry says.
        status: index::Status::Prototype,
        icon,
        screenshots: vec![],
        media_types: m.map(|m| m.media_types.iter().map(|t| t.id.clone()).collect()).unwrap_or_default(),
        uses: vec![],
        offers: vec![],
        upstream: m.and_then(|m| m.upstream),
        requires: m.map(|m| m.requires.clone()).unwrap_or_default(),
        contract: m.map(|m| m.api_version.clone()),
        license: None,
        source: None,
        docs: None,
        signer: None,
        versions: vec![],
    }
}

/// The plugins dataset: a row for each plugin installed here.
pub(crate) fn installed_rows(listings: Vec<Shown>) -> Vec<BTreeMap<String, Value>> {
    listings
        .into_iter()
        .filter(|s| s.state != State::NotInstalled)
        .map(|s| {
            let version = s.installed.and_then(|i| i.version).unwrap_or_default();
            BTreeMap::from([
                ("id".into(), json!(s.listing.id)),
                ("name".into(), json!(s.listing.name)),
                ("kind".into(), json!(s.listing.kind)),
                ("state".into(), json!(s.state)),
                ("version".into(), json!(version)),
            ])
        })
        .collect()
}

pub(crate) fn updates_stat(listings: &[Shown]) -> FillData {
    let n = listings.iter().filter(|s| s.update.is_some()).count();
    FillData::Stat {
        value: n.to_string(),
        caption: (n > 0).then(|| format!("{n} plugin update{} available", if n == 1 { "" } else { "s" })),
        tone: (n > 0).then_some(Tone::Warn),
        link: Some("#plugins".into()),
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::tests::listing;

    #[tokio::test]
    async fn a_host_status_that_cant_be_read_is_said_not_shown_as_no_installer() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|_| Answer::json(json!({ "error": "down" })).with_status(500)).await;
        let h = runtime::Host::new(up.url(), "http://127.0.0.1:9", None);
        let got = host_fields(Some(&h)).await;
        assert!(got["host"].is_null(), "{got}");
        assert!(got["host_error"].as_str().is_some_and(|e| !e.is_empty()), "{got}");

        let none = host_fields(None).await;
        assert!(none["host"].is_null() && none["host_error"].is_null(), "not registered: no installer, nothing failed");
    }

    #[test]
    fn a_plugin_card_shows_a_chip_per_kind_and_the_names_when_expanded() {
        use palantarr_sdk::{Fill, MediaType, Section, Ui, View};
        let m = Manifest {
            id: "p".into(),
            name: "P".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![
                palantarr_sdk::OfferedCapability::new(palantarr_sdk::service::CALENDAR),
                palantarr_sdk::OfferedCapability::new(palantarr_sdk::service::LIBRARY),
                palantarr_sdk::OfferedCapability::new(palantarr_sdk::service::SEARCH),
            ],
            views: vec![View {
                id: "notes".into(),
                label: "Notes".into(),
                icon: None,
                section: Section::Main,
                order: 0,
                ui: Ui { module: "notes.js".into(), element: "x-notes".into() },
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            fills: (0..5).map(|i| Fill { id: format!("w{i}"), label: format!("W{i}"), ..Default::default() }).collect(),
            ..Default::default()
        };
        let chips: Vec<(String, Vec<String>)> = provides(&m).into_iter().map(|p| (p.label, p.details)).collect();
        assert_eq!(
            chips,
            vec![
                ("Books".into(), vec![]),
                ("view".into(), vec!["Notes".into()]),
                ("widgets ×5".into(), (0..5).map(|i| format!("W{i}")).collect()),
                ("offers ×3".into(), vec!["calendar".into(), "library".into(), "search".into()]),
            ]
        );
        let policy =
            Manifest { offers: vec![palantarr_sdk::OfferedCapability::new(palantarr_sdk::service::POLICY)], ..m };
        assert_eq!(provides(&policy).last().unwrap().label, "decides who sees what");
    }

    fn offering(id: &str, uses: Vec<Use>, offers: &[&str]) -> LivePlugin {
        let mut p = live(id, "1.0.0", 1);
        p.manifest.uses = uses;
        p.manifest.offers = offers.iter().map(|o| palantarr_sdk::OfferedCapability::new(*o)).collect();
        p
    }

    #[test]
    fn a_card_names_the_services_it_offers_in_words() {
        let p = offering("fetch", vec![], &["download.submit", "queue", "fetch.own"]);
        let offers = provides(&p.manifest).into_iter().find(|p| p.kind == "offers").unwrap();
        assert_eq!(offers.label, "offers ×3");
        assert_eq!(offers.details, ["takes downloads", "what's being fetched", "fetch.own"]);
    }

    #[test]
    fn what_a_plugin_is_for_comes_from_it_when_it_runs_and_the_index_when_not() {
        let mut indexed = listing("fetch");
        indexed.uses = vec![Use::Tools];
        let reg =
            Loaded { named: vec![], url: "a".into(), error: None, note: None, signer: None, listings: vec![indexed] };
        let running = offering("fetch", vec![], &["download.submit"]);
        let s = shown(std::slice::from_ref(&reg), std::slice::from_ref(&running), &[]);
        assert_eq!(
            (s[0].listing.uses.clone(), s[0].listing.offers.clone()),
            (vec![Use::Downloader], vec!["download.submit".to_owned()])
        );
        assert_eq!(shown(&[reg], &[], &[])[0].listing.uses, [Use::Tools]);
        // One no registry lists, from itself.
        let own = shown(&[], &[offering("own", vec![Use::Views], &[])], &[]);
        assert_eq!(own[0].listing.uses, [Use::Views]);
        let mut calendar = live("own", "1", 1);
        calendar.manifest.offers = vec![palantarr_sdk::OfferedCapability::new(palantarr_sdk::service::CALENDAR)];
        assert_eq!(shown(&[], &[calendar], &[])[0].listing.offers, ["calendar"]);
    }

    #[test]
    fn each_listing_is_grouped_under_its_first_role() {
        let s = shown(&[], &[offering("idx", vec![Use::Tools, Use::Indexer], &[]), offering("none", vec![], &[])], &[]);
        let group = |id: &str| s.iter().find(|s| s.listing.id == id).unwrap().group;
        assert_eq!((group("idx"), group("none")), (Some(Use::Indexer), None));
    }

    #[test]
    fn the_page_is_told_each_capability_in_words() {
        let mut l = listing("fetch");
        l.offers = vec!["download.submit".into(), "fetch.own".into(), "search".into()];
        let reg = Loaded { named: vec![], url: "a".into(), error: None, note: None, signer: None, listings: vec![l] };
        let words = capability_words(&shown(&[reg], &[], &[]));
        let got: Vec<_> = words.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got, [("download.submit", "takes downloads"), ("fetch.own", "fetch.own"), ("search", "search")]);
    }

    #[test]
    fn a_running_plugin_says_whether_it_is_signed() {
        let mut signed = live("signed", "1", 1);
        signed.trust = Some(palantarr_sdk::PluginTrustView {
            signed: true,
            identity: Some("ci".into()),
            trusted_signer: true,
            ..Default::default()
        });
        let s = shown(&[], &[signed, live("plain", "1", 1)], &[]);
        let trust = |id: &str| s.iter().find(|s| s.listing.id == id).unwrap().installed.as_ref().unwrap().trust.clone();
        assert!(trust("signed").is_some_and(|t| t.signed && t.trusted_signer));
        assert!(trust("plain").is_none());
    }

    #[test]
    fn a_running_plugin_that_is_off_says_why_and_a_viewer_alone_is_something_it_provides() {
        let why = "Off until an admin turns it on.";
        let viewer = json!([{ "id": "page", "label": "Page", "verb": "read", "open": { "kind": "link" } }]);
        let mut pages = LivePlugin { off: Some(why.into()), ..live("pages", "1", 1) };
        pages.manifest.viewers = serde_json::from_value(viewer).unwrap();
        let s = shown(&[], &[pages, live("plain", "1", 1)], &[]);
        let of = |id: &str| s.iter().find(|s| s.listing.id == id).unwrap().installed.clone().unwrap();
        assert_eq!(of("pages").off.as_deref(), Some(why));
        let provides: Vec<_> = of("pages").provides.into_iter().map(|p| (p.kind, p.details)).collect();
        assert_eq!(provides, [("viewers".to_owned(), vec!["Page".to_owned()])]);
        assert_eq!(of("plain").off, None);
    }

    #[test]
    fn the_page_is_told_every_use_in_words() {
        let uses = use_choices();
        assert_eq!(uses.len(), Use::ALL.len());
        assert_eq!(
            uses[1],
            json!({ "id": "downloader", "label": "Downloader", "describe": Use::Downloader.describe() })
        );
    }

    fn live(id: &str, version: &str, last_seen_secs: u64) -> LivePlugin {
        LivePlugin {
            manifest: Manifest { id: id.into(), name: id.into(), version: version.into(), ..Default::default() },
            last_seen_secs,
            install: None,
            trust: None,
            off: None,
        }
    }

    fn versioned(id: &str, version: &str) -> Listing {
        Listing {
            versions: vec![index::Version {
                version: version.into(),
                image: Some("x".into()),
                values: None,
                wasm: None,
                wasm_sha256: None,
                permissions: vec![],
            }],
            ..listing(id)
        }
    }

    #[test]
    fn installed_plugins_come_first_by_state_and_the_first_registry_wins() {
        let a = Loaded {
            named: vec![],
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![listing("one"), listing("two")],
        };
        let b = Loaded {
            named: vec![],
            url: "b".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![listing("two"), listing("three")],
        };
        let running = [live("two", "1.2.0", 3), live("quiet", "0.1.0", 80), live("own", "0.3.0", 1)];
        let s = shown(&[a, b], &running, &[]);
        let got: Vec<_> = s
            .iter()
            .map(|s| {
                (
                    s.listing.id.as_str(),
                    s.registry.as_str(),
                    s.state,
                    s.installed.as_ref().and_then(|i| i.version.as_deref()),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                // Running, by name: one no registry lists is shown from itself.
                ("own", "", State::Running, Some("0.3.0")),
                ("two", "a", State::Running, Some("1.2.0")),
                ("quiet", "", State::NotHeard, Some("0.1.0")),
                ("one", "a", State::NotInstalled, None),
                ("three", "b", State::NotInstalled, None),
            ]
        );
    }

    #[test]
    fn a_link_that_is_not_a_web_address_is_not_shown() {
        let links = |source: &str, docs: &str| Listing {
            source: Some(source.into()),
            docs: Some(docs.into()),
            ..listing("one")
        };
        let a = Loaded {
            named: vec![],
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![
                links("javascript:alert(1)", "https://docs.example/one"),
                Listing { id: "two".into(), ..links("http://code.example/two", "data:text/html,<p>") },
                Listing { id: "three".into(), ..links(" javascript:x", "https://docs.example/three") },
            ],
        };
        let got: Vec<_> =
            shown(&[a], &[], &[]).into_iter().map(|s| (s.listing.id, s.listing.source, s.listing.docs)).collect();
        assert_eq!(
            got,
            [
                ("one".into(), None, Some("https://docs.example/one".into())),
                ("two".into(), Some("http://code.example/two".into()), None),
                ("three".into(), None, Some("https://docs.example/three".into())),
            ]
        );
    }

    #[test]
    fn the_plugins_dataset_is_a_row_for_each_plugin_installed_here() {
        let a = Loaded {
            named: vec![],
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![listing("one"), Listing { kind: index::Kind::Integration, ..listing("two") }],
        };
        let rows = installed_rows(shown(&[a], &[live("two", "1.2.0", 3), live("quiet", "0.1.0", 80)], &[]));
        assert_eq!(
            serde_json::to_value(rows).unwrap(),
            json!([
                { "id": "two", "name": "two", "kind": "integration", "state": "running", "version": "1.2.0" },
                { "id": "quiet", "name": "quiet", "kind": "native", "state": "not_heard", "version": "0.1.0" },
            ])
        );
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(is_newer("1.10.0", "1.9.2"));
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("v2.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
    }

    #[test]
    fn a_newer_registry_version_is_an_update_and_the_record_keeps_whats_stopped() {
        let reg = Loaded {
            named: vec![],
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![versioned("films", "0.3.0")],
        };
        // films runs at 0.2.0; books ran once and has stopped; no registry is
        // read for books.
        let helm = InstallSource {
            kind: palantarr_sdk::InstallKind::Helm,
            name: Some("my-books".into()),
            namespace: Some("media".into()),
        };
        let running = [live("films", "0.2.0", 1)];
        let books = Recorded {
            listing: versioned("books", "1.0.0"),
            version: "1.0.0".into(),
            registry: "b".into(),
            install: Some(helm.clone()),
        };
        let s = shown(&[reg], &running, std::slice::from_ref(&books));
        let films = s.iter().find(|x| x.listing.id == "films").unwrap();
        assert_eq!((films.state, films.update.as_deref()), (State::Running, Some("0.3.0")));
        let books = s.iter().find(|x| x.listing.id == "books").unwrap();
        assert_eq!((books.state, books.registry.as_str(), books.update.as_deref()), (State::NotHeard, "b", None));
        assert_eq!(books.installed.as_ref().and_then(|i| i.version.as_deref()), Some("1.0.0"));
        assert_eq!(books.installed.as_ref().and_then(|i| i.install.as_ref()), Some(&helm));
        // With every registry unreadable, what's recorded is still listed.
        let none = Loaded {
            named: vec![],
            url: "a".into(),
            error: Some("down".into()),
            note: None,
            signer: None,
            listings: vec![],
        };
        let s = shown(
            &[none],
            &[],
            &[Recorded {
                listing: versioned("books", "1.0.0"),
                version: "1.0.0".into(),
                registry: "b".into(),
                install: None,
            }],
        );
        assert_eq!(s.iter().map(|x| x.listing.id.as_str()).collect::<Vec<_>>(), ["books"]);
    }

    #[test]
    fn updates_stat_counts_available_updates() {
        let reg = Loaded {
            named: vec![],
            url: "a".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![versioned("films", "0.3.0"), versioned("books", "1.0.0")],
        };
        let regs = [reg];
        let none = shown(&regs, &[live("films", "0.3.0", 1), live("books", "1.0.0", 1)], &[]);
        assert_eq!(
            updates_stat(&none),
            FillData::Stat { value: "0".into(), caption: None, tone: None, link: Some("#plugins".into()) }
        );
        let one = shown(&regs, &[live("films", "0.2.0", 1), live("books", "1.0.0", 1)], &[]);
        assert_eq!(
            updates_stat(&one),
            FillData::Stat {
                value: "1".into(),
                caption: Some("1 plugin update available".into()),
                tone: Some(Tone::Warn),
                link: Some("#plugins".into()),
            }
        );
        let two = shown(&regs, &[live("films", "0.2.0", 1), live("books", "0.9.0", 1)], &[]);
        assert_eq!(
            updates_stat(&two),
            FillData::Stat {
                value: "2".into(),
                caption: Some("2 plugin updates available".into()),
                tone: Some(Tone::Warn),
                link: Some("#plugins".into()),
            }
        );
    }

    #[test]
    fn shown_rewrites_screenshot_urls_to_the_registry_image_proxy() {
        let mut l = listing("shelf");
        l.screenshots = vec![
            index::Screenshot {
                src: "screenshots/shelf.png".into(),
                caption: "Shelf view".into(),
                kind: Some(index::ScreenshotKind::View),
            },
            index::Screenshot {
                src: "screenshots/shelf-widget.png".into(),
                caption: "Shelf widget".into(),
                kind: Some(index::ScreenshotKind::Widget),
            },
        ];
        let reg = Loaded {
            named: vec![],
            url: "https://r.example/index.yaml".into(),
            error: None,
            note: None,
            signer: None,
            listings: vec![l],
        };
        let out = shown(&[reg], &[], &[]);
        let srcs: Vec<&str> = out[0].listing.screenshots.iter().map(|s| s.src.as_str()).collect();
        assert_eq!(srcs, ["/api/v1/plugins/registry/images/s/shelf/0", "/api/v1/plugins/registry/images/s/shelf/1"]);
    }
}
