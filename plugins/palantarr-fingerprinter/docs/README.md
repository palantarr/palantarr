# Fingerprinter

Says what kind of file each one is, for any media type, for the plugins that
ask: its format, and the platform a game is for. Which title a file is isn't
its to say.

## What it provides

- **`file.tags`**: files in, tags out
  ([the contract](../../../docs/developing/plugins/contract.md)). Each tag has
  a confidence (0 to 100) and why. It reads files and writes none.

  | Tag | Says |
  | --- | --- |
  | `format:<extension>` | What its content is, whatever its name says |
  | `platform:<id>` | The platform a game is for |

- **Doctor check (`storage`)**: the media folder can be read.

## How it decides

The first of these that says something wins; the rest are listed below it.

1. **The file's header**: a cartridge's, a disc image's file system
   (`.iso`, `.bin`, `.img`, `.cso`, `.chd`), the data track beside a `.cue`,
   a ROM inside an archive.
2. **Where it's kept**: what the asking plugin files its folder under.
3. **Its folder's name**, where that platform's files have its extension.
4. **Its extension**, where one platform alone has it. One several share is
   only a guess for a person to pick from.

A file whose content is no game's (a film named `.bin`, a music CD's `.cue`)
is tagged with no platform, whatever its folder.

## What it doesn't read

- A CHD compressed with FLAC, Huffman or Zstandard where its first sectors
  are, one of a version before 5, and one that needs a parent: by its folder,
  but for a GD-ROM's.
- Add-ons played on another platform's cartridges or discs.
- An archive inside an archive.

## Corrections

The plugins that ask keep the answers, and a person's corrections before
them ([contract](../../../docs/developing/plugins/contract.md)). Another
plugin offering `file.tags` can take this one's place, and corrections stand.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `mediaRoot` | `PALANTARR_FINGERPRINTER_MEDIA_ROOT` | `/media` | Files are read only inside it: every library's and download's folder. It writes none. |

It must see files at the paths the managers do: the same volume, mounted at
the same place ([Storage](../../../docs/administering/storage.md)).
