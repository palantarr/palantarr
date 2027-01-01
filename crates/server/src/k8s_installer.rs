//! Optional in-cluster Kubernetes plugin installer (distributed mode).
//!
//! Off by default so GitOps clusters never grant the server pod write access
//! to Kubernetes workloads. When opted in (`PALANTARR_K8S_INSTALLER=true`,
//! `server.kubernetesInstaller.enabled: true` in the Helm chart), the server
//! manages `palantarr-plugin-<id>` plugin pods in its own namespace using
//! the in-cluster ServiceAccount token: the chart's plugin pod
//! (`PALANTARR_K8S_PLUGIN_POD`, its token's Secret, Deployment, Service and
//! NetworkPolicy with placeholders), filled in for each plugin. A plugin
//! that needs folders, shared memory or more memory has a pod of its own
//! there: what a pod is given is the deployment's to say, never a plugin's
//! or a registry's.
//!
//! Only workloads carrying `palantarr.dev/managed-by: kubernetes-installer`
//! are updated or deleted; Helm- or GitOps-managed plugin pods are never
//! modified.

use std::{collections::BTreeMap, time::Duration};

use palantarr_sdk::{HostInstallRequest, HostMode, HostStatus, HostedPlugin, ManagedBy, index::Artifact};
use palantarr_store::{Store, pod_plugins::PodPlugin};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{plugin_host::HostError, plugin_tokens::PluginTokens, registry::Registry, signing::VerifiedSignature};

const SA_DIR: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const MANAGED_LABEL_KEY: &str = "palantarr.dev/managed-by";
const MANAGED_LABEL_VALUE: &str = "kubernetes-installer";
const PLUGIN_ID_LABEL: &str = "palantarr.io/plugin";
const VERSION_ANNOTATION: &str = "palantarr.dev/plugin-version";

/// The plugin pods the deployment gives the installer: each the pod's
/// objects, with `__ID__`, `__NAME__`, `__IMAGE__`, `__VERSION__` and
/// `__TOKEN__` (its token, derived for its id) for each plugin's own.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PluginPods {
    /// Any plugin's.
    pub any: Vec<Value>,
    /// Those of the plugins given more, by id: folders, shared memory or
    /// limits of their own, the media volume, an environment.
    #[serde(default)]
    pub by_id: BTreeMap<String, Vec<Value>>,
    /// Which of them have the folders, shared memory and limits they need:
    /// one given media alone doesn't.
    #[serde(default)]
    pub needs: Vec<String>,
}

impl PluginPods {
    /// Plugin `id`'s: its own, where the deployment gives that very id one.
    fn of(&self, id: &str) -> &[Value] {
        self.by_id.get(id).unwrap_or(&self.any)
    }
}

/// Configuration for the in-cluster Kubernetes plugin installer.
#[derive(Clone, Debug, Default)]
pub struct K8sInstallerConfig {
    pub enabled: bool,
    pub namespace: String,
    pub pods: PluginPods,
    pub api_url: Option<String>,
    pub bearer_token: Option<String>,
    pub ca_cert_pem: Option<Vec<u8>>,
    pub sig_policy: crate::signing::SignaturePolicy,
}

impl K8sInstallerConfig {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let enabled = var("PALANTARR_K8S_INSTALLER").is_some_and(|v| v == "true");
        let namespace = var("PALANTARR_K8S_NAMESPACE")
            .or_else(|| service_account("namespace"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "default".into());
        let pods = var("PALANTARR_K8S_PLUGIN_POD").map(|f| plugin_pods(&f)).unwrap_or_default();
        let api_url = var("PALANTARR_K8S_API_URL").or_else(|| {
            let host = var("KUBERNETES_SERVICE_HOST")?;
            let port = var("KUBERNETES_SERVICE_PORT").unwrap_or_else(|| "443".into());
            let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host };
            Some(format!("https://{host}:{port}"))
        });
        let bearer_token = service_account("token").filter(|s| !s.is_empty());
        let ca_cert_pem = service_account("ca.crt").map(String::into_bytes);
        let sig_policy = crate::signing::SignaturePolicy::from_env();
        Self { enabled, namespace, pods, api_url, bearer_token, ca_cert_pem, sig_policy }
    }
}

