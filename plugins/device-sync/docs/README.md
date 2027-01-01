# Device folders (`device-sync`)

Copies what a device keeps offline into folders on it, for the programs
there, and keeps folders of the user's own files the same on each of
their devices. For a server on the user's own machine that follows another. A followed
server that runs this plugin offers it to its devices: each device's user
installs it there, and each later version. Android devices aren't offered it:
Android hides the files other programs keep in shared folders from the app,
so a save written there would never be sent, with nothing to say so. It does nothing on that server
with no folder set there.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `folders` | `PALANTARR_DEVICE_SYNC_FOLDERS` |  | Where kept titles are copied, a folder for each media type. |
| `shared` | `PALANTARR_DEVICE_SYNC_SHARED` |  | Folders of your own files, a game's saves say, that each of your devices has the same. Give one the same name on each device, and its whole path on this one. |

Each of `folders`: `mediaType` (its id; picked by name in the app), `folder` (an existing folder, by its whole
path), `layout` (`{title}/{file}`) and `only` (a field and its value,
`platform=ps1`; empty, every title). Each of `shared`: `name`, the same on
every device, and `folder`. With none of either, nothing is done.

A layout's variables are `{title}`, `{file}` (the file's name), `{id}`
(the item's id on its server) and any field the title has, by its id
(`{platform}`, `{author}`); `/` makes folders. A title without a field the
layout names isn't placed, and the page says so. Of the entries for one
folder, the first that takes a title places it. Every part is made a
name any system can hold.

An admin approves `kept.files`, and the user whose kept titles are placed
needs `download_media`, on the server followed too. The first to press
**Sync now** or **Retry** on its page is the one user it's for: the job does
nothing before that, and anyone else is refused.

## Placing

The `sync` job looks only at this device and its
server; **Sync now** starts at once.

- A file is fetched 8 MiB at a time to a hidden file beside its place, read
  back, and renamed. Each part is recorded, and the next call goes on from
  there.
- A new version replaces the file only if that is still what was placed
  (by its digest); the old one goes to `.palantarr-recycled` in the folder
  first. That folder is never emptied; the page says how much it holds.
- A copy no longer kept is deleted if it's still what was placed. One
  changed since is left, and no longer looked after.
- A file changed, taken out, or there before is left as it is, and said.
- A server that keeps nothing, or refuses, changes nothing.

Refused: programs, by extension and by how they begin; a path or a link
out of the folder; a name that differs from another's only by case; a
folder another palantarr keeps, by the id in its `.palantarr-by-device-sync`.

## Shared folders

A file saved in one is sent to the server the device follows, and placed in
the folder of the same `name` on the user's other devices, each as their
servers next follow it. It goes as soon as it's stored here; another device
asks for what's new as it follows. The user needs
`own_settings` there. The page says how many changes aren't on that server
yet, and when none is left.

- A file is read once its size and time have been still for five seconds,
  and are the same after; what the server takes must have the digest that
  was read. It's read once more on a later pass, as times are coarse.
- A file placed is fetched whole and read back, the one it replaces goes to
  `.palantarr-recycled`, and only if it's still the one known; then it's
  renamed in.
- Changed on two devices: each keeps its own in place, both are stored, and
  the page asks. What isn't chosen goes to `.palantarr-recycled` on the
  device that chose.
- Missing from a device: nothing is deleted. The page offers **Put it back**
  or **Delete everywhere**, which moves the others' to
  `.palantarr-recycled`, where they're still the same file.
- The folder empty or another (no `.palantarr-by-device-sync` in it, as with a
  disk that isn't mounted): nothing is read or written until it's back, or
  the user presses **Start again**.
- A file open in a program, or in a folder that can't be read, waits.

At most 64 MiB a file and 5 GiB a user (what was stored in the last 30 days
counts), and 5,000 files a folder. Programs, links and names a system can't
hold are refused as for titles. A shared folder can't be in, or hold,
another folder set here.

Each is a document of the user's `files` collection (`folder`, `path`,
`file`), its bytes kept beside the store; `src/shared` says what it does.

What to do about a file is decided in `src/steps.rs` from digests, never
clocks. What's placed is recorded in the plugin's storage on the device.

## App calls

`GET status`; `POST sync` and `POST retry` (what waits is tried again),
`POST choose` (`name`, `path` and `keep`, as offered) and `POST restart`
(`name`), which run for up to nine seconds and answer the same. All need
`manage_plugins`.
