# Demo books plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Real public-domain books from [Project Gutenberg](https://www.gutenberg.org/),
and [LibriVox](https://librivox.org/)'s public-domain readings of three of them
(metadata only — no book or audio files are bundled), so a fresh palantarr has
something to show with no external apps behind it. One of the demo plugins:
with [demo manga & comics](../../demo-manga-comics/docs/README.md),
[demo games](../../demo-games/docs/README.md) and
[demo films & music](../../demo-films-music/docs/README.md), they arrive as
separate providers, the way real plugins do.

The catalogue and demo calendar events live in `plugins/demo-books/data/catalogue.json`;
the static web demo's fixtures are what the plugin answers over it
(`.github/scripts/sync-fixtures.mjs`). Calendar entries are shifted relative
to today and explicitly labelled `(demo)` (anniversary, illustrated, and
restored editions) so no invented date is presented as a real publication date.

It offers the `book` and `audiobook` media types, each with an icon and the
fields authors, year, genres, collections, rating and format (readings also
narrators), and every capability: `calendar`, `library`, `search`, `request`
and `lookup`. Frankenstein, Dracula and The Adventures of Sherlock Holmes
share their `author`, `genre` and `collection` with their readings here and
with the films and comic of the same works in the other demos, so
`author:"Mary Shelley"` or `genre:horror` finds them across types. Requests are kept in memory, so a restart
forgets them (the app then shows them as requested).

Every label it adds to the app says "demo", so nothing it shows passes for
one of palantarr's own features. It adds:

| | |
|---|---|
| Book notes (demo) (a view) | the library's books, each with a note of your own, kept by the plugin |
| Books wanted (demo) (a Home stat) | how many books it would fetch |
| By the same author (demo) (an item panel) | the author's other books |

Both fills read its catalogue directly, so they ask the server's policies
first ([age limits](../../age-restriction/docs/README.md)): the count and the list are of
what the user may see.

It's also what `./palantarr.sh verify` asserts against: in the server's
default calendar window (a week back, four weeks on) it always returns 3
entries, its library holds 6 books, and searching for `austen` finds 3.

## Sources & licences

All entries are metadata only (no media files are redistributed). LibriVox
says of its recordings and cover art that they are in the public domain
([LibriVox](https://librivox.org/pages/public-domain/)): in the USA, and
perhaps elsewhere.

| Title | Author | Year | Licence | Source |
|---|---|---|---|---|
| Pride and Prejudice | Jane Austen | 1813 | Public Domain | [Project Gutenberg #1342](https://www.gutenberg.org/ebooks/1342) |
| Frankenstein; or, The Modern Prometheus | Mary Shelley | 1818 | Public Domain | [Project Gutenberg #84](https://www.gutenberg.org/ebooks/84) |
| Emma | Jane Austen | 1815 | Public Domain | [Project Gutenberg #158](https://www.gutenberg.org/ebooks/158) |
| The Time Machine | H. G. Wells | 1895 | Public Domain | [Project Gutenberg #35](https://www.gutenberg.org/ebooks/35) |
| Alice's Adventures in Wonderland | Lewis Carroll | 1865 | Public Domain | [Project Gutenberg #11](https://www.gutenberg.org/ebooks/11) |
| Moby-Dick; or, The Whale | Herman Melville | 1851 | Public Domain | [Project Gutenberg #2701](https://www.gutenberg.org/ebooks/2701) |
| Persuasion | Jane Austen | 1817 | Public Domain | [Project Gutenberg #105](https://www.gutenberg.org/ebooks/105) |
| Dracula | Bram Stoker | 1897 | Public Domain | [Project Gutenberg #345](https://www.gutenberg.org/ebooks/345) |
| The Adventures of Sherlock Holmes | Arthur Conan Doyle | 1892 | Public Domain | [Project Gutenberg #1661](https://www.gutenberg.org/ebooks/1661) |

Readings (`audiobook`), each public domain (LibriVox):

| Title | Author | Read by | Source |
|---|---|---|---|
| Frankenstein; or The Modern Prometheus (1818) | Mary Shelley | Cori Samuel | [LibriVox #2030](https://librivox.org/frankenstein-or-the-modern-prometheus-1818-by-mary-wollstonecraft-shelley/) |
| Dracula (version 3) | Bram Stoker | Kara Shallenberg | [LibriVox #10747](https://librivox.org/dracula-by-bram-stoker-2/) |
| Adventures of Sherlock Holmes (version 2) | Arthur Conan Doyle | Ruth Golding | [LibriVox #4135](https://librivox.org/the-adventures-of-sherlock-holmes-by-sir-arthur-conan-doyle/) |

### Covers

Only where the image itself is in the public domain or openly licensed,
each from the page that says so. The plugin serves a thumbnail of each from its own
`covers/`, with its credit beside it, compiled in: it never fetches one
(`GET /v1/images/cover/<type>/<id>.jpg`). `.github/scripts/demo-files.mjs`
makes them, and the static demo's copies.

| Title | Cover | Licence | Source |
|---|---|---|---|
| Frankenstein (book) | Title page of the first edition (1818), scanned by Christie's | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Christie%27s_auction_scan_of_Frankenstein_1818.jpg) |
| Dracula (book) | First edition (Archibald Constable and Company, 1897), photographed by the British Library | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Dracula-First-Edition-1897.jpg) |
| The Adventures of Sherlock Holmes (book) | First edition cover (George Newnes, 1892), from Open Library | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Adventures_of_sherlock_holmes.jpg) |
| Pride and Prejudice (book) | Standard Ebooks' cover | CC0 1.0 | [Standard Ebooks](https://github.com/standardebooks/jane-austen_pride-and-prejudice/blob/91ffbebc833e7e4d06730afbb81a6024dc92e7cc/LICENSE.md) |
| Emma (book) | Standard Ebooks' cover | CC0 1.0 | [Standard Ebooks](https://github.com/standardebooks/jane-austen_emma/blob/68be953da29805a3f0474027f65727c917064c03/LICENSE.md) |
| The Time Machine (book) | Standard Ebooks' cover | CC0 1.0 | [Standard Ebooks](https://github.com/standardebooks/h-g-wells_the-time-machine/blob/fbd98543d4195ffdd8dbb90facb4309223bcb147/LICENSE.md) |
| Frankenstein (reading) | LibriVox cover art | Public domain | [LibriVox](https://librivox.org/frankenstein-or-the-modern-prometheus-1818-by-mary-wollstonecraft-shelley/) |
| Dracula (reading) | LibriVox cover art | Public domain | [LibriVox](https://librivox.org/dracula-by-bram-stoker-2/) |
| Adventures of Sherlock Holmes (reading) | LibriVox cover art | Public domain | [LibriVox](https://librivox.org/the-adventures-of-sherlock-holmes-by-sir-arthur-conan-doyle/) |

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `wantedCaption` | `PALANTARR_DEMO_BOOKS_WANTED_CAPTION` |  | Shown under the Books wanted count |
| `catalogueKey` | `PALANTARR_DEMO_BOOKS_CATALOGUE_KEY` |  | A made-up key: the Books wanted count says when one is set (secret). |

Plus every plugin's (`PALANTARR_SERVER_URL`, `PALANTARR_PLUGIN_URL`,
`PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `demo-books`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
Compose's `demo` profile runs every demo plugin.