/// The file `name` of the pod's ServiceAccount; none outside a cluster.
fn service_account(name: &str) -> Option<String> {
    match std::fs::read_to_string(format!("{SA_DIR}/{name}")) {
        Ok(text) => Some(text.trim().to_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::warn!(name, error = %e, "the pod's ServiceAccount can't be read");
            None
        }
    }
}

/// The plugin pods in the file `at`; none, said in the log, when they can't
/// be read.
fn plugin_pods(at: &str) -> PluginPods {
    let read = std::fs::read_to_string(at).map_err(|e| e.to_string());
    read.and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())).unwrap_or_else(|e| {
        tracing::error!(at, error = %e, "the chart's plugin pod can't be read: no plugin can be installed");
        PluginPods::default()
    })
}

/// Namespace-scoped Kubernetes plugin pod installer.
#[derive(Clone)]
pub struct K8sInstaller {
    http: reqwest::Client,
    api_url: String,
    namespace: String,
    pods: PluginPods,
    sig_policy: crate::signing::SignaturePolicy,
    registry: Registry,
    store: Store,
    tokens: PluginTokens,
}

#[async_trait::async_trait]
impl crate::installer::Installer for K8sInstaller {
    fn artifact(&self) -> Option<Artifact> {
        Some(Artifact::Image)
    }

    async fn status(&self) -> Result<HostStatus, String> {
        K8sInstaller::status(self).await
    }

    async fn install(&self, req: HostInstallRequest) -> Result<HostedPlugin, HostError> {
        K8sInstaller::install(self, req).await
    }

    async fn uninstall(&self, id: &str) -> Result<bool, HostError> {
        K8sInstaller::uninstall(self, id).await
    }

    async fn health(&self) -> Result<String, String> {
        let plugins =
            self.list_managed().await.map_err(|e| format!("Kubernetes installer can't reach cluster API: {e}"))?;
        let managed = crate::installer::counted(plugins.len(), "no managed pods yet", "1 managed pod", "managed pods");
        Ok(format!("Enabled (Kubernetes installer, {managed})"))
    }
}

impl K8sInstaller {
    /// Builds an installer from the environment, returning `Ok(None)` when
    /// `PALANTARR_K8S_INSTALLER` is not `true`.
    pub fn from_env(registry: Registry, store: Store, tokens: PluginTokens) -> Result<Option<Self>, String> {
        let cfg = K8sInstallerConfig::from_env();
        if !cfg.enabled {
            return Ok(None);
        }
        Self::new(cfg, registry, store, tokens).map(Some)
    }

