# Newznab / Torznab

Native Newznab (Usenet) and Torznab (Torrent) indexer plugin for palantarr.
Queries configured indexer endpoints directly without requiring an external
indexer aggregator.

## Offered capabilities

- `indexer.search` (tags `nzb`, `torrent`) — accepts `query`, `categories`,
  `media_type`, `external_ids` (`imdb`/`tmdb`/`tvdb`),
  `limit`, and `offset`, returning normalized release candidates compatible with
  `prowlarr-integration`. A Torznab item's `minimumratio` and
  `minimumseedtime` are its release's `seed_goal`
  ([Seed goals](../../../docs/administering/storage.md#seed-goals)).
- Interactive `search` across configured indexers.
- Doctor check `indexers` verifying each enabled indexer's `?t=caps` endpoint,
  and **Settings known** naming each default category that isn't an ID; an
  indexer's **Test** says it too. Searches leave it out.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `indexers` | `PALANTARR_NEWZNAB_INTEGRATION_INDEXERS` |  | Configured Usenet (Newznab) and Torrent (Torznab) indexer endpoints. `protocol`: one of `nzb` (Newznab), `torrent` (Torznab). |
| `userAgent` | `PALANTARR_NEWZNAB_INTEGRATION_USER_AGENT` | `palantarr-newznab-integration/0.1` | HTTP User-Agent sent with indexer requests |
