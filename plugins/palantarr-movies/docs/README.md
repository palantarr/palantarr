# Palantarr Movies (`palantarr-movies`)

The **Movies** plugin is a native palantarr media manager for local film
libraries. What every manager does (searching, blocklisting, importing, identifying,
picking a release, `variant`) is [Media managers](../../../docs/administering/managers.md); this
page is its settings and where it differs.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `libraryRoot` | `PALANTARR_MOVIES_LIBRARY_ROOT` | `/media/library/movies` | Where the library's movie folders are, on the shared media volume. |
| `downloadsRoot` | `PALANTARR_MOVIES_DOWNLOADS_ROOT` | `/media/downloads/movies` | Where finished movie downloads are looked for, to import into the library root. |
| `recycleDir` | `PALANTARR_MOVIES_RECYCLE_DIR` | `/media/recycle/movies` | Where movie files go when they're removed with their title or replaced by an import: while it can't be written to, none is replaced. |
| `remotePathMappings` | `PALANTARR_MOVIES_REMOTE_PATH_MAPPINGS` |  | Where a download client reports finished downloads by paths this manager sees elsewhere: the longest remote prefix a path starts with is rewritten to its local one. |
| `seedRatio` | `PALANTARR_MOVIES_SEED_RATIO` |  | Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; blank, the client's own. |
| `seedMinutes` | `PALANTARR_MOVIES_SEED_MINUTES` |  | Minutes a torrent is seeded before its client may stop it, unless its indexer says; blank, the client's own. |
| `variant` | `PALANTARR_MOVIES_VARIANT` |  | A tag this manager's titles carry as a variant, e.g. 4k, so they merge with another manager's copy of the same title. A second manager is a second copy of the plugin, under its own PALANTARR_PLUGIN_ID |
| `renameTemplate` | `PALANTARR_MOVIES_RENAME_TEMPLATE` | `{title} ({year})/{title} ({year}) [{quality}].{ext}` | Relative path template for imported files, of {title}, {year}, {quality}, {resolution}, {edition}, {ext}; :02 after a number's name pads it to two digits |

## Brokered integrations

- **Tags** kept from the catalogue: `director`, `cast`, `author`, `studio`
  and `collection`.
- **Discs**: a finished download that's a disc is brought as one, its `BDMV`
  or `VIDEO_TS` folder whole, with the disc's own folders beside it
  (`CERTIFICATE`, `AACS`, `AUDIO_TS` and the like), in a folder named as a
  file would be. What of a disc can't be played (its video encrypted, damaged
  or cut short) the history says, by its files' names, of a folder and an
  image. The video itself tells, not the folders beside it: a readable copy
  that kept its `AACS` folder plays. One without its
  index (`index.bdmv`, `VIDEO_TS.IFO`) isn't kept, and the scan names it. Of a
  folder's videos the largest is the film, extras and samples aside.

## Extras

A film's extras are listed with its files, by kind, and play from its page:
they're no films of their own, and aren't identified. A scan knows them by
name, below or in the folder of a film that's there:

- a folder in the film's own called `Trailers`, `Featurettes`, `Behind the
  Scenes`, `Deleted Scenes`, `Interviews`, `Scenes`, `Shorts`, `Sample`,
  `Extras`, `Bonus` or `Other`;
- a file named with `-trailer`, `-featurette`, `-behindthescenes`,
  `-deleted`, `-interview`, `-scene`, `-short`, `-sample` or `-other` at its
  end, beside the film.

A film called one of those is a film, and so is a video alone in its folder.
What an earlier scan kept as a film of its own goes, unless it's monitored,
was asked for, tagged or filed by a person; its file stays. One a scan left
in the Inbox goes from there too, unless a person acted on it. An import takes
the film alone. Extras are recycled with their film's file when it's removed.

## Artwork

A film's cover is its poster beside it, streamed through Movies' own
`/v1/images`: its own `<file>-poster`, else (in a folder of its own) its
folder's `poster`, `folder` or `cover` (`.jpg`, `.jpeg`, `.png`, `.webp`,
`.gif`). A scan reads it; an import brings the poster a release came with
beside the film, as `poster` (`<file>-poster` loose in the library), then
fetches the poster and fanart the `artwork` providers have for it, by its
ids and its release's, as `poster` and `fanart` (an admin approves Movies' need of
`artwork`): never over one already there. A film only scanned is asked for a poster after
the scan, which may be a frame of it. A film without one has no
image, and the core's artwork providers fill it in. [Beside the media](../../../docs/administering/storage.md#beside-the-media)

## Subtitles

A film's `subtitle` field lists the languages of the subtitle tracks in
its file, from its headers. Sidecars named after it (`Film (2001).en.srt`,
`.en.forced.srt`, `.eng.sdh.srt`; `.srt`, `.vtt`, `.ass`, `.ssa`, `.sub`,
`.idx`, `.sup`) are among its files and assets, in the language their name
says, so the player offers the `.srt` and `.vtt` ones. An import brings a
download's beside the film, named after it; an upgrade recycles the
replaced file's, and a removal the film's.

## Identifying files

As [any manager](../../../docs/administering/managers.md#identifying-files), asked
about video files. Of its own:

- An episode isn't a film: a season's folder above a file makes it one. A
  file grabbed as a film whose name reads as an episode is answered with
  that disagreement, and low confidence.
- A name that says nothing is one like `movie.mkv`, `disc1` or an obfuscated
  release's: `Nosferatu (1922)/disc1/movie.mkv` is *Nosferatu*. Folders named
  as a library's (`Films`, `complete`) name nothing either.
- Ids its `.nfo` names (`<name>.nfo` beside it, or the folder's `movie.nfo`)
  count when it names the same title, or ids the file already has; only its
  own elements count, not an actor's or a collection's. One naming another
  film, by title or id, is said to disagree.
- Its running time, read from its headers (`palantarr-probe`: Matroska, MP4,
  AVI, MPEG transport and program streams; another container is logged,
  unread), agrees with the catalogue's within a tenth, or five minutes.
- A title the file gives itself counts when it names the film; one that
  doesn't, often a release group's, says nothing.
- The languages its name tags (`German.DL`, `MULTi`) are held to its audio's:
  all heard, the name is the file's own; one not, it may be another's.

`tests/identify_corpus.json` holds the cases (the SDK's `IdentifyCase`).

## Testing the parser

Names are parsed by `palantarr-titles` (`crates/titles`), as TV's are:
`tests/film_corpus.json` holds labelled release names, and
`tests/properties.rs` generated ones. `fuzz/run.sh film [seconds]`
fuzzes the parser with `cargo-fuzz`, which needs nightly: it runs in a
throwaway `rustlang/rust:nightly` container, starting from the corpus's
inputs, and leaves any crash in `fuzz/artifacts`.
