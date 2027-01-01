//! Prometheus, where it's set: node metrics now and over time, and disks.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::status::{DiskBar, round1};

pub(crate) struct PromSnapshot {
    cpu: BTreeMap<String, Vec<f64>>,
    mem: BTreeMap<String, Vec<f64>>,
    net: BTreeMap<String, Vec<f64>>,
    gpu: BTreeMap<String, Vec<f64>>,
    temp: BTreeMap<String, Vec<f64>>,
    disks: BTreeMap<String, Vec<DiskBar>>,
}

impl PromSnapshot {
    fn lookup<'a, V>(&'a self, map: &'a BTreeMap<String, V>, node: &str, ip: Option<&str>) -> Option<&'a V> {
        let lower = node.to_lowercase();
        if let Some(v) = map.get(&lower) {
            return Some(v);
        }
        if let Some(ip) = ip
            && let Some(v) = map.get(&ip.to_lowercase())
        {
            return Some(v);
        }
        let short = lower.split('.').next().unwrap_or(&lower);
        map.iter().find(|(k, _)| k.split('.').next() == Some(short)).map(|(_, v)| v)
    }

    pub(crate) fn for_node(&self, node: &str, ip: Option<&str>) -> PromNodeMetrics {
        let cpu_history = self.lookup(&self.cpu, node, ip).cloned().unwrap_or_default();
        let mem_history = self.lookup(&self.mem, node, ip).cloned().unwrap_or_default();
        let net_history = self.lookup(&self.net, node, ip).cloned().unwrap_or_default();
        let gpu_history = self.lookup(&self.gpu, node, ip).cloned().unwrap_or_default();
        let temp_history = self.lookup(&self.temp, node, ip).cloned().unwrap_or_default();
        let disks = self.lookup(&self.disks, node, ip).cloned().unwrap_or_default();
        PromNodeMetrics {
            cpu_current: cpu_history.last().copied(),
            mem_current: mem_history.last().copied(),
            net_current: net_history.last().copied(),
            gpu_current: gpu_history.last().copied(),
            temp_current: temp_history.last().copied(),
            cpu_history,
            mem_history,
            net_history,
            gpu_history,
            temp_history,
            disks,
        }
    }
}

// ── Optional Prometheus enrichment ──────────────────────────────────────────

#[derive(Deserialize)]
struct PromResponse<T> {
    status: String,
    data: Option<PromData<T>>,
}

#[derive(Deserialize)]
struct PromData<T> {
    #[serde(default = "Vec::new")]
    result: Vec<T>,
}

#[derive(Deserialize)]
struct PromMatrixSeries {
    metric: BTreeMap<String, String>,
    #[serde(default)]
    values: Vec<(f64, String)>,
}

#[derive(Deserialize)]
struct PromVectorSample {
    metric: BTreeMap<String, String>,
    value: (f64, String),
}

#[derive(Deserialize)]
struct PromBuildInfo {
    status: String,
    data: Option<BTreeMap<String, Value>>,
}

#[derive(Default)]
pub(crate) struct PromNodeMetrics {
    pub(crate) cpu_current: Option<f64>,
    pub(crate) mem_current: Option<f64>,
    pub(crate) net_current: Option<f64>,
    pub(crate) gpu_current: Option<f64>,
    pub(crate) temp_current: Option<f64>,
    pub(crate) cpu_history: Vec<f64>,
    pub(crate) mem_history: Vec<f64>,
    pub(crate) net_history: Vec<f64>,
    pub(crate) gpu_history: Vec<f64>,
    pub(crate) temp_history: Vec<f64>,
    pub(crate) disks: Vec<DiskBar>,
}

pub(crate) async fn fetch_prometheus(url: &str, token: Option<&str>, skip_tls: bool) -> Result<PromSnapshot, String> {
    let end = chrono::Utc::now().timestamp();
    let start = end - 30 * 60;
    let unread =
        |what: &str, e: &String| tracing::warn!(what, error = %e, "a node metric can't be read: shown without it");
    let cpu = prom_range(
        url,
        token,
        skip_tls,
        r#"100 - (avg by (instance, node) (rate(node_cpu_seconds_total{mode="idle"}[2m])) * 100)"#,
        start,
        end,
    )
    .await?;
    let mem = prom_range(
        url,
        token,
        skip_tls,
        "(1 - (node_memory_MemAvailable_bytes / node_memory_MemTotal_bytes)) * 100",
        start,
        end,
    )
    .await
    .inspect_err(|e| unread("memory", e))
    .unwrap_or_default();
    let net = prom_range(
        url,
        token,
        skip_tls,
        r#"sum by (instance, node) (rate(node_network_receive_bytes_total{device!~"lo|veth.*|cali.*|flannel.*|cni.*|cilium.*|docker.*|kube-.*"}[2m]) + rate(node_network_transmit_bytes_total{device!~"lo|veth.*|cali.*|flannel.*|cni.*|cilium.*|docker.*|kube-.*"}[2m])) / 1024"#,
        start,
        end,
    )
    .await
    .inspect_err(|e| unread("network", e))
    .unwrap_or_default();
    let gpu = prom_range(
        url,
        token,
        skip_tls,
        "max by (instance, node) (intel_gpu_engine_busy_percent or DCGM_FI_DEV_GPU_UTIL or drm_gpu_busy_percent)",
        start,
        end,
    )
    .await
    .inspect_err(|e| unread("GPU use", e))
    .unwrap_or_default();
    let temp = prom_range(
        url,
        token,
        skip_tls,
        "max by (instance, node) (node_hwmon_temp_celsius or node_thermal_zone_temp)",
        start,
        end,
    )
    .await
    .inspect_err(|e| unread("temperatures", e))
    .unwrap_or_default();
    let disks = prom_disks(url, token, skip_tls).await.inspect_err(|e| unread("disks", e)).unwrap_or_default();
    Ok(PromSnapshot { cpu, mem, net, gpu, temp, disks })
}

