//! Which clusters it reads: those its kubeconfig names, or else the one
//! it runs in, through its service account.

use std::collections::BTreeMap;

use base64::Engine as _;
use palantarr_sdk::runtime::{PluginError, settings};
use serde::Deserialize;

use crate::{ClusterTarget, Kubernetes, PluginConfig};

/// Where Kubernetes mounts a pod's service account: its `token` and `ca.crt`.
#[cfg(not(target_arch = "wasm32"))]
const SERVICE_ACCOUNT: &str = "/var/run/secrets/kubernetes.io/serviceaccount";

impl Kubernetes {
    pub(crate) fn resolve_config(&self) -> Result<PluginConfig, PluginError> {
        if let Some(cfg) = &self.override_config {
            return Ok(cfg.clone());
        }
        let s = settings();
        let skip_tls = s.bool("skipTlsVerify").unwrap_or(false);
        let in_cluster = s.bool("inCluster").unwrap_or(true);
        let cluster_name = s.text("clusterName").unwrap_or("CLUSTER").to_uppercase();

        let mut targets = Vec::new();
        if let Some(kc) = s.text("kubeconfig") {
            let parsed = parse_kubeconfig(kc, skip_tls).map_err(PluginError::BadRequest)?;
            targets.extend(parsed);
        }
        if let Some(url) = s.text("apiUrl") {
            let ca_pem = s.text("caCert").map(|c| c.as_bytes().to_vec());
            targets.push(ClusterTarget {
                name: cluster_name.clone(),
                api_url: url.trim_end_matches('/').to_owned(),
                bearer_token: s.text("token").map(str::to_owned),
                ca_pem,
                client_identity_pem: None,
                skip_tls_verify: skip_tls,
            });
        }
        if targets.is_empty()
            && in_cluster
            && let Some(t) = detect_in_cluster(&cluster_name, skip_tls)
        {
            targets.push(t);
        }
        let prometheus_url = s.text("prometheusUrl").map(|u| u.trim_end_matches('/').to_owned());
        let prometheus_token = s.text("prometheusToken").map(str::to_owned);
        Ok(PluginConfig { targets, prometheus_url, prometheus_token, skip_tls_verify: skip_tls })
    }
}

// ── Kubeconfig & in-cluster auth parsing ────────────────────────────────────

#[derive(Deserialize)]
struct RawKubeconfig {
    #[serde(default)]
    clusters: Vec<RawNamedCluster>,
    #[serde(default)]
    contexts: Vec<RawNamedContext>,
    #[serde(default)]
    users: Vec<RawNamedUser>,
}

#[derive(Deserialize)]
struct RawNamedCluster {
    name: String,
    cluster: RawCluster,
}

#[derive(Deserialize)]
struct RawCluster {
    server: String,
    #[serde(rename = "certificate-authority-data")]
    ca_data: Option<String>,
    #[serde(rename = "insecure-skip-tls-verify", default)]
    insecure_skip_tls_verify: bool,
}

#[derive(Deserialize)]
struct RawNamedContext {
    name: String,
    context: RawContext,
}

#[derive(Deserialize)]
struct RawContext {
    cluster: String,
    user: Option<String>,
}

#[derive(Deserialize)]
struct RawNamedUser {
    name: String,
    user: RawUser,
}

#[derive(Deserialize, Default)]
struct RawUser {
    token: Option<String>,
    #[serde(rename = "client-certificate-data")]
    client_cert_data: Option<String>,
    #[serde(rename = "client-key-data")]
    client_key_data: Option<String>,
}

/// Parses a single- or multi-context kubeconfig YAML into [`ClusterTarget`]s.
pub fn parse_kubeconfig(yaml: &str, global_skip_tls: bool) -> Result<Vec<ClusterTarget>, String> {
    let kc: RawKubeconfig = serde_norway::from_str(yaml).map_err(|e| format!("invalid kubeconfig YAML: {e}"))?;
    let clusters: BTreeMap<String, RawCluster> = kc.clusters.into_iter().map(|c| (c.name, c.cluster)).collect();
    let users: BTreeMap<String, RawUser> = kc.users.into_iter().map(|u| (u.name, u.user)).collect();

    let mut out = Vec::new();
    if kc.contexts.is_empty() {
        for (name, c) in &clusters {
            let ca_pem = c.ca_data.as_deref().map(decode_b64).transpose()?;
            out.push(ClusterTarget {
                name: name.to_uppercase(),
                api_url: c.server.trim_end_matches('/').to_owned(),
                bearer_token: None,
                ca_pem,
                client_identity_pem: None,
                skip_tls_verify: global_skip_tls || c.insecure_skip_tls_verify,
            });
        }
        return Ok(out);
    }

    for ctx in kc.contexts {
        let Some(c) = clusters.get(&ctx.context.cluster) else {
            return Err(format!(
                "kubeconfig context {:?} references unknown cluster {:?}",
                ctx.name, ctx.context.cluster
            ));
        };
        let ca_pem = c.ca_data.as_deref().map(decode_b64).transpose()?;
        let user = ctx.context.user.as_deref().and_then(|u| users.get(u));
        let bearer_token = user.and_then(|u| u.token.clone()).filter(|t| !t.trim().is_empty());
        let client_identity_pem = match user {
            Some(RawUser { client_cert_data: Some(cert), client_key_data: Some(key), .. }) => {
                let mut pem = decode_b64(cert)?;
                if !pem.ends_with(b"\n") {
                    pem.push(b'\n');
                }
                pem.extend_from_slice(&decode_b64(key)?);
                Some(pem)
            }
            _ => None,
        };
        let badge = ctx.name.trim();
        let display = if badge.is_empty() { &ctx.context.cluster } else { badge }.to_uppercase();
        out.push(ClusterTarget {
            name: display,
            api_url: c.server.trim_end_matches('/').to_owned(),
            bearer_token,
            ca_pem,
            client_identity_pem,
            skip_tls_verify: global_skip_tls || c.insecure_skip_tls_verify,
        });
    }
    Ok(out)
}

