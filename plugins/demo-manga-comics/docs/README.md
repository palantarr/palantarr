# Demo manga & comics plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Source: `plugins/demo-manga-comics`.

Real public-domain and openly licensed comics and manga (metadata only — no
comic files are bundled). Together with
[Demo books](../../demo-books/docs/README.md), it demonstrates a single plugin
serving multiple media types (`comic` and `manga`), each with its own icon and
fields (both declare authors, year, genres, rating and format; manga also
declares volumes).

The catalogue and demo calendar events live in
`plugins/demo-manga-comics/data/catalogue.json`; the static web demo's fixtures
are what the plugin answers over it (`.github/scripts/sync-fixtures.mjs`).
Calendar entries are shifted relative to today
and explicitly labelled `(demo)` (webcomic releases, archive restorations, and
anniversary editions) so no invented date is presented as a real publication
date.

It implements the `calendar`, `library`, `search`, `request` and `lookup`
capabilities. Requests are kept in memory, so a restart forgets them. Items
are identified by media type and id together (requesting a manga as a comic
is refused).

## Sources & licences

All entries are metadata only (no media files are redistributed):

| Title | Type | Creator | Year | Licence | Source |
|---|---|---|---|---|---|
| Pepper&Carrot | Comic | David Revoy | 2014 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | [peppercarrot.com](https://www.peppercarrot.com/) |
| Little Nemo in Slumberland | Comic | Winsor McCay | 1905 | Public Domain | [Comic Book Plus](https://comicbookplus.com/?cid=1051) |
| Krazy Kat | Comic | George Herriman | 1913 | Public Domain (early strips) | [Wikimedia Commons](https://commons.wikimedia.org/wiki/Category:Krazy_Kat) |
| The Yellow Kid | Comic | Richard F. Outcault | 1895 | Public Domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/Category:The_Yellow_Kid) |
| Frankenstein #12 | Comic | Dick Briefer | 1948 | Public Domain in the US (copyright not renewed); may still be protected in countries that don't apply the shorter US term | [Frankenstein (Prize Comics)](https://en.wikipedia.org/wiki/Frankenstein_(Prize_Comics)) |
| Hokusai Manga | Manga | Katsushika Hokusai | 1814 | Public Domain (CC0 scans) | [Smithsonian Libraries](https://www.si.edu/spotlight/hokusai-manga) |
| Give My Regards to Black Jack | Manga | Shuho Sato | 2002 | Free secondary-use licence (Shuho Sato, 2012) — credit: `"Give My Regards to Black Jack" SHUHO SATO` | [densho810.com/free](https://densho810.com/free/) |
| Tagosaku and Mokube's Sightseeing in Tokyo | Manga | Rakuten Kitazawa | 1902 | Public Domain | [Rakuten Kitazawa](https://en.wikipedia.org/wiki/Rakuten_Kitazawa) |

Frankenstein #12 (Prize Comics, March–April 1948) is from Dick Briefer's
humorous run of the monster; its `author` is Briefer and Mary Shelley, whose
creature it is, and its `collection` Frankenstein, so it's found with the
novel, its reading and the 1910 film in the other demos.

### Covers

Only where the image itself is in the public domain or openly licensed,
each from the page that says so. The plugin serves a thumbnail of each from its own
`covers/`, with its credit beside it, compiled in: it never fetches one
(`GET /v1/images/cover/<type>/<id>.jpg`). `.github/scripts/demo-files.mjs`
makes them, and the static demo's copies. The other works have none.

| Title | Cover | Licence | Source |
|---|---|---|---|
| Pepper&Carrot | David Revoy, www.peppercarrot.com (2016) | CC BY 4.0 | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:2016-02-24_vertical-cover_remake_by-David-Revoy.jpg) |
| Little Nemo in Slumberland | The strip of 22 October 1905, by Winsor McCay | Public domain in the US | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Little_Nemo_in_Slumberland_(1905-10-22).jpeg) |
| Frankenstein #12 | Cover by Dick Briefer (Prize Comics, 1948) | Public domain in the US (PD-US-not renewed) | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Frankenstein-Prize-12.jpg) |
| Hokusai Manga | A page of volume 11 by Katsushika Hokusai, scanned by the National Diet Library | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Abe_Seimei_and_Ashiya_Doman_Hokusaimanga.jpg) |

## Settings

None beyond every plugin's base environment (`PALANTARR_SERVER_URL`,
`PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`, `PORT`).

## Installing

As any plugin, by its id `demo-manga-comics`: [Kubernetes](../../../docs/administering/kubernetes.md#plugin-configuration) or
[Docker Compose](../../../docs/administering/docker.md#plugin-configuration).
Compose's `demo` profile runs every demo plugin.
