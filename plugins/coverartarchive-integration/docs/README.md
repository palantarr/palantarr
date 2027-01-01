# Cover Art Archive

Covers for music, by MusicBrainz release or release group, from the
[Cover Art Archive](https://coverartarchive.org). No key.

## Capabilities

- `artwork`: for each music item whose `musicbrainz_release` (else
  `musicbrainz_release_group`) is a MusicBrainz id, its front cover,
  served through palantarr. The archive is asked only when the cover is
  shown, at the size shown (250, 500 or 1200 pixels); one it has none for
  is shown as no cover.
- Doctor check `upstream`: the Cover Art Archive answers.

Approving the `artwork` service sends the Cover Art Archive the MusicBrainz
ids of the covers shown. MusicBrainz itself isn't asked.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `url` | `PALANTARR_COVERARTARCHIVE_INTEGRATION_URL` | `https://coverartarchive.org` | The Cover Art Archive |
| `userAgent` | `PALANTARR_COVERARTARCHIVE_INTEGRATION_USER_AGENT` | `palantarr-coverartarchive-integration/0.1` | Generic User-Agent sent with Cover Art Archive requests |

## Testing

`tests/upstream` holds the Cover Art Archive's recorded answers;
`tools/record-upstream.sh coverartarchive` records them again.
