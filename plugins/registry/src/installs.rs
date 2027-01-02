//! Installing, uninstalling and forgetting a plugin through the server,
//! and the record of what's been seen running here.

use palantarr_sdk::{
    HostInstallRequest, HostMode, HostStatus, InstallSource, LivePlugin,
    index::{self, Listing},
    runtime::{self, PluginError},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Registry,
    listings::unlisted,
    named_id,
    sources::{Loaded, sources, values_file},
};

/// The storage collection of what's been seen running here.
const RECORDED: &str = "installed";

/// A plugin seen running here, as this plugin remembers it (its own
/// storage): so it's listed, as installed, even when no registry can be
/// read or it has stopped, until it's forgotten.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recorded {
    pub listing: Listing,
    /// The version last seen running.
    pub version: String,
    /// The registry it was listed in, if any.
    #[serde(default)]
    pub registry: String,
    /// How it was deployed when last seen running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSource>,
}

impl Registry {
    /// Installs on `h` the plugin `body` names: the artifact it gives, or
    /// else the registries' listing's newest version, with the permissions
    /// the admin approved.
    pub(crate) async fn install(&self, h: &runtime::Host, body: &Value) -> Result<Value, PluginError> {
        let id = named_id(Some(body))?;
        // Which artifact to install is the installer's: unknown, nothing is.
        let status =
            h.host_status().await.map_err(|e| PluginError::Upstream(format!("the server's installer: {e}")))?;
        // The permissions the admin approved as they installed it.
        let approve: Vec<String> = body
            .get("approve")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        let req = HostInstallRequest { approve, ..self.install_request(&status, id, body).await? };
        let installed = h.host_install(&req).await.map_err(refused_or_bad)?;
        Ok(json!(installed))
    }

    /// What the installer that says `status` is asked to install as `id`,
    /// as `body` has it or the registries list it.
    async fn install_request(
        &self,
        status: &HostStatus,
        id: String,
        body: &Value,
    ) -> Result<HostInstallRequest, PluginError> {
        let unsigned_waived: Vec<String> =
            sources(&runtime::settings()).into_iter().filter(|s| s.allow_unsigned).map(|s| s.url).collect();
        let artifact = if status.mode == HostMode::Kubernetes { index::Artifact::Image } else { index::Artifact::Wasm };
        let given = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_owned);
        match (artifact, given("image"), given("wasm").or_else(|| given("source"))) {
            // An artifact named outright: installed as it is.
            (index::Artifact::Image, Some(image), _) => {
                Ok(HostInstallRequest { version: given("version"), ..HostInstallRequest::image(id, image) })
            }
            (index::Artifact::Wasm, _, Some(wasm)) => Ok(HostInstallRequest {
                version: given("version"),
                sha256: given("sha256"),
                ..HostInstallRequest::wasm(id, wasm)
            }),
            // Else the registries' listing, its newest version.
            _ => {
                let registries = self.registries(false).await;
                let req = listed(&registries, &id, artifact, &unsigned_waived)?;
                if artifact == index::Artifact::Image && !status.provided_pods.contains(&id) {
                    plain_pod_will_do(&registries, &req).await?;
                }
                Ok(req)
            }
        }
    }
}

/// What's been seen running here, after recording what's running now (at a
/// version not yet recorded). A failure to read or
/// write the record leaves it out: the live plugins are still listed.
pub(crate) async fn remember(h: &runtime::Host, registries: &[Loaded], live: &[LivePlugin]) -> Vec<Recorded> {
    let store = h.store();
    let mut recorded: Vec<Recorded> = match store.list_all::<Recorded>(RECORDED, "", None).await {
        Ok(docs) => docs.into_iter().map(|d| d.value).collect(),
        Err(e) => {
            palantarr_sdk::log::warn!(error = e; "what was installed before can't be read: only what's running is listed");
            vec![]
        }
    };
    for p in live {
        let id = &p.manifest.id;
        if recorded.iter().any(|r| &r.listing.id == id && r.version == p.manifest.version && r.install == p.install) {
            continue;
        }
        let from =
            registries.iter().find_map(|r| r.listings.iter().find(|l| &l.id == id).map(|l| (l.clone(), r.url.clone())));
        let (listing, registry) =
            from.unwrap_or_else(|| (unlisted(id, &p.manifest.name, Some(&p.manifest)), String::new()));
        let rec = Recorded { listing, version: p.manifest.version.clone(), registry, install: p.install.clone() };
        if store.put(RECORDED, id, &rec, runtime::Expect::Any).await.is_ok() {
            recorded.retain(|r| &r.listing.id != id);
            recorded.push(rec);
        }
    }
    recorded
}