    /// With the plugins' tokens to hand each pod its own.
    pub fn new(
        cfg: K8sInstallerConfig,
        registry: Registry,
        store: Store,
        tokens: PluginTokens,
    ) -> Result<Self, String> {
        let api_url = cfg
            .api_url
            .ok_or_else(|| {
                "PALANTARR_K8S_INSTALLER=true requires KUBERNETES_SERVICE_HOST or PALANTARR_K8S_API_URL".to_owned()
            })?
            .trim_end_matches('/')
            .to_owned();
        if cfg.pods.any.is_empty() {
            return Err("PALANTARR_K8S_INSTALLER=true requires PALANTARR_K8S_PLUGIN_POD, the chart's plugin pod".into());
        }
        let mut headers = header::HeaderMap::new();
        if let Some(token) = cfg.bearer_token.as_deref() {
            let value = header::HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| format!("invalid ServiceAccount token header: {e}"))?;
            headers.insert(header::AUTHORIZATION, value);
        }
        let mut builder = reqwest::Client::builder().default_headers(headers).timeout(Duration::from_secs(15));
        if let Some(pem) = cfg.ca_cert_pem {
            let cert = reqwest::Certificate::from_pem(&pem)
                .map_err(|e| format!("invalid Kubernetes cluster CA certificate: {e}"))?;
            builder = builder.add_root_certificate(cert);
        }
        let http = builder.build().map_err(|e| format!("failed to build Kubernetes HTTP client: {e}"))?;
        Ok(Self {
            http,
            api_url,
            namespace: cfg.namespace,
            pods: cfg.pods,
            sig_policy: cfg.sig_policy,
            registry,
            store,
            tokens,
        })
    }

    /// Current status and list of Kubernetes-installer-managed plugin
    /// deployments: unlisted, the Kubernetes API's failure.
    pub async fn status(&self) -> Result<HostStatus, String> {
        let plugins = self.list_managed().await?;
        let provided_pods = self.pods.needs.clone();
        Ok(HostStatus { enabled: true, mode: HostMode::Kubernetes, plugins_dir: None, plugins, provided_pods })
    }

    /// Lists Deployments in `self.namespace` managed by this installer.
    pub async fn list_managed(&self) -> Result<Vec<HostedPlugin>, String> {
        let url = format!(
            "{}/apis/apps/v1/namespaces/{}/deployments?labelSelector={}%3D{}",
            self.api_url, self.namespace, MANAGED_LABEL_KEY, MANAGED_LABEL_VALUE
        );
        let resp = self.http.get(&url).send().await.map_err(|e| format!("Kubernetes API request failed: {e}"))?;
        let resp = succeeded(resp, "Kubernetes API answered").await?;
        let list: Value = resp.json().await.map_err(|e| format!("invalid DeploymentList response: {e}"))?;
        let items = list.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut out: Vec<HostedPlugin> = items.iter().filter_map(deployment_to_hosted).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// Creates or updates plugin `id`'s pod: the chart's objects, its own.
    pub async fn install(&self, req: HostInstallRequest) -> Result<HostedPlugin, HostError> {
        validate_plugin_id(&req.id)?;
        let image = req
            .image
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| HostError::BadRequest("Kubernetes install requires a container image reference".into()))?
            .to_owned();
        if image.chars().any(char::is_whitespace) {
            return Err(HostError::BadRequest("container image reference must not contain whitespace".into()));
        }

        let version = req.version.clone().unwrap_or_else(|| tag_from_image(&image));

        // Verify cosign signature for remote OCI images and pin by verified digest.
        let verified_sig =
            self.sig_policy.verified(self.registry.http(), &image, &req).await.map_err(HostError::BadRequest)?;
        self.deploy(&req.id, &image, &version, verified_sig).await
    }

    /// Deploys again each plugin installed from the app whose pod the
    /// cluster lacks (a backup restored onto a new cluster), as its record
    /// says, with the signature verified when it was installed. What
    /// couldn't be, by id, with why.
    pub async fn restore(&self) -> Vec<(String, String)> {
        let records = match self.store.pod_plugins().await {
            Ok(records) => records,
            Err(e) => return vec![("installed plugins".into(), format!("couldn't read their records: {e}"))],
        };
        let mut failed = vec![];
        for record in records {
            if let Err(e) = self.restore_one(&record).await {
                failed.push((record.id, e));
            }
        }
        failed
    }

    /// Deletes a Kubernetes-installer-managed plugin pod (every object the
    /// chart's has), and forgets the plugin from the registry and store.
    pub async fn uninstall(&self, id: &str) -> Result<bool, HostError> {
        validate_plugin_id(id)?;
        let name = resource_name(id);
        let dep_url = format!("{}/apis/apps/v1/namespaces/{}/deployments/{}", self.api_url, self.namespace, name);
        let existing = self.http.get(&dep_url).send().await.map_err(|e| HostError::Failed(e.to_string()))?;
        if existing.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        let existing = succeeded(existing, "Kubernetes API answered").await.map_err(HostError::Failed)?;
        let obj: Value = existing.json().await.map_err(|e| HostError::Failed(e.to_string()))?;
        if !is_managed(&obj) {
            return Err(HostError::Conflict(format!(
                "{id} is not managed by the Kubernetes installer (change it in Helm or GitOps)"
            )));
        }

        for body in self.pods.of(id) {
            let kind = body["kind"].as_str().unwrap_or_default();
            let item = format!("{}/{name}", self.collection(kind)?);
            let del = self.http.delete(&item).send().await.map_err(|e| HostError::Failed(e.to_string()))?;
            if del.status() != StatusCode::NOT_FOUND {
                succeeded(del, &format!("failed to delete {kind} {name}")).await.map_err(HostError::Failed)?;
            }
        }

        tracing::info!(plugin = %id, deployment = %name, namespace = %self.namespace, "deleted plugin pod");
        self.registry.forget_known(&self.store, id).await.map_err(|e| {
            HostError::Failed(format!("{id} stopped, but not all of it was removed: its stored data: {e}"))
        })?;
        Ok(true)
    }

    /// The chart's objects for plugin `id`, running `image` (pinned to what
    /// was verified, if anything was), its install recorded.
    async fn deploy(
        &self,
        id: &str,
        image: &str,
        version: &str,
        verified_sig: Option<VerifiedSignature>,
    ) -> Result<HostedPlugin, HostError> {
        let name = resource_name(id);
        let deploy_image = match &verified_sig {
            Some(v) => pin_image_digest(image, &v.digest),
            None => image.to_owned(),
        };

        let token = self.tokens.token(id);
        let objects = fill(
            self.pods.of(id),
            &[
                ("__ID__", id),
                ("__NAME__", &name),
                ("__IMAGE__", &deploy_image),
                ("__VERSION__", version),
                ("__TOKEN__", &token),
            ],
        );
        let mut url = None;
        for body in &objects {
            let kind = body["kind"].as_str().unwrap_or_default();
            let collection = self.collection(kind)?;
            let item = format!("{collection}/{name}");
            if kind == "Secret" {
                self.replace(&item, &collection, body).await?;
            } else {
                self.upsert(&item, &collection, body, kind).await?;
            }
            url = url.or_else(|| plugin_url(body));
        }
        let url = url.ok_or_else(|| HostError::Failed("the plugin pod sets no PALANTARR_PLUGIN_URL".into()))?;

        // Its id is the pod's from now: signed trust follows only it.
        self.registry
            .bind(&self.store, id, &url)
            .await
            .map_err(|e| HostError::Failed(format!("binding {id} to its pod: {e}")))?;

        let recorded = match &verified_sig {
            Some(v) => self.store.record_plugin_signature(id, Some(&v.signer()), Some(&v.digest)).await,
            None => self.store.record_plugin_signature(id, None, None).await,
        };
        recorded.map_err(|e| HostError::Failed(format!("recording {id}'s signature: {e}")))?;
        let record = PodPlugin { id: id.to_owned(), image: deploy_image.clone(), version: version.to_owned() };
        self.store
            .record_pod_plugin(&record)
            .await
            .map_err(|e| HostError::Failed(format!("recording {id}'s install: {e}")))?;

        tracing::info!(plugin = %id, deployment = %name, namespace = %self.namespace, image = %deploy_image, signed = verified_sig.is_some(), "deployed plugin pod");
        Ok(HostedPlugin {
            id: id.to_owned(),
            version: version.to_owned(),
            source: deploy_image,
            sha256: String::new(),
            managed_by: ManagedBy::Ui,
        })
    }

    /// Plugin `record`'s pod, deployed again if the cluster lacks it.
    async fn restore_one(&self, record: &PodPlugin) -> Result<(), String> {
        let item =
            format!("{}/{}", self.collection("Deployment").map_err(|e| e.to_string())?, resource_name(&record.id));
        let existing = self.http.get(&item).send().await.map_err(|e| format!("Kubernetes API request failed: {e}"))?;
        if existing.status() != StatusCode::NOT_FOUND {
            succeeded(existing, "Kubernetes API answered").await?;
            return Ok(());
        }
        let trust = self.store.plugin_trust(&record.id).await.map_err(|e| format!("reading its trust: {e}"))?;
        let verified = self.sig_policy.kept(&record.id, &record.image, trust.as_ref())?;
        tracing::warn!(plugin = %record.id, "its pod is missing: deploying it again");
        self.deploy(&record.id, &record.image, &record.version, verified).await.map(drop).map_err(|e| e.to_string())
    }

    async fn upsert(&self, item_url: &str, collection_url: &str, body: &Value, kind: &str) -> Result<(), HostError> {
        let existing = self.http.get(item_url).send().await.map_err(|e| HostError::Failed(e.to_string()))?;
        if existing.status() == StatusCode::NOT_FOUND {
            let resp =
                self.http.post(collection_url).json(body).send().await.map_err(|e| HostError::Failed(e.to_string()))?;
            succeeded(resp, &format!("failed to create {kind}")).await.map_err(HostError::Failed)?;
            return Ok(());
        }
        let existing = succeeded(existing, &format!("failed to inspect {kind}")).await.map_err(HostError::Failed)?;
        let obj: Value = existing.json().await.map_err(|e| HostError::Failed(e.to_string()))?;
        if !is_managed(&obj) {
            return Err(HostError::Conflict(format!(
                "existing {kind} is not managed by the Kubernetes installer (update it in Helm or GitOps)"
            )));
        }
        let resp = self
            .http
            .patch(item_url)
            .header(header::CONTENT_TYPE, "application/merge-patch+json")
            .json(&replacing_pod(body, &obj))
            .send()
            .await
            .map_err(|e| HostError::Failed(e.to_string()))?;
        succeeded(resp, &format!("failed to update {kind}")).await.map_err(HostError::Failed)?;
        Ok(())
    }

    /// Creates the Secret `body`, or replaces it: the installer can't read
    /// Secrets, and the admission policy keeps it to its own.
    async fn replace(&self, item_url: &str, collection_url: &str, body: &Value) -> Result<(), HostError> {
        let created =
            self.http.post(collection_url).json(body).send().await.map_err(|e| HostError::Failed(e.to_string()))?;
        let resp = if created.status() == StatusCode::CONFLICT {
            self.http.put(item_url).json(body).send().await.map_err(|e| HostError::Failed(e.to_string()))?
        } else {
            created
        };
        succeeded(resp, "failed to create Secret").await.map_err(HostError::Failed)?;
        Ok(())
    }

    /// Where objects of `kind` are kept in this namespace.
    fn collection(&self, kind: &str) -> Result<String, HostError> {
        let (prefix, plural) = match kind {
            "Deployment" => ("apis/apps/v1", "deployments"),
            "Service" => ("api/v1", "services"),
            "Secret" => ("api/v1", "secrets"),
            "NetworkPolicy" => ("apis/networking.k8s.io/v1", "networkpolicies"),
            other => {
                return Err(HostError::Failed(format!(
                    "the plugin pod has a {other}, which the installer doesn't make"
                )));
            }
        };
        Ok(format!("{}/{prefix}/namespaces/{}/{plural}", self.api_url, self.namespace))
    }
}

