# Palantarr Games (`palantarr-games`)

The **Games** plugin is a native palantarr media manager for local game libraries. It ships **no ROMs or ROM sources**: you bring your own game files, optional No-Intro / Redump XML `.dat` files, and any metadata, indexer, or download client plugins you choose to install.

What every manager does (searching, blocklisting, importing, identifying,
picking a release, `variant`) is [Media managers](../../../docs/administering/managers.md); this
page is its settings and where it differs.

Its ready-made frontend, **Play**, is the library and search of games alone in
large type, for a handheld or a controller: enable it under **Settings →
Custom frontends**.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `platforms` | `PALANTARR_GAMES_PLATFORMS` |  | Configured gaming platforms, folder names, extensions, and optional data:image/ icons. |
| `libraryRoot` | `PALANTARR_GAMES_LIBRARY_ROOT` | `/media/library/games` | Where the library's game folders are, on the shared media volume. |
| `downloadsRoot` | `PALANTARR_GAMES_DOWNLOADS_ROOT` | `/media/downloads/games` | Where finished game downloads are looked for, to import into the library root. |
| `recycleDir` | `PALANTARR_GAMES_RECYCLE_DIR` | `/media/recycle/games` | Where game files go when they're removed with their title or replaced by an import: while it can't be written to, none is replaced. |
| `remotePathMappings` | `PALANTARR_GAMES_REMOTE_PATH_MAPPINGS` |  | Where a download client reports finished downloads by paths this manager sees elsewhere: the longest remote prefix a path starts with is rewritten to its local one. |
| `seedRatio` | `PALANTARR_GAMES_SEED_RATIO` |  | Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; blank, the client's own. |
| `seedMinutes` | `PALANTARR_GAMES_SEED_MINUTES` |  | Minutes a torrent is seeded before its client may stop it, unless its indexer says; blank, the client's own. |
| `variant` | `PALANTARR_GAMES_VARIANT` |  | A tag this manager's titles carry as a variant, e.g. 4k, so they merge with another manager's copy of the same title. A second manager is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |
| `datDir` | `PALANTARR_GAMES_DAT_DIR` |  | Optional directory containing Logiqx / No-Intro / Redump XML .dat files for hash verification. |
| `wholeFiles` | `PALANTARR_GAMES_WHOLE_FILES` | `true` | Read every file to its end when it's first scanned, for its hashes. Off, only its name, its header and an archive's list of files are read: much quicker over a network. |
| `renameTemplate` | `PALANTARR_GAMES_RENAME_TEMPLATE` | `{platform}/{title} ({year})/{title}.{ext}` | Relative path template for imported files, of {platform}, {title}, {year}, {quality}, {ext}; :02 after a number's name pads it to two digits |

A file's platform is the one a person said (**File types** on the game),
else the one its header says, else its folder's, else its extension's
([Fingerprinter](../../palantarr-fingerprinter/docs/README.md)); without that
plugin, its folder's or its extension's. One that names no platform
configured, or is in the folder of a platform of your own, goes by its folder.
Correcting it moves no file.

A file in a platform's folder that keeps none of its kind (a `.gbc` in `gb`)
is a game of the one platform that does, if just one does; a program (`.exe`)
never is.

A file in no platform's folder is a game of the library only when its header
or a person says which platform's: never by its extension alone. One in
`bios` or `firmware` never is.

Its default platforms, each in the folder of its id:

- Nintendo: `nes`, `fds`, `snes`, `n64`, `gamecube`, `wii`, `wiiu`, `switch`,
  `gb`, `gbc`, `gba`, `nds`, `3ds`, `virtualboy`, `pokemini`
- Sony: `ps1`, `ps2`, `ps3`, `psp`, `psvita`
- Sega: `sg1000`, `mastersystem`, `megadrive`, `segacd`, `sega32x`,
  `gamegear`, `saturn`, `dreamcast`
