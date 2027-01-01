//! Calls to a cluster's API, and the resources it answers, as the plugin
//! reads them.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::ClusterTarget;

// ── Kubernetes API models & parsing helpers ─────────────────────────────────

#[derive(Deserialize)]
pub(crate) struct K8sList<T> {
    #[serde(default = "Vec::new")]
    pub(crate) items: Vec<T>,
}

#[derive(Deserialize)]
pub(crate) struct K8sVersion {
    #[serde(rename = "gitVersion")]
    pub(crate) git_version: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sMeta {
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) namespace: Option<String>,
    #[serde(default)]
    pub(crate) labels: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) annotations: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub(crate) struct K8sNode {
    pub(crate) metadata: K8sMeta,
    #[serde(default)]
    pub(crate) status: K8sNodeStatus,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sNodeStatus {
    #[serde(default)]
    pub(crate) capacity: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) allocatable: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) conditions: Vec<K8sCondition>,
    #[serde(default)]
    pub(crate) addresses: Vec<K8sAddress>,
    #[serde(rename = "nodeInfo", default)]
    pub(crate) node_info: K8sNodeInfo,
}

#[derive(Deserialize)]
pub(crate) struct K8sCondition {
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) status: String,
}

#[derive(Deserialize)]
pub(crate) struct K8sAddress {
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) address: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sNodeInfo {
    #[serde(default)]
    pub(crate) architecture: String,
    #[serde(rename = "osImage", default)]
    pub(crate) os_image: String,
    #[serde(rename = "kubeletVersion", default)]
    pub(crate) kubelet_version: String,
}

