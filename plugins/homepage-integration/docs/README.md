# Homepage integration

Imports existing [Homepage](https://gethomepage.dev/) `services.yaml` definitions into palantarr's **Services** board via the `dashboard.tiles` capability.

## What it provides

- **Brokered `dashboard.tiles` provider**: parses standard Homepage `services.yaml` groups, nested subgroups, links (`href`), descriptions, icons, widget metadata, and optional group restrictions.
- **Doctor check (`services`)**: verifies that the configured `services.yaml` source is reachable and parses cleanly.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `servicesYaml` | `PALANTARR_HOMEPAGE_INTEGRATION_SERVICES_YAML` |  | Pasted Homepage services.yaml content to import as Services tiles. |
| `servicesUrl` | `PALANTARR_HOMEPAGE_INTEGRATION_SERVICES_URL` |  | Optional HTTP/HTTPS URL serving a Homepage services.yaml file (read instead of what's pasted above). |
| `defaultGroups` | `PALANTARR_HOMEPAGE_INTEGRATION_DEFAULT_GROUPS` |  | Optional comma-separated palantarr groups allowed to view imported tiles (leave empty for all signed-in users). |

\* Configure at least one of `servicesYaml` or `servicesUrl`.