/// Drops what the store recorded of plugin `id`.
pub(crate) async fn forget_recorded(h: &runtime::Host, id: &str) -> Result<(), PluginError> {
    let _ = h.store().delete(RECORDED, id, runtime::Expect::Any).await.map_err(PluginError::upstream)?;
    Ok(())
}

/// What the server said to an install, uninstall or forget: a permission
/// refused stays one (the app offers to approve it); anything else is the
/// request's fault.
pub(crate) fn refused_or_bad(e: runtime::HostError) -> PluginError {
    match e {
        e @ runtime::HostError::PermissionDenied { .. } => e.into(),
        e => PluginError::BadRequest(e.to_string()),
    }
}

/// How to install plugin `id` as `artifact` from the first of `registries`
/// that lists it with one (waived from those in `unsigned_waived`). Without
/// one, why not: each listing's reason, and each registry that couldn't be
/// read.
fn listed(
    registries: &[Loaded],
    id: &str,
    artifact: index::Artifact,
    unsigned_waived: &[String],
) -> Result<HostInstallRequest, PluginError> {
    let mut why = vec![];
    for reg in registries {
        if let Some(e) = &reg.error {
            why.push(format!("{} couldn't be read: {e}", reg.url));
        }
        let Some(l) = reg.listings.iter().find(|l| l.id == id) else { continue };
        match index::install_request(l, reg.signer.as_ref(), None, artifact, runtime::server_has) {
            Ok(req) => return Ok(waived(req, unsigned_waived.contains(&reg.url))),
            Err(e) => why.push(format!("{}: {e}", reg.url)),
        }
    }
    if why.is_empty() {
        why.push("listed in none".into());
    }
    Err(PluginError::BadRequest(format!("{id} can't be installed from the configured registries: {}", why.join("; "))))
}

/// Refuses what `req` installs from `registries` where its values file asks
/// for more than the plain pod, which is all this deployment gives it: it
/// would start, and fail later. One whose file can't be read is installed.
async fn plain_pod_will_do(registries: &[Loaded], req: &HostInstallRequest) -> Result<(), PluginError> {
    let id = &req.id;
    let versions = registries.iter().flat_map(|r| &r.listings).filter(|l| &l.id == id).flat_map(|l| &l.versions);
    let Some(at) = versions.filter(|v| v.image == req.image).find_map(|v| v.values.as_deref()) else {
        return Ok(());
    };
    match values_file(at).await.and_then(|text| index::asks_of_its_pod(&text)) {
        Ok(false) => Ok(()),
        Ok(true) => Err(PluginError::BadRequest(format!(
            "{id} needs folders or memory this deployment doesn't give its pod: give them in the chart's \
             plugins.pods.{id} (its `runs` and `resources`, as {at} has them), then install it"
        ))),
        Err(e) => {
            palantarr_sdk::log::warn!(plugin = id.as_str(), at = at, error = e.as_str(); "what its pod needs can't be read: it's installed with the plain one");
            Ok(())
        }
    }
}