pub(crate) async fn prom_buildinfo(url: &str, token: Option<&str>, skip_tls: bool) -> Result<String, String> {
    let info: PromBuildInfo = prom_get(url, token, skip_tls, "/api/v1/status/buildinfo", &[]).await?;
    if info.status != "success" {
        return Err(format!("status {}", info.status));
    }
    Ok(info
        .data
        .and_then(|d| d.get("version").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| "ok".into()))
}

async fn prom_range(
    url: &str,
    token: Option<&str>,
    skip_tls: bool,
    expr: &str,
    start: i64,
    end: i64,
) -> Result<BTreeMap<String, Vec<f64>>, String> {
    let resp: PromResponse<PromMatrixSeries> = prom_get(
        url,
        token,
        skip_tls,
        "/api/v1/query_range",
        &[("query", expr.to_owned()), ("start", start.to_string()), ("end", end.to_string()), ("step", "60".into())],
    )
    .await?;
    let mut map = BTreeMap::new();
    if resp.status == "success"
        && let Some(data) = resp.data
    {
        for series in data.result {
            if let Some(host) = prom_host_key(&series.metric) {
                let vals: Vec<f64> = series
                    .values
                    .into_iter()
                    .filter_map(|(_, v)| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .map(round1)
                    .collect();
                if !vals.is_empty() {
                    map.insert(host, vals);
                }
            }
        }
    }
    Ok(map)
}

async fn prom_disks(url: &str, token: Option<&str>, skip_tls: bool) -> Result<BTreeMap<String, Vec<DiskBar>>, String> {
    let filter = r#"fstype!~"tmpfs|overlay|squashfs|proc|sysfs|cgroup.*|devtmpfs|nsfs|autofs|fuse.*",mountpoint!~"/var/lib/kubelet.*|/run.*|/sys.*|/proc.*""#;
    let size_resp: PromResponse<PromVectorSample> = prom_get(
        url,
        token,
        skip_tls,
        "/api/v1/query",
        &[("query", format!("node_filesystem_size_bytes{{{filter}}}"))],
    )
    .await?;
    let avail_resp: PromResponse<PromVectorSample> = prom_get(
        url,
        token,
        skip_tls,
        "/api/v1/query",
        &[("query", format!("node_filesystem_avail_bytes{{{filter}}}"))],
    )
    .await?;

    let mut avail_map: BTreeMap<(String, String, String), f64> = BTreeMap::new();
    if let Some(data) = avail_resp.data {
        for s in data.result {
            if let (Some(host), Some(dev), Some(mnt), Ok(val)) =
                (prom_host_key(&s.metric), s.metric.get("device"), s.metric.get("mountpoint"), s.value.1.parse::<f64>())
            {
                avail_map.insert((host, dev.clone(), mnt.clone()), val);
            }
        }
    }

    let mut by_host: BTreeMap<String, Vec<DiskBar>> = BTreeMap::new();
    if let Some(data) = size_resp.data {
        for s in data.result {
            if let (Some(host), Some(dev), Some(mnt), Ok(total)) =
                (prom_host_key(&s.metric), s.metric.get("device"), s.metric.get("mountpoint"), s.value.1.parse::<f64>())
            {
                if total <= 0.0 || !total.is_finite() {
                    continue;
                }
                let avail = avail_map.get(&(host.clone(), dev.clone(), mnt.clone())).copied().unwrap_or(0.0);
                let used = (total - avail).max(0.0);
                let pct = round1((used / total * 100.0).clamp(0.0, 100.0));
                let list = by_host.entry(host).or_default();
                if !list.iter().any(|d| d.device == *dev && d.mount == *mnt) {
                    list.push(DiskBar {
                        device: dev.clone(),
                        mount: mnt.clone(),
                        used_bytes: used,
                        total_bytes: total,
                        pct,
                    });
                }
            }
        }
    }
    for list in by_host.values_mut() {
        list.sort_by(|a, b| (&a.mount, &a.device).cmp(&(&b.mount, &b.device)));
    }
    Ok(by_host)
}

fn prom_host_key(metric: &BTreeMap<String, String>) -> Option<String> {
    let raw = metric
        .get("node")
        .or_else(|| metric.get("nodename"))
        .or_else(|| metric.get("kubernetes_node"))
        .or_else(|| metric.get("instance"))?;
    let stripped = raw.split(':').next().unwrap_or(raw).trim();
    if stripped.is_empty() { None } else { Some(stripped.to_lowercase()) }
}

#[cfg(not(target_arch = "wasm32"))]
async fn prom_get<T: for<'de> Deserialize<'de>>(
    base_url: &str,
    token: Option<&str>,
    skip_tls: bool,
    path: &str,
    query: &[(&str, String)],
) -> Result<T, String> {
    let client = crate::upstream::client((skip_tls, None, None))?;
    let mut req = client.get(format!("{base_url}{path}")).query(query);
    if let Some(tok) = token {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    resp.json::<T>().await.map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
async fn prom_get<T: for<'de> Deserialize<'de>>(
    base_url: &str,
    token: Option<&str>,
    _skip_tls: bool,
    path: &str,
    query: &[(&str, String)],
) -> Result<T, String> {
    let client = palantarr_sdk::http::Client::new();
    let mut req = client.get(format!("{base_url}{path}"));
    for (k, v) in query {
        req = req.query_pair(*k, v);
    }
    if let Some(tok) = token {
        req = req.header("Authorization", format!("Bearer {tok}"));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<T>().map_err(|e| e.to_string())
}
