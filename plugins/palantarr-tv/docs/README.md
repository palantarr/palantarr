# Palantarr TV (`palantarr-tv`)

The **TV** plugin is a native palantarr media manager for local series
libraries: series, their seasons and episodes, each on hand or not.
What every manager does (searching, blocklisting, importing, identifying,
picking a release, `variant`) is [Media managers](../../../docs/administering/managers.md); this
page is its settings and where it differs.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `libraryRoot` | `PALANTARR_TV_LIBRARY_ROOT` | `/media/library/tv` | Where the library's episode folders are, on the shared media volume. |
| `downloadsRoot` | `PALANTARR_TV_DOWNLOADS_ROOT` | `/media/downloads/tv` | Where finished episode downloads are looked for, to import into the library root. |
| `recycleDir` | `PALANTARR_TV_RECYCLE_DIR` | `/media/recycle/tv` | Where episode files go when they're removed with their title or replaced by an import: while it can't be written to, none is replaced. |
| `remotePathMappings` | `PALANTARR_TV_REMOTE_PATH_MAPPINGS` |  | Where a download client reports finished downloads by paths this manager sees elsewhere: the longest remote prefix a path starts with is rewritten to its local one. |
| `seedRatio` | `PALANTARR_TV_SEED_RATIO` |  | Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; blank, the client's own. |
| `seedMinutes` | `PALANTARR_TV_SEED_MINUTES` |  | Minutes a torrent is seeded before its client may stop it, unless its indexer says; blank, the client's own. |
| `variant` | `PALANTARR_TV_VARIANT` |  | A tag this manager's titles carry as a variant, e.g. 4k, so they merge with another manager's copy of the same title. A second manager is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |
| `renameTemplate` | `PALANTARR_TV_RENAME_TEMPLATE` | `{series} ({year})/Season {season:02}/{series} - S{season:02}E{episode:02} - {episode_title}.{ext}` | Relative path template for imported files, of {series}, {title}, {year}, {season}, {episode}, {episode_title}, {quality}, {ext}; :02 after a number's name pads it to two digits |
| `renameAssist` | `PALANTARR_TV_RENAME_ASSIST` | `false` | Files the parser can't place are asked of the assistant; its answers wait for a person in the Inbox |
| `renameAssistConfidence` | `PALANTARR_TV_RENAME_ASSIST_CONFIDENCE` | `0.8` | From 0 to 1; answers below it aren't put to a person |

## Episode Parsing & Folder IDs

During library scans and download imports, `palantarr-tv` parses names with `palantarr-titles` (`crates/titles`, where its corpus is), supporting:

