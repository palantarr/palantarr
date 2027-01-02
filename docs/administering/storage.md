# Shared media storage

Part of the [documentation](../README.md).

When download clients and media plugins import files, **hardlinks** and
**atomic moves** only work if the source and destination live on the **same
filesystem and mount point**. Mounting separate `/downloads` and `/library`
volumes forces a slow full-file copy and doubles disk usage while torrents
continue seeding.

## Recommended `/media` layout

Mount a single shared volume at `/media` in every downloader and media plugin,
with subdirectories underneath it:

```text
/media
├── downloads/          # active and completed downloads (torrents, usenet, http)
├── library/            # organized media libraries (movies, series, books, comics, music)
└── recycle/            # optional soft-delete / recycle bin on the same filesystem
```

Because `/media/downloads`, `/media/library`, and `/media/recycle` all sit
under one mount:

- Importing a completed download into `/media/library` can create an instant
  hardlink (zero extra disk space) or an atomic rename.
- Moving removed and replaced files to `/media/recycle` is instant and recoverable.

`/media/library` is the media root: each manager's `libraryRoot` is a
folder of it, and a title it imports is announced by its path from there
(`movies/<title>/...`). NFO's `mediaRoot` and a media server's `mediaRoot`
are that folder, as each sees it.

A manager makes its `libraryRoot` when it isn't there yet. One it can't make,
or that isn't a folder, fails its scan and its storage check in the Doctor,
with why; nothing is imported or taken as deleted meanwhile.

## Download categories

A manager hands each download to its client under a category, its folder's
name (`movies`, `tv`, `comics`, `games`), and imports from that folder of
`/media/downloads` (its `downloadsRoot`). palantarr's own downloaders save a
download in its category's folder under their `downloadDir`
(`/media/downloads`); give another client's categories the same folders.

## Docker Compose

Add the `compose.media.yaml` overlay to a [Compose setup](docker.md) (no
edits to `compose.yaml` required):

```sh
PALANTARR_MEDIA_DIR=/srv/media \
  docker compose -f compose.yaml -f compose.media.yaml up -d
```

`compose.media.yaml` mounts `${PALANTARR_MEDIA_DIR:-./media}` at `/media` in
every plugin that works on files there (its manifest says `media_volume`).
Point your upstream downloaders and media tools at the same host directory
mounted at `/media`.