fn decode_b64(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(cleaned).map_err(|e| format!("invalid base64 in kubeconfig: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn detect_in_cluster(cluster_name: &str, skip_tls: bool) -> Option<ClusterTarget> {
    let env = |name: &str| std::env::var(name).ok();
    in_cluster(env, std::path::Path::new(SERVICE_ACCOUNT), cluster_name, skip_tls)
}

#[cfg(target_arch = "wasm32")]
fn detect_in_cluster(_cluster_name: &str, _skip_tls: bool) -> Option<ClusterTarget> {
    None
}

/// The cluster a pod runs in, from what Kubernetes gives every pod: its
/// API's address in `env`, and the service account's token and CA in the
/// `account` folder. None without them (not run in a cluster).
#[cfg(not(target_arch = "wasm32"))]
fn in_cluster(
    env: impl Fn(&str) -> Option<String>,
    account: &std::path::Path,
    cluster_name: &str,
    skip_tls: bool,
) -> Option<ClusterTarget> {
    let host = env("KUBERNETES_SERVICE_HOST")?;
    let port = env("KUBERNETES_SERVICE_PORT")?;
    let token = std::fs::read_to_string(account.join("token")).ok()?;
    let ca_pem = std::fs::read(account.join("ca.crt")).ok();
    let api_url =
        if host.contains(':') { format!("https://[{host}]:{port}") } else { format!("https://{host}:{port}") };
    Some(ClusterTarget {
        name: cluster_name.to_uppercase(),
        api_url,
        bearer_token: Some(token.trim().to_owned()),
        ca_pem,
        client_identity_pem: None,
        skip_tls_verify: skip_tls,
    })
}

// ── Unit & mocked-HTTP tests ────────────────────────────────────────────────

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_pod_finds_its_cluster_from_its_environment_and_service_account() {
        use palantarr_sdk::testing::{TempDir, env};
        let account = TempDir::new("k8s-service-account");
        let found = |vars: &[(&str, &str)], skip_tls| {
            let vars: Vec<(&str, String)> = vars.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
            in_cluster(env(&vars), account.path(), "home", skip_tls)
        };
        let api = [("KUBERNETES_SERVICE_HOST", "10.96.0.1"), ("KUBERNETES_SERVICE_PORT", "443")];
        // No service account token: not in a cluster.
        assert_eq!(found(&api, false), None);
        std::fs::write(
            account.path().join("token"),
            "ey.token
",
        )
        .expect("a token");
        assert_eq!(
            found(&api, true),
            Some(ClusterTarget {
                name: "HOME".into(),
                api_url: "https://10.96.0.1:443".into(),
                bearer_token: Some("ey.token".into()),
                ca_pem: None,
                client_identity_pem: None,
                skip_tls_verify: true,
            })
        );
        std::fs::write(account.path().join("ca.crt"), "PEM").expect("a CA");
        let ipv6 = found(&[("KUBERNETES_SERVICE_HOST", "fd00::1"), ("KUBERNETES_SERVICE_PORT", "6443")], false)
            .expect("in the cluster");
        assert_eq!((ipv6.api_url.as_str(), ipv6.ca_pem.as_deref()), ("https://[fd00::1]:6443", Some(&b"PEM"[..])));
        // Without the API's address: not in a cluster.
        assert_eq!(found(&api[..1], false), None);
        assert_eq!(found(&api[1..], false), None);
    }

    #[test]
    fn parses_multi_context_kubeconfig_yaml() {
        let ca_b64 = base64::engine::general_purpose::STANDARD
            .encode(b"-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n");
        let yaml = format!(
            r#"
apiVersion: v1
kind: Config
clusters:
  - name: home-cluster
    cluster:
      server: https://home.local:6443/
      certificate-authority-data: "{ca_b64}"
  - name: lab-cluster
    cluster:
      server: https://lab.local:6443
      insecure-skip-tls-verify: true
contexts:
  - name: home
    context:
      cluster: home-cluster
      user: ro-home
  - name: lab
    context:
      cluster: lab-cluster
      user: ro-lab
users:
  - name: ro-home
    user:
      token: tok-home
  - name: ro-lab
    user:
      token: tok-lab
"#
        );
        let targets = parse_kubeconfig(&yaml, false).unwrap();
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].name, "HOME");
        assert_eq!(targets[0].api_url, "https://home.local:6443");
        assert_eq!(targets[0].bearer_token.as_deref(), Some("tok-home"));
        assert!(targets[0].ca_pem.is_some());
        assert!(!targets[0].skip_tls_verify);

        assert_eq!(targets[1].name, "LAB");
        assert_eq!(targets[1].api_url, "https://lab.local:6443");
        assert_eq!(targets[1].bearer_token.as_deref(), Some("tok-lab"));
        assert!(targets[1].skip_tls_verify);

        assert!(parse_kubeconfig(":::not-yaml", false).is_err());
    }
}
