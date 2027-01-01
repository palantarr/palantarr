# Palantarr NFO

Writes canonical Kodi-style `.nfo` XML metadata files and artwork sidecars (`poster.*`, `fanart.*`, `logo.*`, `thumb.*`) next to media items on your shared media volume using atomic staged writes (`palantarr-file-ops`).

## What it provides

- **`sidecar.write` capability** (a `SidecarWriteRequest`): a title's sidecars in one call. Given a title, an XML-escaped `.nfo` (`movie`, `tvshow`, `episode`, `album`, `book`, `generic`) with `<uniqueid>` tags (`imdb`, `tmdb`, `tvdb`); for each `artwork` entry, the image from its `http://`/`https://` URL, its `Content-Type` checked (`jpeg`, `png`, `webp`, `svg+xml`) and held to `maxArtworkBytes`, named by role (`cover`/`poster` -> `poster.*`, `backdrop`/`fanart` -> `fanart.*`, `logo` -> `logo.*`, `thumbnail` -> `thumb.*`). Every file is written atomically inside `mediaRoot`; the answer lists them.
- **On import**: when any plugin announces a title available (`media.available` with its folder, relative to `mediaRoot`), writes its `.nfo` and the artwork it names, and an `.nfo` beside each of its files with a title of its own (an episode). Installing it is the switch.
- **Doctor check (`storage`)**: verifies that `mediaRoot` exists and is writable.

Hosted in the server as Wasm, it writes only in the `mediaRoot` an admin set
([In-process plugins](../../../docs/administering/storage.md#in-process-plugins)),
and an image it's given fails, the `.nfo` written: it has no setting that opens
an image's host to it.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `mediaRoot` | `PALANTARR_NFO_MEDIA_ROOT` | `/media/library` | Root directory on the shared media volume inside which sidecars may be written. |
| `overwrite` | `PALANTARR_NFO_OVERWRITE` | `false` | Allow replacing existing .nfo or artwork files by default. |
| `maxArtworkBytes` | `PALANTARR_NFO_MAX_ARTWORK_BYTES` | `10485760` | Maximum allowed size in bytes for downloaded sidecar artwork. |
