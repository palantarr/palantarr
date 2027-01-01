# Cluster status & Kubernetes reports

The **Kubernetes** plugin adds live cluster visibility to your Home page and structured Kubernetes datasets to **Reports**, without adding any media types.

## Cluster status widget on Home

Each node across your configured clusters appears as a status card showing:

- **Hostname & hardware spec** — architecture or CPU model, core count, and memory capacity.
- **Cluster badge** — uppercase cluster name in the top-right corner (`HOME`, `LAB`, etc.) so multi-cluster labs are easy to tell apart at a glance.
- **Live sparklines** — CPU %, memory %, network throughput, and (when Prometheus exposes them) GPU utilization and temperature.
- **Storage bars** — per-mount filesystem usage bars showing device, mount path, percentage, and used/total capacity.

The widget refreshes by itself, and includes a **Refresh** button in the top-right corner.

## Canned & self-service reports

Open **Reports** to find ready-to-run Kubernetes reports under the **Kubernetes** group in the sidebar:

- **CPU usage by node (%)**
- **Memory usage by node (%)**
- **Pods per node**
- **Pods by namespace**
- **Pod restarts by namespace**
- **Pods by phase**
- **Deployment readiness by namespace**

You can also click **+ New report** and pick any of the Kubernetes datasets (**Kubernetes nodes**, **Kubernetes pods**, **Kubernetes deployments**) in the **Source** menu to build your own filtered charts, tables, or CSV exports.
