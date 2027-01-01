# Troubleshooting

Part of the [documentation](../README.md).

- **The sidebar says "Needs attention" or "Action required".** Open the
  **Doctor** (click the status indicator in the sidebar). It lists checks for
  the server, storage, admins, and every plugin, each as it answers, with
  **Fix** or **Forget** buttons for admins where available.

![Doctor health checks](../assets/screenshots/doctor.png)
- **A plugin is missing from the app.** Plugins register on the server's plugin
  port (`8081`, not `8080`) and expire when they stop ([Plugin overview](../developing/plugins/overview.md)). Check the plugin's logs for `registration failed`: the
  usual causes are a wrong `PALANTARR_SERVER_URL`, a
  `PALANTARR_PLUGIN_TOKEN` not derived for its id with the server's key
  (`401`, or `403` for another id's), or a NetworkPolicy blocking port
  `8081`.
- **A plugin is registered, but its media doesn't appear.** A plugin missing a
  required setting (such as an upstream URL or API key) stays registered but is
  left out of merged views and flagged by the Doctor. Open **Plugins**, click
  the plugin, and fill in its required settings (or set the environment
  variables shown beside each field).
- **Can't save an API key or password in plugin Settings (or stored secrets
  stop working after a restart).** The sealing key (`PALANTARR_SECRET_KEY`,
  the file in `PALANTARR_SECRET_KEY_FILE`, or `server.secretKey.existingSecret`
  on Kubernetes) must stay stable across restarts — rotating it makes
  previously sealed plugin secrets unreadable until re-entered. Without
  `PALANTARR_DATA_DIR`, secrets cannot be stored in the UI.
- **The server won't start: "PALANTARR_DATA_DIR keeps plugins' secrets".**
  Set `PALANTARR_SECRET_KEY`, or `PALANTARR_SECRET_KEY_FILE` to a file kept
  apart from the data.
- **It won't start: "the data here was made by another version".** This
  version can't open that data, and leaves it as it is. Go back to the
  version that made it, or begin again:
  - In the app, press **Begin again**. The old data goes to a folder of its
    own in the data folder (`old-data-1`), and is never deleted. How the
    device is set up, its login and titles kept offline stay; its settings
    and the plugins added on it are set up again, and what hasn't reached
    its server isn't sent.
  - On a server, stop palantarr and move `palantarr.db`, `palantarr.db-wal`,
    `palantarr.db-shm` and `files` out of the data folder the message names.
- **The Doctor warns about a plugin you intentionally removed.** The Doctor
  remembers every plugin that has registered so a crashed plugin doesn't vanish
  silently. If you removed it on purpose, click **Forget** next to its check
  in the Doctor (admin only).
- **The Doctor's Updates check says "Couldn't check".** The server couldn't
  reach its release source (offline, firewalled, or the source failed). It
  doesn't affect health; set `PALANTARR_UPDATE_CHECK` to a reachable source or
  `off` ([Configuration](configuration.md)).
- **The Plugin store says it is showing the bundled copy.** When palantarr
  cannot reach its default remote registry URL (offline, private network, or
  firewalled), the registry plugin falls back to the index baked into the
  server image.
- **"Signed out: reload to sign in again".** Your login proxy session expired;
  reload the page to re-authenticate. If this happens on every Argo CD sync,
  set `auth.existingSecret` (`cookie-secret`) so `helm template` does not
  regenerate the session cookie secret on each sync.
- **A new version banner appears.** The server was redeployed since you opened
  the tab; reload to load the matching web UI.
