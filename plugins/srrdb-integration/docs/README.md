# srrDB

What scene releases are, from [srrDB](https://www.srrdb.com), which lists
them with their IMDb ids. No key.

## Capabilities

- `identify.hints`: for each item whose name, or its folder's, is shaped
  like a scene release (no spaces, words joined by dots or underscores, a
  `-GROUP` at its end), the IMDb id srrDB lists for exactly that release,
  in any case. Other names are never sent. Offered for films and series
  only: Movies and TV weigh the id into what they identify, and hold it
  to the catalogue; no other manager's files are sent.
- Doctor check `upstream`: srrDB answers.

Approving a manager's `identify.hints` need sends srrDB the release names
of the files it identifies.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiUrl` | `PALANTARR_SRRDB_INTEGRATION_API_URL` | `https://api.srrdb.com` | srrDB's API |
| `userAgent` | `PALANTARR_SRRDB_INTEGRATION_USER_AGENT` | `palantarr-srrdb-integration/0.1` | Generic User-Agent sent with srrDB requests |

## Testing

`tests/upstream` holds srrDB's recorded answers;
`tools/record-upstream.sh srrdb` records them again.
