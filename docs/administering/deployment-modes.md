# Setup

Part of the [documentation](../README.md).

palantarr is a **server** (API, storage and plugin registry), a **web app**, and **plugins** for everything else: the plugin store, the [default plugins](plugins.md#default-plugins) and whatever you install.

## Choose your path

- **[Docker Compose](docker.md)** — recommended for most users on one machine (Linux, macOS, or Windows via Docker Desktop). Defaults to **in-process** plugins.
- **[Kubernetes](kubernetes.md)** — OCI Helm charts, Argo CD, OIDC login, and NetworkPolicies. Defaults to **distributed** plugin pods.
- **[Desktop & native](desktop.md)** — the Tauri desktop app for Windows, macOS, and Linux, or running the server natively without containers.
- **[Configuration](configuration.md)** — full reference of server, web, and plugin environment variables and `/data` storage.

## In-process vs. distributed plugins

palantarr runs the same `v1` plugin contract in two deployment modes — and you can mix both at the same time:

| | In-process mode | Distributed mode |
|---|---|---|
| **Server image** | `ghcr.io/palantarr/images/palantarr-server-wasm` | `ghcr.io/palantarr/images/palantarr-server` (lean, no Wasm runtime) |
| **Default on** | [Docker Compose](docker.md) | [Kubernetes](kubernetes.md) |
| **How plugins run** | Sandboxed WebAssembly (`wasm32-wasip2`) components inside the server | Separate containers or pods registering on port `8081` |
| **Containers / pods** | `server`, `web` and the plugin store | The same, and one per plugin, defaults included |
| **Default plugins** | Installed as wasm by the server (`PALANTARR_DEFAULT_PLUGINS`) | Run as pods or containers of their own, or installed by the Kubernetes installer |
| **Managing plugins** | One-click in **Plugins**, `PALANTARR_PLUGINS`, or `PALANTARR_PLUGINS_DIR` | Compose profiles, Helm (`palantarr-plugin`), Argo CD / Flux, or opt-in Kubernetes pod installer (`server.kubernetesInstaller.enabled`) |
| **Best for** | Single-machine homelabs, low memory, quick setup | Clusters, GitOps, non-Wasm plugins, container-level isolation |

> **Fail-fast safety:** The lean `palantarr-server` image does not include Wasmtime. Starting it with `PALANTARR_PLUGIN_HOST=true`, `PALANTARR_PLUGINS`, or `PALANTARR_PLUGINS_DIR` exits immediately and tells you to switch to `palantarr-server-wasm`.

For plugin management details see [Managing plugins](plugins.md); for Wasm sandboxing, tokens, and NetworkPolicies see [Security](security.md); to benchmark both modes on your own machine see [`tools/benchmarks/`](../../tools/benchmarks/README.md).