#[derive(Deserialize)]
pub(crate) struct K8sNodeMetrics {
    pub(crate) metadata: K8sMeta,
    #[serde(default)]
    pub(crate) usage: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub(crate) struct K8sPod {
    pub(crate) metadata: K8sMeta,
    #[serde(default)]
    pub(crate) spec: K8sPodSpec,
    #[serde(default)]
    pub(crate) status: K8sPodStatus,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sPodSpec {
    #[serde(rename = "nodeName")]
    pub(crate) node_name: Option<String>,
    #[serde(default)]
    pub(crate) containers: Vec<Value>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sPodStatus {
    pub(crate) phase: Option<String>,
    #[serde(rename = "containerStatuses", default)]
    pub(crate) container_statuses: Vec<K8sContainerStatus>,
}

#[derive(Deserialize)]
pub(crate) struct K8sContainerStatus {
    #[serde(default)]
    pub(crate) ready: bool,
    #[serde(rename = "restartCount", default)]
    pub(crate) restart_count: u64,
}

#[derive(Deserialize)]
pub(crate) struct K8sDeployment {
    pub(crate) metadata: K8sMeta,
    #[serde(default)]
    pub(crate) spec: K8sDeploymentSpec,
    #[serde(default)]
    pub(crate) status: K8sDeploymentStatus,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sDeploymentSpec {
    pub(crate) replicas: Option<u64>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sDeploymentStatus {
    #[serde(rename = "readyReplicas")]
    pub(crate) ready_replicas: Option<u64>,
    #[serde(rename = "availableReplicas")]
    pub(crate) available_replicas: Option<u64>,
    #[serde(rename = "unavailableReplicas")]
    pub(crate) unavailable_replicas: Option<u64>,
}

#[derive(Deserialize)]
pub(crate) struct K8sIngress {
    pub(crate) metadata: K8sMeta,
    #[serde(default)]
    pub(crate) spec: K8sIngressSpec,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressSpec {
    #[serde(default)]
    pub(crate) tls: Vec<Value>,
    #[serde(default)]
    pub(crate) rules: Vec<K8sIngressRule>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressRule {
    pub(crate) host: Option<String>,
    #[serde(default)]
    pub(crate) http: Option<K8sIngressHttp>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressHttp {
    #[serde(default)]
    pub(crate) paths: Vec<K8sIngressPath>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressPath {
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) backend: Option<K8sIngressBackend>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressBackend {
    #[serde(default)]
    pub(crate) service: Option<K8sIngressService>,
}

#[derive(Deserialize, Default)]
pub(crate) struct K8sIngressService {
    pub(crate) name: Option<String>,
}

// ── HTTP transport (native reqwest with custom CA/mTLS; Wasm sdk::http) ─────

/// What a client is made with: whether it skips checking certificates, the
/// authority it trusts besides, and who it says it is, both PEM.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Trust = (bool, Option<Vec<u8>>, Option<Vec<u8>>);

/// The client for `trust`, kept from one call to the next: one made for
/// each call opens a connection, and agrees its TLS, for each. A few are
/// kept, since settings that change leave the ones before behind.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn client(trust: Trust) -> Result<reqwest::Client, String> {
    use palantarr_sdk::sync::Locked as _;
    const KEPT: usize = 16;
    static CLIENTS: std::sync::Mutex<Vec<(Trust, reqwest::Client)>> = std::sync::Mutex::new(vec![]);
    let mut clients = CLIENTS.locked();
    if let Some((_, client)) = clients.iter().find(|(t, _)| *t == trust) {
        return Ok(client.clone());
    }
    let (skip_tls_verify, ca_pem, identity_pem) = &trust;
    let mut builder = reqwest::Client::builder().danger_accept_invalid_certs(*skip_tls_verify);
    if let Some(ca) = ca_pem {
        let cert = reqwest::Certificate::from_pem(ca).map_err(|e| format!("invalid CA certificate: {e}"))?;
        builder = builder.add_root_certificate(cert);
    }
    if let Some(id_pem) = identity_pem {
        let id = reqwest::Identity::from_pem(id_pem).map_err(|e| format!("invalid client cert/key: {e}"))?;
        builder = builder.identity(id);
    }
    let client = builder.build().map_err(|e| format!("TLS client error: {e}"))?;
    clients.truncate(KEPT - 1);
    clients.insert(0, (trust, client.clone()));
    Ok(client)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn k8s_get<T: for<'de> Deserialize<'de>>(target: &ClusterTarget, path: &str) -> Result<T, String> {
    let client = client((target.skip_tls_verify, target.ca_pem.clone(), target.client_identity_pem.clone()))?;
    let mut req = client.get(format!("{}{}", target.api_url, path)).header("Accept", "application/json");
    if let Some(tok) = &target.bearer_token {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_else(|e| format!("(its reason was cut short: {e})"));
        return Err(format!("HTTP {status}: {}", body.chars().take(180).collect::<String>()));
    }
    resp.json::<T>().await.map_err(|e| format!("invalid JSON from {path}: {e}"))
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn k8s_get<T: for<'de> Deserialize<'de>>(target: &ClusterTarget, path: &str) -> Result<T, String> {
    if target.client_identity_pem.is_some() {
        return Err(
            "mTLS client certificates require native container mode (use a ServiceAccount bearer token in Wasm mode)"
                .into(),
        );
    }
    let client = palantarr_sdk::http::Client::new();
    let mut req = client.get(format!("{}{}", target.api_url, path)).header("Accept", "application/json");
    if let Some(tok) = &target.bearer_token {
        req = req.header("Authorization", format!("Bearer {tok}"));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.is_success() {
        return Err(format!("HTTP {}: {}", resp.status(), resp.text().chars().take(180).collect::<String>()));
    }
    resp.json::<T>().map_err(|e| e.to_string())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{
        io::{BufRead as _, BufReader, Write as _},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use super::*;

    /// A cluster's API that counts the connections made to it.
    fn counting() -> (String, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let (at, made) =
            (format!("http://{}", listener.local_addr().expect("it listens")), Arc::new(AtomicUsize::new(0)));
        let count = made.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                count.fetch_add(1, Ordering::SeqCst);
                std::thread::spawn(move || {
                    let mut stream = stream.expect("a connection");
                    let lines = BufReader::new(stream.try_clone().expect("a second handle")).lines();
                    for _ in lines.map_while(Result::ok).filter(String::is_empty) {
                        let answer = "HTTP/1.1 200 OK\r\ncontent-length: 12\r\n\r\n{\"items\":[]}";
                        stream.write_all(answer.as_bytes()).expect("a caller that reads");
                    }
                });
            }
        });
        (at, made)
    }

    fn cluster(api_url: String) -> ClusterTarget {
        ClusterTarget {
            name: "home".into(),
            api_url,
            bearer_token: None,
            ca_pem: None,
            client_identity_pem: None,
            skip_tls_verify: false,
        }
    }

    #[tokio::test]
    async fn a_refusal_cut_short_says_its_reason_didnt_come() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let target = cluster(format!("http://{}", listener.local_addr().expect("it listens")));
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a connection");
            let mut asked = BufReader::new(stream.try_clone().expect("a second handle")).lines();
            assert!(asked.by_ref().map_while(Result::ok).any(|l| l.is_empty()));
            stream
                .write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 99\r\n\r\nnodes is")
                .expect("a caller that reads");
        });
        let said = k8s_get::<K8sList<K8sNode>>(&target, "/api/v1/nodes").await.err().expect("refused");
        assert!(said.starts_with("HTTP 403 Forbidden: ") && said.contains("cut short"), "{said}");
    }

    #[tokio::test]
    async fn calls_to_a_cluster_share_a_connection() {
        let (api_url, made) = counting();
        let target = cluster(api_url);
        for _ in 0..5 {
            let nodes: K8sList<K8sNode> = k8s_get(&target, "/api/v1/nodes").await.unwrap();
            assert!(nodes.items.is_empty());
        }
        assert_eq!(made.load(Ordering::SeqCst), 1);
    }
}