Those containers run as group `PALANTARR_MEDIA_GID` (default `65532`, the
image's): set it to the other apps' group so each reads what the other
writes. The user stays the image's (`65532`), which owns the server's volumes
and each plugin's token.

## Kubernetes (Helm)

Create a single PersistentVolumeClaim (`ReadWriteMany` for multi-node clusters,
or `ReadWriteOnce` on a single-node cluster) and enable `mediaStorage` on each
`palantarr-plugin` release that works on media files (its `values.yaml` says
so):

```sh
helm upgrade --install palantarr-plugin-palantarr-movies \
  oci://ghcr.io/palantarr/charts/palantarr-plugin -n palantarr \
  -f plugins/palantarr-movies/values.yaml \
  --set serverUrl=http://palantarr-server:8081 \
  --set pluginToken.existingSecret=palantarr-plugin-tokens --set pluginToken.key=palantarr-movies \
  --set mediaStorage.enabled=true \
  --set mediaStorage.existingClaim=palantarr-media
```

Available values on `deploy/helm/palantarr-plugin`:

| Value | Default | Purpose |
|---|---|---|
| `mediaStorage.enabled` | `false` | Mount the shared media PVC into the plugin pod. |
| `mediaStorage.existingClaim` | `""` | Name of the existing PersistentVolumeClaim (required when `enabled: true`). |
| `mediaStorage.mountPath` | `/media` | Mount path inside the container (keep identical across all plugins). |
| `mediaStorage.readOnly` | `false` | Mount read-only (recommended for media-server and reader plugins). |
| `mediaStorage.runAsUser` | *(the image's)* | The user the plugin writes as: the other apps' on the volume. |
| `mediaStorage.runAsGroup` | *(the image's)* | The group the plugin writes as: the other apps' on the volume. |
| `runs.programs.existingClaim` | `""` | A claim the plugin's programs are on, at `runs.programs.mountPath` (`/programs`). |
| `runs.saves.existingClaim` | `""` | A claim for what they save, at `runs.saves.mountPath` (`/saves`). |

With a claim it may write to, the chart sets
`fsGroup` to `runAsGroup` (unset: `65532`, the image's non-root user) so the
plugin can write to the volume.

## A library on another machine

A library may be a folder on a share (SMB, NFS): the system mounts it, and
palantarr uses it as any other folder, in place, with no copy of its own.
Give the share's login to the mount, never to palantarr.

On Compose, a volume of the share, mounted in the plugin over its library's
folder, in an override file:

```yaml
services:
  plugin-palantarr-games:
    volumes:
      - games-share:/media/library/games
volumes:
  games-share:
    driver: local
    driver_opts:
      type: cifs
      device: //nas.example.com/games
      o: addr=nas.example.com,username=${SHARE_USER},password=${SHARE_PASSWORD},vers=3.1.1,nolease,nocase,uid=65532,gid=${PALANTARR_MEDIA_GID:-65532}
```

An SMB share needs both of these to hold hardlinks, as of a download still
seeding:

- `nolease`: without it, Linux may refuse to open one of a file's names while
  another is open.
- `nocase`, where the server ignores case, as most do: without it, Linux may
  stop telling that two names are one file, and importing it again puts a
  second copy in the recycle folder.

On Kubernetes, a claim of the share (by its CSI driver, or an `nfs` volume),
named in `mediaStorage.more`; an SMB one with these in its
`mountOptions`:

```yaml
mediaStorage:
  enabled: true
  existingClaim: palantarr-media
  more:
    - { existingClaim: games-share, mountPath: /media/library/games }
```

A share that anyone may read is signed in to as its guest account, by name:
`username=guest` with an empty password. The mount option `guest` signs in as
nobody, which Windows refuses. The SMB CSI driver takes both from a Secret, its
`nodeStageSecretRef`, not from `mountOptions`.

- Every plugin that reads the library's files needs it at the same path:
  Fingerprinter, NFO, a subtitle plugin.
- `readOnly: true` for a library palantarr is only to list and open: an import
  into it, a removal and art beside a title need it writable.
- An import from another disk is a copy, not a hardlink, and a file is
  recycled by a copy unless `recycleDir` is on the share.
- While the share is away, nothing of it is taken as deleted.
- A first scan of large files may read for hours: Games'
  and Comics' [`wholeFiles`](managers.md#how-much-of-a-file-is-read)
  off reads only names and headers.

A share that stops answering, neither working nor failing, holds up nothing
else: a scan ends and says the folder isn't answering, what's kept stays as it
is, and the next scan goes on. The Doctor's storage check fails meanwhile.

## In-process plugins

A plugin hosted in the server as Wasm runs in the server's container, so the
volume is mounted there: `compose.media.yaml` does, and the `palantarr` chart
does with `global.pluginMode: in-process` and `plugins.media.existingClaim`.
The server's pod then runs as `plugins.media.runAsUser` and `runAsGroup`, with
`fsGroup` following `runAsGroup`; on Compose, as `PALANTARR_MEDIA_GID`.
Such a plugin opens only the folders an admin set in its settings (a manager's
`libraryRoot`, `downloadsRoot` and `recycleDir`, NFO's and Fingerprinter's
`mediaRoot`, HTTP
download's `downloadDir`), never its defaults: set them in its Settings. A call to it ends at its
[deadline](security.md#signing--supply-chain-verification), so its imports are
hardlinks or renames; a copy across filesystems that takes longer fails.

## Remote path mappings

A download client that sees the files elsewhere (`/downloads` in its own
container, `D:\Downloads` on another host) reports finished downloads by its
own paths. A manager's `remotePathMappings` rewrites them: each entry is a
client (its plugin id), its `remote` prefix and the manager's `local` one. The
longest prefix that fits is used, `\` and `/` alike; a path none fits is used
as it is. The client is the plugin that sent the event, not one its payload
names, and a path with a `..` in it fits no prefix. A manager hosted
in-process opens only the folders it's given, so its `local` is under its
`downloadsRoot`.

A manager imports a finished download only from inside its `downloadsRoot` or
a mapping's `local` folder (no `..`, no link leading out), by its name or
by the folder's resolved one (its links followed, as a downloader may
report it); a file handed to
it by an approved plugin (the Inbox's, a manual import) is taken where it
is. A path elsewhere, or a mapped path that isn't there, can't be imported
([A download that can't be imported](#a-download-that-cant-be-imported)),
and a `local` folder that isn't there fails its storage check in **Doctor**. A symlink in a download or a library is never followed:
it isn't listed as a file or a folder, and isn't imported, so what it points
at isn't copied in.

## A download whose source is away

A download that fails because its source doesn't answer, or fails for the
moment, says nothing against its release. The release is left alone for a
while (five minutes, doubled each time it happens, a day at most) and the
title is searched for again at once, for another, and when that while is up.
Its history says until when. Any other failure blocklists the release for
good.

## A download that can't be imported

A finished download whose files are outside the manager's folders, aren't
there, or hold no file it imports leaves its title waiting on nothing. The
title it was for, while it's still fetching it, has the release blocklisted
("finished, but not imported", with why, in its history: Activity's
*Failed*) and is searched for again, as a failed download's is; the files are
left where they are, for a manual import (the Inbox's) if they're wanted. A
finished download no title is fetching is only recorded there.

The manager's scan settles what its clients' queues say, for a download whose
end it never heard: one finished is handled as its `download.completed`
would be, and a release no client has any more, a while after its grab, is
let go (in its history, not blocklisted): the title is wanted again when
nothing else is being fetched for it. Not while a client can't be asked.

## Seed goals

A torrent a manager (or Wanted) grabs is handed to its client with a seed goal:
a share ratio, minutes seeding, or both. The goal is the release's indexer's
when it gives one (Torznab's `minimumratio` and `minimumseedtime`), whole;
else the manager's `seedRatio` and `seedMinutes`; else none, and the client's
own limits apply. A client that seeds sets it as that torrent's limits (each
client's page says how); what happens when one is reached is the client's own
setting. Imports are hardlinks, so a torrent keeps seeding from the download
folder until then, and is removed once it's done
([After an import](#after-an-import)).

## After an import

An import links a finished download into the library (a copy across
filesystems), so the download keeps a second name in the downloads folder.
Once all it brought is in the library (none of it waiting for a person), its
manager asks its client to remove it (`download.remove`), files and all; the
library's link stays. A download its client says is seeding is kept until the
client says it's done, which the manager's scan checks; one the client has
dropped itself is forgotten. Whether a download seeds is its client's to say,
never guessed from its protocol (each client's page says how it tells). A
download already in the library is removed keeping its files. A removal that
fails is said in the title's history and tried again at the next scan.

Only a download the manager heard finish (`download.completed`) is removed:
a file its scan finds in the downloads folder, or one imported by hand
(`download.import`), is left where it is.

## Replacing a file

An import whose place in the library has another file (an upgrade that keeps
its name) puts that file in the manager's `recycleDir` first, by a link, or by
a whole copy across filesystems, and only then replaces it, in one rename. Its
history says where the old file went. When the old file can't be put there
(`recycleDir` isn't set, can't be written to, is full, or is the library
itself), nothing is replaced: the title's history says why, and importing the
download again, once that's put right, replaces it. A subtitle beside a film
is replaced the same way.

A file another title of the manager's has (or another episode, in a file of
several) isn't replaced: the history says whose it is, and either
`renameTemplate` names the two apart or that file is removed first. A download
in its place already, imported again, changes nothing.

While `renameTemplate` names a placeholder there isn't (`{titel}`), nothing
is imported: the Doctor's **Settings known**, the scan and the title's history
say which, and those there are.

A scan of the downloads folder imports the best file there for a title that
isn't here yet, and replaces one that is only when it's below its quality
profile's cutoff and the profile takes the other as better, going by what
each file is read to be. TV decides by episode, of a pack too. What it leaves
is in the scan job's skipped, with why; it replaces nothing while no quality
plugin answers. Comics and games by default have no cutoff, so a scan never
replaces one. A person's import, and a download a client reports finished, go
in whatever they replace. A file a person picked for its title stays: a scan
leaves it, whatever waits in the downloads folder, until another import
replaces it.

Nothing empties `recycleDir`.

## A file deleted by hand

A library scan marks a title whose file is gone **Missing**, and its history
says where the file was. It isn't searched for, or imported from the downloads
folder, until someone asks for it again (**Request**, or a search from its
page). Put back where it was, it's the title's again at the next scan. TV
does so by episode. A library folder with nothing in it at all is taken for a
disk that isn't there: nothing is marked, and the scan job says so.

## A file that can't be whole

A library scan reads the start and end of each new or changed file, never all
of it, and marks a title **Broken file** when one can't be whole by its own
structure:

| Mark | What it means | Read from |
| --- | --- | --- |
| **Not finished** | whatever wrote it stopped before the end | `.chd`, 7z |
| **Cut short** | it says it's longer than it is | `.chd`, 7z, Matroska, MP4 |
| **No index** | the list of what's in it isn't there | zip (CBZ and EPUB too), 7z, MP4 |

The library filters by it, the scan job counts and lists them, and the Doctor
says how many there are. **File types** on a title's page says which file, and
why. A file with no mark isn't promised to be whole: only what's certain is
said.

Nothing is deleted, moved or fetched again for it, and the title stays as it
was. Put a whole file in its place, or grab another release from **Releases**;
the next scan drops the mark.

## Whose a download is

When several titles have a download's name, it goes to the one it was grabbed
for, else the one whose ids or year it says, else the only one still to come.
Failing that it waits in the Inbox for a person to pick; with no Inbox, it's
left where it is and the scan job says why.

## Beside the media

A native manager keeps a title's art with its files, so media servers and
palantarr read one copy, and streams it from there; it keeps no other copy
and links nothing elsewhere. A cover the format carries is the cover (a
comic's first page or `ComicInfo.xml`'s front cover). Otherwise each media
type's usual names:

| Manager | Read | Written |
| --- | --- | --- |
| Movies | `<file>-poster`, then the film folder's `poster`, `folder`, `cover` | the poster a release came with, as `poster`; else the catalogue's poster and fanart, as `poster` and `fanart` (`<file>-poster`, `<file>-fanart` for a film loose in the library) |
| TV | the series folder's `poster`, `folder`, `cover`, `show`; a season's `seasonNN-poster` there (`season-specials-poster`), else `poster`, `folder`, `cover` in its own folder (`Season NN`); an episode's `<file>-thumb` | the catalogue's poster and fanart, as the series folder's `poster` and `fanart` |
| Videos | `<file>-poster`, `<file>-thumb`, `<file>` | the picture beside its download, as `<file>-poster`; else the artwork sources' cover and backdrop, as `<file>-poster` and `<file>-fanart` |
| Comics | the issue's own cover, then the series folder's `cover`, `folder`, `poster` | the first issue's cover, as the series folder's `cover` |
| Games | the system folder's `gamelist.xml`, `images/<rom>-thumb`, `images/<rom>-image` | its box art, as `images/<rom>-thumb`; its entry in its system's `gamelist.xml` |

Images are `.jpg`, `.jpeg`, `.png`, `.webp`, `.gif` or `.bmp` (one written takes
its type's), names matched whatever their case. Nothing is written over a file already there: one of
anyone's is kept, and a gamelist's entries are left as they are. Each is
written staged beside its place and renamed into it. What's fetched is
fetched once, on import, from the `artwork` providers in their order
(the manager's need of `artwork` approved), by the title's ids (a
video's, those its lookup gave), and for a film or a game those its
release named (an indexer's own art); a role
no provider has art for stays without, and the core's providers fill in
a title with no art beside it. A season's or an episode's image isn't
fetched: the providers answer for a title only.

A title that was only scanned, a film, a series or a video, is asked for a
cover after the scan, whether or not it has any ids. Where nobody made one
for it, a provider that can play its file takes one from it: the picture its
disc carries, or a frame. Not while a provider that may have had one made for
it has failed, unless that goes on: one that failed is asked a few times. What
was found is remembered with the file: with none, or the one found deleted,
it's asked for again only when the file or its title's ids change, or another
provider is there.

A cover taken from the file gives way to one made for the title: it's looked
for again on those terms, after a scan and on import, and takes the other's
place. So does a picture you put beside it, once scanned. One you put there or
changed, by any byte, is yours and is left. A folder that can't be written in
is said in the title's history (a video's, in its scan's outcome).

## Verifying same-filesystem visibility

Confirm that `/media/downloads` and `/media/library` share the same filesystem
device ID (`%d`) inside your containers or pods:

```sh
stat -c '%d %n' /media/downloads /media/library
```

If both lines print the same device number, hardlinks and atomic moves will
work without copying data.
