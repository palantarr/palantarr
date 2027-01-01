# VLC integration

Plays a decrypted Blu-ray or DVD, an image (`.iso`) or its folder (`BDMV`,
`VIDEO_TS`), with its menus, as a
[session](../../../docs/developing/plugins/sessions.md). [VLC](https://www.videolan.org/vlc/)
plays it here; the browser is sent its picture and sound.

It opens the asset type `application/x-video-disc`, whichever plugin's title
has it: Movies, TV and Videos give it to the discs in their libraries.

It also makes a [cover](#covers) for a video nobody made one for.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `mediaRoot` | `PALANTARR_VLC_INTEGRATION_MEDIA_ROOT` | `/media/library` | The folder the libraries are in. Discs are only read. |
| `maxSessions` | `PALANTARR_VLC_INTEGRATION_MAX_SESSIONS` | `2` | How many discs play at once (1 to 16): each takes about 350 MB and most of a processor. |

An admin approves its need of `lookup`: it asks a title's own plugin for
its file, then looks for that path in `mediaRoot` and in each folder in
it. A Blu-ray's image that's in none of them is read through the server instead,
once an admin approves its need of `assets`, and as the user playing it may. A
disc's folder, and a DVD, are played only where their library is mounted.

Runs as a container only.

## What it needs

- A Linux kernel with Landlock (5.13 or later, on in most distributions). Without
  it no disc is opened: the Doctor's **Player** check says so.
- For each disc playing at 1080p, about 350 MB of memory and most of a processor:
  it's decoded and encoded in software. The chart's memory limit is for two
  whose Java uses all it may; raise it with `maxSessions`.

## Encrypted discs

Only a disc whose video is in the clear is played. An encrypted one is refused,
saying so: there is no decryption library or key in the image, and no setting
to add one. The video itself tells, a little of each of its files read before
the player starts, whatever folders lie beside it (`AACS`, `BDSVM`). A disc
with some files that can't be read plays when one of the rest is at least half
as large as its largest: those that can't are named as it starts and as it
ends.

## Covers

It offers `artwork`: a cover for a title of any media type whose file is a disc
or a video. A manager asks for one where a title has none, after a scan, and
keeps it beside the file
([Beside the media](../../../docs/administering/storage.md#beside-the-media)).
Any other provider's cover goes first, or takes its place later, and pages never
ask it.

It's the largest picture a Blu-ray carries of itself (`BDMV/META/DL`), else a
frame about a tenth of the way through the video, a disc's longest title: one
that's nearly black, or one colour, is passed over for one further on. It's a
JPEG in the video's own shape, 1000 pixels on its long side at most.

They're made one at a time, by the player program confined as below, and only
of a file its title's plugin lists, in `mediaRoot`: a library that isn't mounted
here has none made. An encrypted disc has none either.

## How a disc is confined

A Blu-ray's menus are Java programs from the disc, so a disc is untrusted code.
Each plays, or has its cover made, in a process of its own (`player/`), which, before it opens the disc,
gives up for good:

- **The network**: it can open no socket, of any kind.
- **Files**: it reads its disc, the system's libraries and nothing else, and
  writes only in a folder of its own, removed when it ends. Other libraries
  aren't visible to it, nor the plugin's files. An image read through the server
  it can't open at all: it asks the plugin for a part of it over the pipe its
  keys come by, and is given that image's bytes and no other's.
- **Processes**: it can start no program and signal or read no other process.
- **Secrets**: it's started with none of the plugin's environment.

Java has 256 MB. `player/test.c` tries each of these, confined, when the image
is built, and in the image as it runs.

## Where a disc was left

Kept for a title of two minutes or more, as which title and how far in. A
Blu-ray's title is then played by itself, since its own programs decide what
plays: its popup menu isn't there until the disc's menu is asked for, which
starts the disc anew. A DVD begins as it says, then goes there; near the start of
a chapter it can land in the one before. A place that isn't on the disc any more
is ignored, and the disc starts at its beginning.

## Codecs

H.264 with Opus where the browser plays them, else JPEG stills and plain
samples: a page that isn't served over HTTPS (or from `localhost`) has only
those, at many times the bandwidth.

## Licences

The image has VLC, x264, OpenJDK and others under the GPL and LGPL, as Debian
packages them: [NOTICE](../NOTICE) names each and where its source is. Who
publishes a copy of the image owes the same.
