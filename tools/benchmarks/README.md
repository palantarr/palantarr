# Deployment mode benchmarks

Reproducible comparison of **in-process mode** (`palantarr-server-wasm` hosting `.wasm` plugins) versus **distributed mode** (`palantarr-server` + standalone plugin containers).

## Running

From the repository root (requires Rust + `wasm32-wasip2` target for the local harness, or Docker for container metrics):

```powershell unchecked: PowerShell
# Local process benchmark (RSS memory, startup time, /api/v1/library/page p50/p95 latency)
.\tools\benchmarks\modes.ps1

# Include Docker image sizes (requires locally built images via ./palantarr.sh build)
.\tools\benchmarks\modes.ps1 -DockerImages
```

## What it measures

1. **Startup / load time:** time from server start until both demo plugins (`demo-books`, `demo-manga-comics`) answer `/api/v1/library/page`.
2. **Memory footprint (Working Set / RSS):** combined memory of `palantarr-server` + plugins in distributed mode vs. single `palantarr-server-wasm` process in in-process mode.
3. **Request latency (p50 / p95):** 50 sequential `GET /api/v1/library/page` requests spanning both plugins.
4. **Process / container count:** total running processes (or containers in Compose/Kubernetes).
5. **Image sizes (`-DockerImages`):** `palantarr-server` vs. `palantarr-server-wasm` and standalone plugin images.
