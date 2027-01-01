//! An `identify.hints` provider's plugin: a service that knows what some
//! files are, asked about each item it knows how to ask about.
//!
//! A provider is an [`Integration`] and implements [`Hinter`]; [`Hints`]
//! adapts it to the parts of the plugin (`Integrated(Hints(provider))`),
//! and [`manifest`] is what its manifest says of it.

use async_trait::async_trait;
use futures::{StreamExt, stream};
use palantarr_sdk::{
    Doc, IdentifyHint, IdentifyHints, IdentifyItem, IdentifyRequest, Manifest, OfferedCapability, PluginCheck, Setting,
    integration::{Adapts, Brokered, Integration},
    runtime::PluginError,
    service,
};
use serde_json::Value;

/// Items asked about at once.
const AT_ONCE: usize = 4;

/// A service that knows what some files are.
#[async_trait]
pub trait Hinter: Integration {
    /// What it asks the service about an item.
    type Asking: Send + Sync;

    /// What it would ask about `item`: `None` for one it never asks about.
    fn asking(&self, item: IdentifyItem) -> Option<Self::Asking>;

    /// What the service says the item asked about is, if it knows.
    async fn hint(&self, c: &Self::Config, asking: &Self::Asking) -> Result<Option<IdentifyHint>, PluginError>;
}

/// The hints `h` gives for the items `payload` (an [`IdentifyRequest`])
/// asks about, a few at once. One that fails to be asked is left out; all
/// of them failing is an error.
async fn hints<H: Hinter>(h: &H, c: &H::Config, payload: Value) -> Result<Value, PluginError> {
    let asked: IdentifyRequest =
        serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(format!("not a request: {e}")))?;
    let asking: Vec<H::Asking> = asked.items.into_iter().filter_map(|i| h.asking(i)).collect();
    let answers: Vec<_> =
        stream::iter(asking.into_iter().map(|a| async move { h.hint(c, &a).await })).buffered(AT_ONCE).collect().await;
    let failed = answers.iter().filter(|a| a.is_err()).count();
    if failed > 0 && failed == answers.len() {
        return Err(answers.into_iter().find_map(Result::err).unwrap_or(PluginError::Unsupported));
    }
    let items = answers.into_iter().filter_map(|a| a.ok().flatten()).collect();
    serde_json::to_value(IdentifyHints { items }).map_err(PluginError::upstream)
}

/// A provider's manifest: plugin `id`, `name` at `version`, reaching the
/// service at `host`, offering its hints for the `media_types` it knows
/// (no other media type's files are sent to it), with its `settings` and
/// `docs`.
pub fn manifest(
    id: &str,
    name: &str,
    version: &str,
    host: &str,
    media_types: &[&str],
    settings: Vec<Setting>,
    docs: Vec<Doc>,
) -> Manifest {
    let offer = media_types.iter().fold(OfferedCapability::new(service::IDENTIFY_HINTS), |o, mt| o.media_type(*mt));
    Manifest {
        offers: vec![offer],
        allowed_hosts: vec![host.into()],
        settings,
        checks: vec![PluginCheck { id: "upstream".into(), label: format!("{name} reachable") }],
        docs,
        ..Manifest::new(id, name, version)
    }
}

/// A [`Hinter`] as the parts of a plugin: the hints it gives, brokered.
#[derive(Default)]
pub struct Hints<H>(pub H);

impl<H: Hinter> Adapts for Hints<H> {
    type Inner = H;

    fn inner(&self) -> &H {
        &self.0
    }
}

#[async_trait]
impl<H: Hinter> Brokered for Hints<H> {
    async fn capability(&self, c: &H::Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::IDENTIFY_HINTS => hints(&self.0, c, payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }
}

palantarr_sdk::lacks!(impl[H: Hinter] Hints<H>: Views, Watching, Datasets, Artwork, Assets, Requests, Arrivals, Jobs);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{
        CheckOutcome,
        integration::{Configured, Integrated},
        runtime::{Plugin, UiFile},
    };
    use serde_json::json;

    use super::*;

    /// Knows items named `known…`, fails on `broken…`, never asks of others.
    struct Namer;

    impl Configured for Namer {
        type Config = ();

        fn config() -> Result<(), PluginError> {
            Ok(())
        }
    }

    #[async_trait]
    impl Integration for Namer {
        fn manifest(&self) -> Manifest {
            manifest("namer", "Namer", "0.1.0", "names.example", &["film", "show"], vec![], vec![])
        }

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        async fn check_upstream(&self, _c: &()) -> CheckOutcome {
            CheckOutcome::ok("up")
        }
    }

    #[async_trait]
    impl Hinter for Namer {
        type Asking = String;

        fn asking(&self, item: IdentifyItem) -> Option<String> {
            (!item.name.starts_with("other")).then_some(item.name)
        }

        async fn hint(&self, _c: &(), name: &String) -> Result<Option<IdentifyHint>, PluginError> {
            if name.starts_with("broken") {
                return Err(PluginError::Upstream("down".into()));
            }
            Ok(name.starts_with("known").then(|| IdentifyHint { key: name.clone(), ..Default::default() }))
        }
    }

    fn asked(names: &[&str]) -> Value {
        json!({ "items": names.iter().map(|n| json!({ "key": n, "name": n })).collect::<Vec<_>>() })
    }

    #[tokio::test]
    async fn the_items_it_knows_are_hinted_and_one_failing_is_left_out() {
        let p = Integrated(Hints(Namer));
        let got =
            p.handle_capability(service::IDENTIFY_HINTS, asked(&["known-a", "broken", "unknown", "known-b"])).await;
        let keys: Vec<_> = got.unwrap()["items"].as_array().unwrap().iter().map(|i| i["key"].clone()).collect();
        assert_eq!(keys, [json!("known-a"), json!("known-b")]);
    }

    #[tokio::test]
    async fn all_of_them_failing_is_the_error_and_those_never_asked_dont_count() {
        let p = Integrated(Hints(Namer));
        assert!(matches!(
            p.handle_capability(service::IDENTIFY_HINTS, asked(&["broken", "other"])).await,
            Err(PluginError::Upstream(_))
        ));
        assert!(matches!(
            p.handle_capability(service::IDENTIFY_HINTS, json!([])).await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(p.handle_capability("other", Value::Null).await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn its_one_check_is_the_upstream_and_its_manifest_offers_the_hints() {
        let p = Integrated(Hints(Namer));
        assert_eq!(p.check("upstream").await.unwrap(), CheckOutcome::ok("up"));
        assert!(matches!(p.check("other").await, Err(PluginError::BadRequest(_))));
        let m = p.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(
            (m.offers[0].capability.as_str(), m.checks[0].label.as_str()),
            (service::IDENTIFY_HINTS, "Namer reachable")
        );
    }

    #[test]
    fn the_hints_are_offered_only_for_the_media_types_it_serves() {
        let m = Integrated(Hints(Namer)).manifest();
        assert!(m.offer(service::IDENTIFY_HINTS, Some("film"), None).is_some());
        assert!(m.offer(service::IDENTIFY_HINTS, Some("show"), None).is_some());
        assert_eq!(m.offer(service::IDENTIFY_HINTS, Some("pamphlet"), None), None);
    }
}
