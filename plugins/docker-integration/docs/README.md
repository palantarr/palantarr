# Docker integration

Discovers running and stopped Docker containers via a **read-only Docker HTTP socket proxy** to provide:

- **Brokered `dashboard.tiles` provider**: maps labelled containers (supporting both `palantarr.dashboard.*` and existing `homepage.*` labels) into live tiles for **Services** with `up`, `degraded`, and `down` health indicators.
- **`containers` dataset & canned report**: exports container inventory and a **Docker containers by state** report for **Reports**.
- **Doctor check (`upstream`)**: verifies connectivity to the Docker socket proxy.

## Security: use a read-only socket proxy

**Never mount `/var/run/docker.sock` directly into the plugin container.** Direct socket access is equivalent to host root. Run a read-only proxy such as `tecnativa/docker-socket-proxy` with `CONTAINERS=1`, `INFO=1`, and `POST=0`, and point `url` at it over an internal network.

## Supported container labels

Both `palantarr.dashboard.*` (configurable via `labelPrefix`) and `homepage.*` labels are supported:

- `palantarr.dashboard.enable`: `"true"` or `"false"` (explicit `"false"` always hides the container)
- `palantarr.dashboard.group` / `homepage.group`: Services group name
- `palantarr.dashboard.name` / `homepage.name`: Display name
- `palantarr.dashboard.href` / `homepage.href`: Clickable service URL
- `palantarr.dashboard.icon` / `homepage.icon`: Icon name or URL
- `palantarr.dashboard.description` / `homepage.description`: Short subtitle
- `palantarr.dashboard.groups`: Comma-separated palantarr groups allowed to see the tile
- `palantarr.dashboard.order` / `homepage.weight`: Optional integer sort order

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_DOCKER_INTEGRATION_URL` | required | Read-only HTTP Docker socket proxy URL (e.g. http://docker-socket-proxy:2375). Never mount /var/run/docker.sock directly. |
| `token` | `PALANTARR_DOCKER_INTEGRATION_TOKEN` |  | Optional bearer token if your Docker socket proxy requires authentication (secret). |
| `labelPrefix` | `PALANTARR_DOCKER_INTEGRATION_LABEL_PREFIX` | `palantarr.dashboard` | Container label prefix for tile discovery (homepage.* labels are also supported automatically). |
| `includeUnlabelled` | `PALANTARR_DOCKER_INTEGRATION_INCLUDE_UNLABELLED` | `false` | When enabled, containers without dashboard or homepage labels are also exposed under the Docker group. |