- Standard numbering: `S01E02`, `s1e2`, `S01.E02`, `1x02`
- Multi-episode files: `S01E01-E02`, `S01E01-02`, `S01E01E02`, `1x01-02`
- Daily shows: `YYYY-MM-DD`, `YYYY.MM.DD`, `YYYY_MM_DD`
- Season packs: `S01`, `Season 01`, `Complete Season 1`, `S01-S03`
- Absolute numbers, as fansubs name them: `[Group] Title - 13 [1080p]`, `Title S2 - 04` (that season's)
- Versions: `S01E05v2`, `- 13v2`, read as the group's repack
- Parts with no year in the name: `Title.Part.3` (a year makes it a film's)
- Quality, source, and codec tags: `2160p`/`4K`, `1080p`, `720p`, `480p`, `Remux`, `BluRay`, `WEB-DL`, `WEBRip`, `HDTV`, `HEVC`/`x265`, `x264`, `AV1`, `PROPER`/`REPACK`
- Folder external ID tags: `{tvdb-12345}`, `{tmdb-67890}`, `{imdb-tt1234567}` (also `[tvdb-...]` / `(tvdbid-...)`)

## Extras

A series' extras are listed with its files, by kind, and play from its page:
they're no episodes. They're known as [Movies'](../../palantarr-movies/docs/README.md#extras)
are, in the series' folder or a season's. Specials (`Season 00`, `Specials`,
`S00E01`) are episodes. An episode an earlier scan kept with an extra as its
file is missing, unless a person picked that file or it was imported, and
isn't searched for until it's asked for.

## Identifying files

TV offers `identify` for series: given names (and the type a file's
history says, catalogue ids), it answers the series and the parts each
is (`s1e2`, a season pack's `s1`), otherwise as [any
manager](../../../docs/administering/managers.md#identifying-files) does. A name that's a number
alone (`02.mkv`, `E02`, `02 - Its Title.mkv`) is that episode of its
season's folder (`Season 1`, `S01`, `Specials` for season 0), of the
series the nearest folder above names (`Pioneer One/Season 1/02.mkv`); a
series folder naming the same series agrees and lends its year and ids.
An episode numbered with no season (`Ep.1`, `Episode 12`, `E05`) and no
season's folder is placed in the library's series by the one episode
whose title its name or its file's own title (an MP4's or Matroska
file's) names, and by its number through the series: as the catalogue
numbers its episodes where it does (their `absolute` numbers), else
counted through its seasons, specials aside (in a series of one season,
its own); a title and a
number that disagree are reported, the title placing it. Unplaced, it's
the series alone.
The series' `tvshow.nfo` (in its folder, or the season folder's parent)
lends its ids when it names the series, as [Movies'](../../palantarr-movies/docs/README.md#identifying-files)
does, and so does what an episode's headers say; its own `.nfo` isn't read. A
library scan identifies a series
it doesn't have yet by an episode of it. One it isn't sure of waits for a
person; picked, it's kept as picked and the episode imported into it.
`tests/identify_corpus.json` holds the cases.

## Files the Parser Can't Place

With `renameAssist` on and the assistant installed, an imported download's
files that the parser can't place are asked of it: the series, its known
seasons, and the filenames, fenced as data. It answers with a season,
episodes and a confidence for each file it was asked about; anything else
is ignored.

- An answer at or above `renameAssistConfidence` waits in the Inbox
  (`download.review`): the series at that season and episodes, how sure the
  assistant is, and its reason. Nothing moves until a person picks it; the
  pick comes back as a `download.import` and the file is filed there.
- Every file asked about is recorded, so none is asked twice. A picked file
  is placed the same way on later imports.
- With no Inbox installed, a confident answer is recorded and the file stays
  where it is.
- If the assistant can't be reached, nothing is recorded, and the files are
  asked about on the next import.

Files left in the download are named in the series' History, and keep the
download on its client.

The series must already be known: from the download's folder name, or the
item the download was for. A disc's folder (`BDMV`, `VIDEO_TS`) is brought
whole, as the episode the folder it's in is named for, on the same terms as
[a film's](../../palantarr-movies/docs/README.md).

## Brokered integrations

TV searches and grabs by season, else as [any
manager](../../../docs/administering/managers.md#searching):

- **Tags** kept from the catalogue: `cast`, `author` and `studio`.
- **What's wanted**: requesting a series, or some of its seasons, marks them
  monitored. An episode is wanted once it has aired (a daily show's by its
  date too).
- **Grabbing**: a release is scored with the wanted episodes it brings. A
  search grabs the best, then the best of the rest for the episodes it left
  wanted, until none brings one.
- **Below the cutoff** is an episode's: it's searched for again, for a
  release the profile takes over that file only.
- **Numbered through the series**: a release with no season (`Title - 13`)
  is the episode the catalogue numbers so, else the one at that place among
  its seasons' episodes, specials aside. When a season's search takes
  nothing, the series' title alone is searched for too (once a search), for
  such releases, and only then its other names.
- **After a failed download**, the series' monitored seasons are searched
  again; after a problem report, the season it names, else the series.
- **Its files**: a series' item lists each episode file once, with the
  episodes it holds (`parts`).
- **Details files**: an imported series gets its `tvshow.nfo`, and each
  episode its own `.nfo`.

## Artwork

A series' cover is the poster in its folder (`poster`, `folder`, `cover`
or `show`, `.jpg`, `.jpeg`, `.png`, `.webp` or `.gif`), streamed through
TV's own `/v1/images`, read by a scan and an import. An import fetches
the poster and fanart the `artwork` providers have for it, by its ids,
into its folder as `poster` and `fanart` (an admin approves TV's need of
`artwork`), never over one there. A series only scanned is asked for a poster after
the scan. A series without one has no image, and
the core's artwork providers fill it in. A season's image is its
`seasonNN-poster` in the series folder (`season-specials-poster`), else
`poster`, `folder` or `cover` in its own folder; an episode's is its
`<file>-thumb`. They're read, not fetched.
[Beside the media](../../../docs/administering/storage.md#beside-the-media)

## Picking a release

As [any manager's](../../../docs/administering/managers.md#picking-a-release), but
**Releases** searches for a season, or one of its episodes:
`GET releases?id=&season=` (`&episode=` for one). **Monitor** has the
scheduled search look for the series' monitored seasons, and a scanned series
is monitored. [Another manager's](../../../docs/administering/managers.md#importing-another-managers-library)
series are imported with their seasons and episodes.