fn resource_name(id: &str) -> String {
    format!("palantarr-plugin-{id}")
}

/// `objects` with each placeholder's value in every string.
fn fill(objects: &[Value], values: &[(&str, &str)]) -> Vec<Value> {
    fn walk(v: &Value, values: &[(&str, &str)]) -> Value {
        match v {
            Value::String(s) => Value::String(values.iter().fold(s.clone(), |s, (k, v)| s.replace(k, v))),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, values)).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), walk(x, values))).collect()),
            other => other.clone(),
        }
    }
    objects.iter().map(|o| walk(o, values)).collect()
}

/// The merge patch making a Deployment (or another object) `body`, its pod
/// that and nothing more: a merge keeps what the patch doesn't name, so what
/// the pod in place (`old`) has besides is named as gone.
fn replacing_pod(body: &Value, old: &Value) -> Value {
    fn gone(old: &Map<String, Value>, new: &mut Map<String, Value>) {
        for (k, was) in old {
            match (new.get_mut(k), was) {
                (None, _) => drop(new.insert(k.clone(), Value::Null)),
                (Some(Value::Object(new)), Value::Object(was)) => gone(was, new),
                _ => {}
            }
        }
    }
    let at = "/spec/template/spec";
    let mut patch = body.clone();
    if let (Some(Value::Object(new)), Some(Value::Object(was))) = (patch.pointer_mut(at), old.pointer(at)) {
        gone(was, new);
    }
    patch
}

