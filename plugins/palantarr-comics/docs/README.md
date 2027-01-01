# Palantarr Comics (`palantarr-comics`)

The **Comics** plugin is a native palantarr manager for comic books: one
record per file, an issue (`Saga #13`), a volume or a one-shot. It needs no
key: it identifies files by what they hold and what they're called. A
catalogue plugin for comics is optional, for search and dates.

What every manager does (searching, blocklisting, importing, identifying,
picking a release, `variant`) is [Media managers](../../../docs/administering/managers.md); this
page is its settings and where it differs.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `libraryRoot` | `PALANTARR_COMICS_LIBRARY_ROOT` | `/media/library/comics` | Where the library's comic folders are, on the shared media volume. |
| `downloadsRoot` | `PALANTARR_COMICS_DOWNLOADS_ROOT` | `/media/downloads/comics` | Where finished comic downloads are looked for, to import into the library root. |
| `recycleDir` | `PALANTARR_COMICS_RECYCLE_DIR` | `/media/recycle/comics` | Where comic files go when they're removed with their title or replaced by an import: while it can't be written to, none is replaced. |
| `remotePathMappings` | `PALANTARR_COMICS_REMOTE_PATH_MAPPINGS` |  | Where a download client reports finished downloads by paths this manager sees elsewhere: the longest remote prefix a path starts with is rewritten to its local one. |
| `seedRatio` | `PALANTARR_COMICS_SEED_RATIO` |  | Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; blank, the client's own. |
| `seedMinutes` | `PALANTARR_COMICS_SEED_MINUTES` |  | Minutes a torrent is seeded before its client may stop it, unless its indexer says; blank, the client's own. |
| `variant` | `PALANTARR_COMICS_VARIANT` |  | A tag this manager's titles carry as a variant, e.g. 4k, so they merge with another manager's copy of the same title. A second manager is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |
| `wholeFiles` | `PALANTARR_COMICS_WHOLE_FILES` | `true` | Read every file to its end when it's first scanned, for its hashes. Off, only its name, its header and an archive's list of files are read: much quicker over a network. |
| `renameTemplate` | `PALANTARR_COMICS_RENAME_TEMPLATE` | `{series}/{title} ({year}).{ext}` | Relative path template for imported files, of {series}, {title}, {volume}, {number}, {year}, {publisher}, {quality}, {ext}; :02 after a number's name pads it to two digits |

## Tags

A comic is tagged `collection` (its series) and `publisher`: the
library filters by them (`collection:Saga`).

## Age ratings

A comic is rated by its `ComicInfo.xml`'s `AgeRating`, for a [limit by
age](../../age-restriction/docs/README.md): the words that schema defines,
and any that name an age (`Mature 17+`). Any other (`Rating Pending`)
leaves it unrated. A scan picks up one that changed.

## Identifying files

A comic file is a `.cbz`, `.cbr`, `.cb7`, `.cbt` or `.pdf`. A library scan
reads each (`palantarr-probe`):

- its `ComicInfo.xml`: series, number, volume, year, and the catalogue id
  its `Web` link names (in a solid RAR or 7z, read when it and the files
  before it are small);
- its name (`Saga v02 #013 (2019).cbz`, `All_Top_Comics_006_(1947).cbz`),
  parsed by `palantarr-titles`;
- the folder its pages are in, inside the archive, then the folders above
  it, below the library root;
- its page count: an archive with no images in it is doubted.

What ComicInfo says comes first; a name that disagrees with it lowers the
confidence, and the identify answer says why. A file already kept is found
again by its bytes when it moves, even to where another comic's was: that
one is then without a file, and its history says so. One changed where it
is (a retag) is still the same comic. A second copy of a comic kept, while
the first is still there, is left alone and listed in the scan's
`skipped`. The rest is as [any
manager's](../../../docs/administering/managers.md#identifying-files). The cases are a
corpus, `tests/identify_corpus.json`.

A comic is searched for by its series and issue, and a release naming both is
its.

## Artwork

An issue's cover is its own, nothing fetched: the page its `ComicInfo.xml`
names its front cover, else its first page by name, streamed from its
archive through Comics' own `/v1/images`: a CBZ's, a CBR's or a CB7's (a
CB7's when its block up to that page is 32 MiB at most, 16 MiB in the desktop
and Android apps). A CBT's or a
PDF's isn't, and its series' cover stands for it. Imported into a series folder, an issue's cover is written as that
folder's `cover` (`cover.jpg` for a JPEG, as comic servers read it) unless a `cover`,
`folder` or `poster` image is there. [Beside the media](../../../docs/administering/storage.md#beside-the-media)

## Importing another manager's comics

As [any manager's library](../../../docs/administering/managers.md#importing-another-managers-library).
Each title's `series`, `volume` and `number` (or `issue_number`) fields name
it, else its title as parsed; a title naming no number is kept as the series'
volume. Its `publisher` tag is kept.
