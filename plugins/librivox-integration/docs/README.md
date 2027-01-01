# LibriVox

Zero-config public-domain audiobooks plugin backed by the official
[LibriVox API](https://librivox.org/api/info) (no HTML scraping).

## Capabilities

- Media type: `audiobook` (language, runtime, sections, licence `"Public Domain"`),
  tagged `author`, `genre` and `narrator` (each section's readers): the
  library filters by them (`narrator:"Ann One"`).
- `library`, `search`, `lookup`, `request` (hands off the official `url_zip_file`,
  escaped as a URL, to brokered `download.submit` with `tag: "http"` when
  `palantarr-http-download` is installed; a refusal is in the request's message).
- An item names its recording (`librivox`) and its Internet Archive item
  (`iarchive`, from `url_iarchive`) in `external_ids`. LibriVox has no
  covers: its cover comes from an `artwork` provider for `iarchive`, such as
  the [Internet Archive integration](../../archive-org-integration/docs/README.md).
- Brokered `discover` (the `recent` audiobook list for **Activity & Discovery**;
  LibriVox ranks nothing, so there is no `popular` list).
- Doctor check `upstream` verifying the LibriVox API is reachable.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_LIBRIVOX_INTEGRATION_URL` | `https://librivox.org` | LibriVox, or a mirror of it: its API and its books' feeds are under it |
| `language` | `PALANTARR_LIBRIVOX_INTEGRATION_LANGUAGE` |  | Optional language filter, e.g. English, French, German |
| `userAgent` | `PALANTARR_LIBRIVOX_INTEGRATION_USER_AGENT` | `palantarr-librivox-integration/0.1` | Generic User-Agent sent with LibriVox API requests |
