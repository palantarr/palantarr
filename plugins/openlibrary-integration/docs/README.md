# Open Library

Covers for books and audiobooks, by ISBN, from
[Open Library](https://openlibrary.org). No key.

## Capabilities

- `artwork`: for each book or audiobook whose `isbn` is a valid ISBN-10 or
  ISBN-13 (hyphens and spaces dropped, its check digit held), a cover,
  served through palantarr. Open Library is asked only when the cover is
  shown, for its large image; one it has none for is shown as no cover.
- Doctor check `upstream`: Open Library's covers answer.

Approving the `artwork` service sends Open Library the ISBNs of the
covers shown.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `coversUrl` | `PALANTARR_OPENLIBRARY_INTEGRATION_COVERS_URL` | `https://covers.openlibrary.org` | Open Library's covers |
| `userAgent` | `PALANTARR_OPENLIBRARY_INTEGRATION_USER_AGENT` | `palantarr-openlibrary-integration/0.1` | Generic User-Agent sent with Open Library requests |

## Testing

`tests/upstream` holds Open Library's recorded answers;
`tools/record-upstream.sh openlibrary` records them again.