/// Where a Deployment's plugin registers from (its `PALANTARR_PLUGIN_URL`).
fn plugin_url(deployment: &Value) -> Option<String> {
    deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()?
        .iter()
        .find(|e| e["name"] == "PALANTARR_PLUGIN_URL")?["value"]
        .as_str()
        .map(str::to_owned)
}

fn validate_plugin_id(id: &str) -> Result<(), HostError> {
    if id.is_empty() || id.len() > 45 {
        return Err(HostError::BadRequest(format!("invalid plugin id '{id}'")));
    }
    let bytes = id.as_bytes();
    let valid = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-');
    if !valid {
        return Err(HostError::BadRequest(format!(
            "plugin id '{id}' must be lowercase letters, digits, and hyphens for Kubernetes resources"
        )));
    }
    Ok(())
}

fn is_managed(obj: &Value) -> bool {
    obj.get("metadata").and_then(|m| m.get("labels")).and_then(|l| l.get(MANAGED_LABEL_KEY)).and_then(Value::as_str)
        == Some(MANAGED_LABEL_VALUE)
}

fn tag_from_image(image: &str) -> String {
    crate::oci::tag(image).map_or("latest", |tag| tag.trim_start_matches('v')).to_owned()
}

/// A Kubernetes API answer that failed: its status and what it said.
/// `resp`, when it succeeded; otherwise what `doing` met: its status and body.
async fn succeeded(resp: reqwest::Response, doing: &str) -> Result<reqwest::Response, String> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let said = resp.text().await.unwrap_or_else(|e| format!("(its reason was cut short: {e})"));
    Err(format!("{doing}: {status} {said}"))
}

