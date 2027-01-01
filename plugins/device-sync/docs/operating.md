# Using Device folders

Part of [Plugins](../../../docs/operating/plugins.md).

**Device folders** copies the titles you keep offline into a folder on
your device, so other programs there can open them.

## Setting it up

1. In the app, open **Settings → This device** and press **Install** beside
   Device folders. It's there when your server runs the plugin too; if it
   isn't, ask whoever runs the server. It's for a PC or a Steam Deck, not
   Android, which hides other programs' files from the app: saves there
   couldn't be kept, and nothing would tell you. If you installed it on an
   Android device before, press **Remove**.
2. Under **Plugins → Device folders**, in its settings, add a folder and
   choose its media type: an existing folder, by its whole path. **Layout**
   says where each file goes in it, by any field of the title's:
   `{platform}/{file}` gives each platform a folder. Where your program calls
   one something else, add an entry above that one for the same folder, with
   **Only titles where** `platform=ps1` and the layout `psx/{file}`.
3. Approve what it asks for: reading what this device keeps offline.
4. Open **Device folders** and press **Sync now**. After that it syncs
   by itself, for you: one user per device.

Keep a title offline and it's copied; stop keeping it and its copy goes. Its
other copies (marked `copy` on its page) aren't, unless **Settings → This
device → Leave out files marked** says otherwise.

## The same files on each device

To have a program's own files, a game's saves say, on every device you
use: in the plugin's settings, add an entry to **Folders kept the same** on
each, with the same name and the folder that device's program uses. Press
**Sync now** once on each.

A file saved is on your server in about half a minute, and on your other
device, if it's awake, within another minute. Before you put a device to
sleep, look at the page: **Everything here is on your server: this device
can sleep**, or how many changes are still to go.

- **It changed on two devices**: each device still has its own. Press the
  one to keep: it's put on both, and the other goes to
  `.palantarr-recycled`.
- **It's gone from this device**: **Put it back**, or **Delete
  everywhere**.
- **It's empty now, or another**: mount the disk again. If the files are
  gone for good, **Start again** copies them back.

A folder can only be kept as this device shows it to palantarr. If your
system hides some of its files from the app, the page can't tell you: after
setting one up, check on another device that a save arrived.

## What the page says

Each folder shows how many files it holds, the file being copied with how
far it's got, and what waits:

- **changed on this device**: a program changed the copy. It's left as it
  is, never replaced or deleted.
- **another file is there already**: move it away and it's copied.
- **taken out of the folder**: **Retry** puts it back.
- **the disk is full**: make room, then **Retry**.
- **it's a program**: programs are never copied.

A replaced copy is moved to `.palantarr-recycled` in the folder. The page
says how much is there: delete it to free its room.