/// `req`, from a source an admin allowed unsigned installs from (`allowed`):
/// installed whether or not it's signed.
fn waived(req: HostInstallRequest, allowed: bool) -> HostInstallRequest {
    if !allowed {
        return req;
    }
    HostInstallRequest { require_signature: Some(false), ..req }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::{Answer, Upstream};

    use super::*;
    use crate::tests::listing;

    fn loaded(url: &str, listings: Vec<Listing>) -> Loaded {
        Loaded { url: url.into(), error: None, note: None, signer: None, listings, named: vec![] }
    }

    fn versioned(id: &str, wasm: Option<&str>) -> Listing {
        let version = index::Version {
            version: "1.0.0".into(),
            image: None,
            values: None,
            wasm: wasm.map(str::to_owned),
            wasm_sha256: None,
            permissions: vec![],
        };
        Listing { versions: vec![version], ..listing(id) }
    }

    #[tokio::test]
    async fn an_install_is_refused_when_the_server_cant_say_how_it_installs() {
        let up = Upstream::start(|asked| {
            if asked.method == "GET" {
                Answer::json(json!({ "error": "down" })).with_status(500)
            } else {
                Answer::json(json!({}))
            }
        })
        .await;
        let h = runtime::Host::new(up.url(), "http://127.0.0.1:9", None);
        let got = Registry::new().install(&h, &json!({ "id": "p", "wasm": "oci://example.com/p:1" })).await;
        assert!(got.is_err(), "{got:?}");
        assert!(up.asked().iter().all(|a| a.method == "GET"), "nothing installed: {:?}", up.asked());
    }

    /// What's asked of the Kubernetes installer for `p`, listed with its
    /// values file `values`, where the deployment gives `provided` pods of
    /// their own: its image, or why nothing is.
    async fn asked_with(values: Answer, provided: &[&str]) -> Result<Option<String>, String> {
        let up = Upstream::start(move |_| values.clone()).await;
        let mut l = versioned("p", None);
        l.versions[0].image = Some("example.com/p:1.0.0".into());
        l.versions[0].values = Some(format!("{}/values.yaml", up.url()));
        let status = json!({ "enabled": true, "mode": "kubernetes", "provided_pods": provided });
        let store = Registry::having_read(vec![loaded("a", vec![l])]).await;
        let got = store.install_request(&serde_json::from_value(status).unwrap(), "p".into(), &json!({})).await;
        got.map(|req| req.image).map_err(|e| e.to_string())
    }

    #[tokio::test]
    async fn a_plugin_whose_pod_isnt_given_what_it_needs_is_refused_saying_why() {
        let yaml = |text: &str| Answer::text("text/yaml", text);
        let installed = Ok(Some("example.com/p:1.0.0".to_owned()));
        let asks = || yaml("runs:\n  writable:\n    - { path: /tmp, sizeLimit: 1Gi }\n");
        let why = asked_with(asks(), &["q"]).await.unwrap_err();
        assert!(why.contains("plugins.pods.p") && why.contains("/values.yaml"), "{why}");
        assert_eq!(asked_with(asks(), &["p"]).await, installed, "the deployment gives it a pod");
        assert_eq!(asked_with(yaml("image: { repository: p }\n"), &[]).await, installed, "it asks for nothing");
        let logs = palantarr_sdk::testing::Logs::capture();
        assert_eq!(asked_with(Answer::status(404), &[]).await, installed, "its file can't be read");
        assert!(logs.text().contains("what its pod needs can't be read"), "{}", logs.text());
    }

    #[test]
    fn a_listing_is_installed_from_the_first_registry_that_has_its_artifact_else_says_why_not() {
        let wasm = index::Artifact::Wasm;
        let found = listed(
            &[loaded("a", vec![versioned("p", None)]), loaded("b", vec![versioned("p", Some("oci://b/p:1"))])],
            "p",
            wasm,
            &["b".into()],
        )
        .unwrap();
        assert_eq!((found.wasm.as_str(), found.require_signature), ("oci://b/p:1", Some(false)));

        let none = listed(&[loaded("a", vec![listing("p")]), loaded("b", vec![versioned("p", None)])], "p", wasm, &[]);
        let why = none.unwrap_err().to_string();
        assert!(why.contains("p has no versions") && why.contains("has no WebAssembly component"), "{why}");

        let unread = Loaded { error: Some("timed out".into()), ..loaded("c", vec![]) };
        let why = listed(&[unread], "p", wasm, &[]).unwrap_err().to_string();
        assert!(why.contains("c couldn't be read: timed out"), "{why}");
    }

    #[test]
    fn a_source_allowed_unsigned_installs_waives_signed_and_unsigned_alike() {
        let req = |signed: bool| HostInstallRequest {
            signer: signed.then(|| palantarr_sdk::ExpectedSigner::new("i", "s")),
            require_signature: signed.then_some(true),
            ..HostInstallRequest::wasm("p", "ghcr.io/o/p-wasm:1")
        };
        for signed in [true, false] {
            assert_eq!(waived(req(signed), true).require_signature, Some(false), "signed: {signed}");
            assert_eq!(waived(req(signed), false).require_signature, req(signed).require_signature);
        }
    }
}