fn pin_image_digest(image: &str, digest: &str) -> String {
    if image.contains('@') {
        return image.to_owned();
    }
    format!("{image}@{digest}")
}

fn deployment_to_hosted(obj: &Value) -> Option<HostedPlugin> {
    let meta = obj.get("metadata")?;
    let id = meta.get("labels").and_then(|l| l.get(PLUGIN_ID_LABEL)).and_then(Value::as_str)?.to_owned();
    let image = obj
        .get("spec")
        .and_then(|s| s.get("template"))
        .and_then(|t| t.get("spec"))
        .and_then(|s| s.get("containers"))
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("image"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let version = meta
        .get("annotations")
        .and_then(|a| a.get(VERSION_ANNOTATION))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| tag_from_image(&image));
    Some(HostedPlugin { id, version, source: image, sha256: String::new(), managed_by: ManagedBy::Ui })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_pod_that_cant_be_read_is_said_with_why() {
        let logs = palantarr_sdk::testing::Logs::capture();
        let tmp = palantarr_sdk::testing::TempDir::new("plugin-pod");
        let at = tmp.path().join("pod.json");
        let read = || plugin_pods(&at.to_string_lossy()).any;
        assert!(read().is_empty());
        std::fs::write(&at, "{").unwrap();
        assert!(read().is_empty());
        let said = logs.text();
        assert_eq!(said.matches("no plugin can be installed").count(), 2, "{said}");
        assert!(said.contains("EOF while parsing"), "{said}");
        std::fs::write(&at, r#"{"any":[{"kind":"Service"}]}"#).unwrap();
        assert_eq!(read().len(), 1);
    }
}
