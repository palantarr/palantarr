# Dolphin integration

Plays a GameCube or Wii game with [Dolphin](https://dolphin-emu.org/), as a
[session](../../../docs/developing/plugins/sessions.md): the game runs here,
and the browser is sent its picture and sound.

It opens a title tagged `platform:gamecube` or `platform:wii`, whichever
plugin's it is, from a disc's image (`.iso`, `.gcm`, `.rvz`, `.wbfs`, `.ciso`,
`.gcz`, `.wia`, `.tgc`, `.nfs`), a program (`.dol`, `.elf`) or a channel
(`.wad`).

That tag is its own plugin's to give. [palantarr's games](../../palantarr-games/docs/README.md)
have it from the [Fingerprinter](../../palantarr-fingerprinter/docs/README.md):
without that running, `file.tags` approved for Games and a scan since, a game
has no **Launch**.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `mediaRoot` | `PALANTARR_DOLPHIN_INTEGRATION_MEDIA_ROOT` | `/media/library` | The folder the libraries are in. Games are only read. |
| `maxSessions` | `PALANTARR_DOLPHIN_INTEGRATION_MAX_SESSIONS` | `2` | How many games run at once (1 to 16): see the guide for what each takes. |

An admin approves:

- `lookup`, to ask a title's own plugin for the game's file, which is then
  looked for in `mediaRoot` and each folder in it.
- `assets`, if games may be read through the server when they aren't there: up
  to 128 MB each. A larger one has to be on a volume the plugin has.
- `fetches.dolphin`, Dolphin itself: see below.

Runs as a container only.

## Which Dolphin

Debian's package of Dolphin 2503 for `amd64`, not a build of the Dolphin
project's. The plugin's image doesn't have it: the server fetches its two files from
Debian's archive once an admin approves them, and checks each against the
SHA-256 in the plugin's manifest. Its source is beside them there.

The image does have what Dolphin runs on: the system's libraries, a screen to
draw on and what draws and encodes without a graphics card. They're most of its
size, about 600 MB unpacked.

A fault in it is this plugin's or Debian's to look at first, not Dolphin's.

## What it needs

- A Linux kernel with Landlock (5.19 or later, on in most distributions).
  Without it no game is opened.
- An `amd64` processor. Games are drawn by it, without a graphics card: a
  simple game runs at full speed, a demanding one may not.

No firmware or keys: a GameCube's start-up is skipped, and a Wii's own menu isn't
there.

## Saves

A game's saves, and four saved states a game, are each user's own, kept by
palantarr: they're in the user's export, and no volume is needed. Saves are kept
as the game writes them, and once more as it ends.

One user plays a game in one place at a time, since two would write over each
other's saves.

## How a game is confined

A game is untrusted code, and Dolphin with one in it is too. Each runs in a
process of its own, on a screen of its own (`player/`), which, before Dolphin
starts, gives up for good:

- **The network**: it can open no socket but to this machine's own, which its
  screen is on.
- **Files**: it reads its game, Dolphin's files and the system's libraries, and
  writes only in folders of its own, removed when it ends.
- **Processes**: it can start no program and signal no other process.
- **Secrets**: it's started with none of the plugin's environment.

## Codecs

H.264 with Opus where the browser plays them, else JPEG stills and plain
samples: a page that isn't served over HTTPS (or from `localhost`) has only
those, at many times the bandwidth.

## Licences

The image has x264, Mesa, an X server and others as Debian packages them:
[NOTICE](../NOTICE) names each and where its source is. Who publishes a copy of
the image owes the same.
