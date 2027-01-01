# Demo films & music plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Source: `plugins/demo-films-music`.

Real public-domain films, an open film and a public-domain recording (metadata
only — no video or audio files are bundled). With [Demo books](../../demo-books/docs/README.md)
and [Demo manga & comics](../../demo-manga-comics/docs/README.md) it shows
tags shared by meaning across media types: each silent film's `author` is its
writers and the author of the work it adapts, as a catalogue credits a
source novel, and its `collection` is that work, so `author:"Mary Shelley"`,
`author:"Bram Stoker"`, `author:"Arthur Conan Doyle"` and `genre:horror`
each find a book, its reading, a film and (Frankenstein) a comic together.

It offers the `movie` and `music` media types, each with an icon. A film's
fields are authors, directors, cast, studios, year, genres, collections and
licence; a recording's artists (who performed it), authors (who composed
it), year, genres, collections and licence. It implements `calendar` (with
no events: its titles are all out), `library`, `search`, `request`
and `lookup`. Requests are kept in memory, so a restart forgets them. It adds no
views or fills; its name says "demo".

The catalogue lives in `plugins/demo-films-music/data/catalogue.json`; the
static web demo's fixtures are what the plugin answers over it
(`.github/scripts/sync-fixtures.mjs`).

## Sources & licences

All entries are metadata only (no media files are redistributed). Each is
in the public domain in the US, or openly licensed; where that differs
elsewhere, it says.

| Title | Type | Year | Credits | Licence | Source |
|---|---|---|---|---|---|
| Frankenstein | Film | 1910 | J. Searle Dawley (director, writer), after Mary Shelley; Edison Manufacturing Company | Public domain (US: published 1910) | [Wikipedia](https://en.wikipedia.org/wiki/Frankenstein_(1910_film)) |
| Nosferatu | Film | 1922 | F. W. Murnau (director), Henrik Galeen (screenplay), after Bram Stoker's Dracula; Prana Film | Public domain (US: published 1922; worldwide since 2019) | [Wikipedia](https://en.wikipedia.org/wiki/Nosferatu) |
| Sherlock Holmes | Film | 1916 | Arthur Berthelet (director), H. S. Sheldon (scenario), after William Gillette's play from Arthur Conan Doyle's stories; Essanay Studios | Public domain (US: published 1916) | [Wikipedia](https://en.wikipedia.org/wiki/Sherlock_Holmes_(1916_film)) |
| Big Buck Bunny | Film | 2008 | Sacha Goedegebure (director, writer); Blender Institute. © 2008 Blender Foundation, www.bigbuckbunny.org | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) | [Wikipedia](https://en.wikipedia.org/wiki/Big_Buck_Bunny) |
| Danse macabre | Music | 1915 | Prince's Orchestra, Camille Saint-Saëns (composer); Columbia | Public domain (US: sound recording published 1915, 17 U.S.C. 1401) | [Library of Congress, National Jukebox](https://www.loc.gov/item/jukebox-651962/) |

Nosferatu is an unauthorised adaptation of Dracula: its `author` is Henrik
Galeen and Bram Stoker, as its original German intertitles named Stoker's
novel as the source, and its `collection` Dracula. Danse macabre's `genre`
Horror is the demo's label for a piece about Death's midnight dance.

### Covers

Only where the image itself is in the public domain or openly licensed,
each from the page that says so. The plugin serves a thumbnail of each from its own
`covers/`, with its credit beside it, compiled in: it never fetches one
(`GET /v1/images/cover/<type>/<id>.jpg`). `.github/scripts/demo-files.mjs`
makes them, and the static demo's copies.

| Title | Cover | Licence | Source |
|---|---|---|---|
| Frankenstein | Poster (Edison Manufacturing Company, 1910) | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Frankenstein_(1910)_poster.jpg) |
| Nosferatu | Poster by Albin Grau (1922) | Public domain in the US (PD-US); Grau died in 1971, so it is still protected where the term is 70 years after the artist's death | [Wikipedia](https://en.wikipedia.org/wiki/File:Nosferatu_poster_(Albin_Grau,_1922)_1.jpg) |
| Sherlock Holmes | Trade advertisement (Moving Picture World, 1916) | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Sherlock_Holmes_1916_2.jpg) |
| Big Buck Bunny | Poster, © Blender Foundation, www.bigbuckbunny.org, scaled down | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Big_buck_bunny_poster_big.jpg) |
| Danse macabre | The record's label (Columbia Graphophone Company, 1915), from the Library of Congress National Jukebox | Public domain | [Internet Archive](https://archive.org/details/loc-jukebox-651962-danse-macabre) |

## Settings

None beyond every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `demo-films-music`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
Compose's `demo` profile runs every demo plugin.
