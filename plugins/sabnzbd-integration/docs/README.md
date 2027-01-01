# SABnzbd integration

Connects palantarr to a [SABnzbd](https://sabnzbd.org/) Usenet download client.

## What it provides

- **Home widget (`SABnzbd`)**: live download speed, active queue count, and paused state indicator.
- **Unified Activity & History**: exposes the `queue` and `history` capabilities so the Activity plugin displays live Usenet downloads and completed/failed history alongside torrent and `*arr` clients.
- **Usenet download capabilities (`tag: "nzb"`)**: offers `download.submit`, `queue`, and `download.remove` for other plugins.
- **Reports**: exports the `queue` dataset and a canned **SABnzbd queue by category** report.
- **Health monitoring (`download-health`)**: watches the queue and emits deduplicated `download.completed`, `download.failed`, and `download.stalled` events on the event bus.
- **Doctor check (`upstream`)**: verifies SABnzbd reachability, version, and API key validity.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_SABNZBD_INTEGRATION_URL` | required | Internal URL of your SABnzbd instance, e.g. http://sabnzbd:8080 |
| `apiKey` | `PALANTARR_SABNZBD_INTEGRATION_API_KEY` |  | SABnzbd API key (Config -> General -> Security) (secret). |
| `publicUrl` | `PALANTARR_SABNZBD_INTEGRATION_PUBLIC_URL` |  | Browser-accessible SABnzbd URL for linking from the Home widget |
| `stalledMinutes` | `PALANTARR_SABNZBD_INTEGRATION_STALLED_MINUTES` | `30` | A download that hasn't moved for this many minutes is stalled: Notifications can say so |
