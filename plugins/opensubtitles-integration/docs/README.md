# OpenSubtitles

What files are by their hash, from [OpenSubtitles.com](https://www.opensubtitles.com)'s
REST API, which lists subtitles by the hash of the file each was made for.
Needs an API key (free: an account, then API consumers). It searches only;
it never downloads a subtitle.

## Capabilities

- `identify.hints`: for each item sent with its `size-ends-64k` hash
  (OpenSubtitles' moviehash), the feature
  more than half of the subtitles matching that hash name: a film's IMDb
  and TMDB ids, an episode's series' (the episode said in the detail).
  Items without a hash are never sent. Offered for films and series
  only: Movies and TV weigh the ids into what they identify, and hold
  them to the catalogue; no other manager's files are sent.
- Doctor check `upstream`: OpenSubtitles answers, and takes the key.

Approving a manager's `identify.hints` need sends OpenSubtitles the hashes
of the files it identifies.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `apiKey` | `PALANTARR_OPENSUBTITLES_INTEGRATION_API_KEY` |  | An OpenSubtitles.com consumer's API key (opensubtitles.com, API consumers) (secret). |
| `apiUrl` | `PALANTARR_OPENSUBTITLES_INTEGRATION_API_URL` | `https://api.opensubtitles.com/api/v1` | OpenSubtitles.com's REST API |

## Testing

`tests/upstream` holds OpenSubtitles' recorded answers, without who
uploaded each subtitle; `tools/record-upstream.sh opensubtitles` records
them again, with `PALANTARR_OPENSUBTITLES_INTEGRATION_API_KEY` set.