- Microsoft: `xbox`, `xbox360`
- NEC, SNK, Bandai: `pcengine`, `pcenginecd`, `supergrafx`, `pcfx`, `neogeo`,
  `neogeocd`, `ngp`, `ngpc`, `wonderswan`, `wonderswancolor`
- Atari: `atari2600`, `atari5200`, `atari7800`, `lynx`, `jaguar`, `atarist`
- Other consoles: `3do`, `colecovision`, `intellivision`, `odyssey2`,
  `channelf`, `vectrex`
- Computers: `pc`, `dos`, `amiga`, `amigacd32`, `c64`, `c128`, `vic20`,
  `plus4`, `pet`, `zxspectrum`, `zx81`, `amstradcpc`, `apple2`, `msx`, `msx2`,
  `x68000`
- Arcade: `arcade`, `mame2003`, `naomi`, `atomiswave`, `model2`, `model3`

In `dos`, an archive or a disc image is a game; a game's own folder of
programs isn't listed.

A folder is the platform whose folder or id it is, else whose name
(`Game Boy Color`, `game-boy-color`: `gbc`), else the one usually called
that (`psx`: `ps1`; `genesis`: `megadrive`; `Nintendo - Game Boy`: `gb`).
The usual names work for a configured platform with one of these ids too,
and never take a folder another platform is configured with. The cases are a
corpus, `tests/folder_corpus.json`. An import goes to the platform's own
folder, or to one the library already has by another of its names.

A requested game is on the platform its variant names, else the catalogue's
first, found the same way; else that name as an id.

A game is kept by one id however it comes in (a request, a scan, a
download, an import): its platform's, then its IGDB id, else its title
and year (`gba-igdb-1234`, `gba-star-hopper`). A request answers to the
id it asked by too. Its file is found again by its SHA-1 when it moves,
even to where another game's was: that one is then without a file, and its
history says so. One changed where it is (a patch) is still the same game.

## Brokered integrations

- **Tags** kept from the catalogue: `studio`, `publisher` and `collection`.
- **A release is the game's** by its name with version, store and region tags
  aside, and never one whose file is another platform's, by its extension.
- **Which is taken**: by default the earliest of USA, World and Europe, and
  never a beta, demo, prototype or sample: the quality plugin's to say
  ([Palantarr Quality](../../palantarr-quality/docs/README.md)).
- **A folder** is imported for the largest game in it, with [all its
  files](#a-games-files), each saying its `kind` in the item's `files`.

## A game's files

A game has one file that opens it, and lists the others after it, each with
its `kind`:

- `data`: what a disc's sheet (`.cue`, `.gdi`, `.ccd`, `.toc`, `.mds`, `.m3u`)
  names. The sheet is the game's file, on whatever platform its data is. One
  naming nothing that's there goes with the image of its own name.
- `disc`: the other discs, by a `(Disc 2)`, `[CD2]` or `disc 2` in their names
  or their folders', or a playlist's (`.m3u`), which is then the game's file.
- `update`, `dlc`, `patch`, `manual`: by a tag of its name (`(Update)`,
  `[DLC]`), its extension (`.ips`, `.bps`, `.ups`, `.xdelta`, `.aps`, `.ppf`,
  `.pdf`), a folder named `update` or `dlc`, or a later version
  (`[v65536]`) beside the game's. It goes to the game whose title starts its
  own, else the only game in its folder; with neither, it's listed by itself.
- `copy`: another copy, one a gamelist or a DAT file gives the same title, or of
  the same bytes, and what goes with it. Two regions with nothing giving them one title are two games.

Of several copies, the game's file is the one its quality profile scores
highest ([Palantarr Quality](../../palantarr-quality/docs/README.md): by
default the earliest of USA, World and Europe; a profile's languages and terms
count too); of equals, one that isn't a translation, a hack, a beta or a demo,
then the latest revision, then the first by path. One a person picked stays,
as the release it was grabbed from or with **Copies** on the game.

They're imported, replaced and removed together. A disc of several files keeps
their names, in the folder the template names. An update or add-on downloaded for a
game that's here, or waiting in the downloads folder, goes beside it: one whose
title is more than the game's (`Orbit Racer 2 (Update)`, an add-on's own name)
waits for a person first, and one deleted since isn't imported again. The cases
are corpora, `tests/set_corpus.json` and `tests/adds_corpus.json`.

## How much of a file is read

As [any manager's that reads files](../../../docs/administering/managers.md#how-much-of-a-file-is-read).
A file no game is kept for (another copy, one waiting for a person) isn't
read again either. With `wholeFiles` off, a DAT file names only a ROM inside
an archive, by the CRC the archive keeps for it.

## Identifying files

A library scan matches each file to the DAT files by its CRC-32, SHA-1
and size; a zip, RAR or 7z, by the CRC and size its directory (a RAR's
headers) keeps for each ROM inside (`palantarr-probe`), as DATs list them
unpacked. Unmatched, a file
is titled by its name; when that says nothing (`rom.sfc`, an obfuscated
name), by the first ROM inside it, else by the nearest folder below its
platform's (`snes/Chrono Trigger (USA)/rom.sfc`). A DAT file that can't be
read, or isn't XML, is one of the scan's failures; the others still match.

A scan says which game files it skipped, once for each folder of the library
and with how many: those in a folder that's no platform's, those without
one of their platform's extensions, and those in no folder. Other files, and
`bios` and `firmware` folders, aren't mentioned.

Games answers `identify` for files of its platforms' extensions (the
[Inbox](../../inbox/docs/README.md) asks it about those), reading each
file as the scan does:

- a DAT entry matching its SHA-1, its CRC-32 and size, or a ROM's inside
  it names it: the evidence says which DAT and which hash;
- else a kept game's file with the same SHA-1;
- else its name (a `(2019)` tag gives the year), the ROM inside it, or
  the nearest folder above that isn't a platform's.

A platform's own extension (`.sfc`, `.gba`) agrees, as does a platform's
folder above it. One other media share (`.zip`, `.7z`, `.iso`, `.bin`,
`.cue`) says a game's only by a ROM inside it: an archive holding none is
no game's, and a disc image is doubted. A Mega Drive ROM's `.md` is a
game's in its platform's folder, or in the downloads by its header, which a
text file hasn't. A kept game with its SHA-1, or its
title on its platform, gives its title, year and ids. A scan's new file
[waits for a person](../../../docs/administering/managers.md#what-it-isnt-sure-of)
when it isn't sure of it; picked, it's filed on the platform whose folder it
was in. The cases are a corpus, `tests/identify_corpus.json`.

A finished download with no game of its own is the game a person picked,
else the one it's identified as surely (60 or more), else the one its
release's or file's name says; on the platform its folder, extension or
ROM inside says (a new game, on the first of several keeping its
extension). It's the game kept with its SHA-1, ids, or title on that
platform, else a new one.

## Artwork

Games keep EmulationStation's layout: a
system folder (the platform's) holds its ROMs, its `gamelist.xml`, and
their media in `images/`, `videos/` and `manuals/`. A scan reads a ROM's
gamelist entry: its `name` when no DAT names it, its `releasedate` for a
year not known, and its `thumbnail` (box art), else `image`, as its cover; without one,
`images/<rom>-thumb` or `images/<rom>-image` beside it. The cover streams
from there through Games' own `/v1/images`. An import adds the game to its
system's `gamelist.xml` (its path, name, overview, year, genres and art
there), creating it if need be; an entry already there, the import's or
anyone's, is left as it is. Its box art is fetched, where there's none, as
`images/<rom>-thumb`, from the `artwork` providers by its ids and its
release's (an admin approves Games' need of `artwork`). [Beside the media](../../../docs/administering/storage.md#beside-the-media)

## Importing another manager's games

As [any manager's library](../../../docs/administering/managers.md#importing-another-managers-library).
Each game keeps its platform: its `platform` field, else the first it was
`released_on`.
