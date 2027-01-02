# Desktop & native (Windows, macOS, Linux)

Part of the [documentation](../README.md).

To run a server on one machine, start with [Docker Compose](docker.md)
(Docker Desktop on Windows and macOS). This page is the app, and the server
without containers.

## Desktop app

The desktop app (`desktop/`, built with Tauri) bundles the web UI together with
an embedded `palantarr-server` (including its in-process WebAssembly plugin
host) in a native window for **Windows**, **macOS**, and **Linux** — no Docker
or external server required.

- **Setup:** on first start the app asks, a question a screen, whether to
  connect to a server or use this device on its own (the embedded server
  below). To connect, type the server's address as you'd say it
  (`media.example.com`), paste an
  [invite](users-and-login.md#inviting-someone), or on Android scan its
  code. It then signs in where the server wants it, and asks whether to
  keep a copy, and whether to use large controls where a controller or a
  handheld suggests them. `https` is tried first; plain `http` only on a
  home network's address, or once you've agreed to it. An address that
  doesn't work says what's wrong and what to do. Closed midway, setup goes
  on where it was.
- **Connected:** the window shows the server's own page, so its login works
  as it does in a browser, and no embedded server starts. The choice is
  kept in the data directory (`device.json`) and changed in **Settings →
  This device**; on a server's page, **Settings → Switch server** goes back
  to it. If the server can't be reached, the app says so and asks again.
- **A copy on this device:** connecting, **Keep a copy on this device**
  starts the embedded server anyway, [following](configuration.md#following-a-server)
  the server connected to, and the window talks to it, so it works
  offline. Your documents (progress, saves, notes) and settings go both
  ways as long as it's open, and at once before a viewer opens and after it
  closes; files a plugin keeps for you go as they're saved; what's written offline goes when the server is back. **Settings
  → This device** shows when it was last in step, what waits to go, and why the
  last try stopped short (**Retry**), and opens the server's own page;
  the sidebar's badge turns to *not in step* when it did.
- **Where you got to:** a viewer opens where you left off with the server
  out of reach, and the place you reach offline goes to the server with
  your documents. Reached on both, the later one stands, by when it was
  reached, not when it was sent: a title finished since stays finished
  unless you started it again after. A device whose clock is wrong is put
  right by the server's. If the server won't take a place (its permissions
  and policies decide there), **Settings → This device** says so; it stays
  here and is tried again with **Sync now**. Signed in as someone else,
  yours are neither shown nor sent until you're back.
- **Signing in for a copy:** where the server is behind a login, the app
  shows a code and the page to enter it on, in any browser, and waits
  until you approve it (the deployment has to
  [take the app's tokens](users-and-login.md#the-apps-sign-in)). Where it
  doesn't, the app says so and goes on to the server's own page to sign in:
  everything works there, while the server can be reached. The
  login is kept in the data directory, sealed (`logins.sealed`), renewed
  as it lapses, and removed when the copy is no longer kept. When the
  provider won't renew it (revoked, say), **Settings → This device** asks
  you to **Sign in** again: what's kept here still opens, and what waits
  to go waits.
- **Kept offline:** with a copy, the library and calendar show the
  server's as last seen (taken while it's reachable, and at once by
  **Sync now**, kept in the data folder), its media types, counts and search included, and *available*
  means playable from this device: **Available
  offline** filters to those, the rest are greyed. **Keep offline** on an
  item fetches its files from the server (your `keep_offline` permission
  there, and its policies) into
  `kept/<plugin>/<media type>/<item>` in the data folder, its art beside
  them, saying each step and the bytes so far. The embedded server serves
  them as the server's downloads would, so a viewer installed on this
  device plays them offline; saving a kept file elsewhere, or all of an
  item's in one `.zip`, takes `download_media` there.
  **Settings → This device** lists what's kept with sizes and **Remove**; a file gone from the folder is said,
  checked on start, and the item isn't available until kept again. An
  item the server holds but this device doesn't shows the server's art
  while it's reachable (passed through, never kept) and a placeholder
  offline. When the server's copy of a kept item changes, the item says
  it's **Out of date** and is kept again; the copy here plays until the new
  one is whole. A server that doesn't say when a file was replaced is told
  by its size alone. A title held nowhere yet (wanted, upcoming) keeps a thumbnail
  of its art as it's shown, which shows offline; they're kept to
  `PALANTARR_ART_CACHE_MB` (200 MB), the least lately shown dropped first,
  and each dropped once its title is held.
- **Kept without asking:** rules of yours, in **Settings → This device**,
  off to begin with unless your
  [frontend on the server](users-and-login.md#a-frontend-for-a-group) starts
  them (once: what you choose stays): keep what you asked for as it arrives (as
  the server's plugins that take requests say), and what has a tag of
  yours. They're followed as the device syncs, under a limit on all that's
  kept (20 GiB to begin with). What a rule kept says so, and goes when no
  rule matches it any more, or, least lately opened first, to stay under
  the limit; never while it's open, or while changes wait to go to the
  server. What you keep yourself (or **Always keep** of a rule's) counts
  towards the limit and is never removed; what you remove yourself, no
  rule keeps again. Settings says what the rules did, and what they passed
  over and why. **Only on a network that isn't metered** makes them wait
  on Android, which says; a desktop doesn't, so they don't wait there.
- **Kept converted:** **Keep titles converted**, in **Settings → This
  device**, off to begin with, is for a device that can't play every file.
  A title whose server can convert it as it plays (a media server that does) is then
  kept converted, in place of its file, as good as it plays there. It
  applies to all that's kept, by hand or by a rule: what's here already is
  fetched again, and plays until the new copy is whole. The server converts
  it as it's fetched, which takes it a while; how big it is isn't known until
  it's done. A converted copy is only to play here: it can't be saved
  elsewhere, and [Device folders](../../plugins/device-sync/docs/operating.md)
  places no file of it.
- **Files left out:** **Leave out files marked**, in **Settings → This
  device**, is the kinds of file a kept title comes without, as its page
  names them beside its files: `copy` to begin with, so a game's other
  copies stay on the server while its discs, updates and add-ons come. It
  applies to all that's kept, and so to what
  [Device folders](../../plugins/device-sync/docs/operating.md) copies. A
  title with only such files is kept whole.
- **Screens that work offline:** a copy takes the plugins made for devices
  (the library, calendar, search, reader and player) from the server it
  keeps a copy of, not from a registry, and runs them itself, so their
  pages open with the server out of reach. They come on connecting, each
  checked against the digest the server says, and again when one changes
  there; it takes your `keep_offline` permission there. Setup's last step
  and **Settings → This device** show each as it comes, and why one
  didn't, with **Retry**. They're approved for nothing by it
  ([what they may do](security.md#plugins-a-device-takes-from-its-server)).
  One the server only offers ([Device folders](../../plugins/device-sync/docs/operating.md))
  is listed there with **Install**, and later **Update** and **Remove**: it
  never comes, or changes, by itself. It isn't offered on Android, which
  hides other programs' files from the app.
  One you install on this device yourself is never replaced by the
  server's. They go when this device keeps no copy of that server and its
  own server next starts.
- **Your server's screens:** with a copy, the server's plugins are in the
  app too: their pages, widgets, viewers and actions (a request, say),
  asked of the server as you, and allowed what you're allowed there. A
  plugin also installed on this device answers from it instead. Offline
  they stay in the menu, and say they need the server, with **Retry**;
  what you send then (a request) isn't queued: it says nothing was sent
  and keeps what you typed. Running the server (its plugins and their
  settings, users, groups) is on the server's own page.
- **Embedded standalone server:** The same server, started the same way
  (plugins' scheduled jobs included), on ephemeral loopback ports
  (`127.0.0.1:0`). It reads the environment as any server does; without a
  sealing key or plugin token key given there (`PALANTARR_SECRET_KEY(_FILE)`,
  `PALANTARR_PLUGIN_TOKEN_KEY(_FILE)`) it keeps them beside its data
  (`.secret-key`, `.plugin-token-key`). It runs the in-process Wasm plugin host
  so plugins install in one click from **Plugins**. It logs as any server
  does (`RUST_LOG`, `PALANTARR_LOG_FORMAT`, OTLP), refuses a
  `PALANTARR_VERIFY_SIGNATURES` it doesn't know, and on closing the app
  lets requests in flight and running jobs finish.
- **Default plugins:** The app bundles no plugins. On first start it
  installs the plugin store and the
  [default plugins](plugins.md#default-plugins) from the store as wasm
  (`PALANTARR_DEFAULT_PLUGINS` overrides the list; blank installs none).
  A first start offline has none until it's online. With a copy, none is
  installed from there: its plugins are the server's. Installed plugins are
  kept in the data directory's `plugins` folder and start from there with
  no network, so a portable copy runs offline once it has been online.
- **Programs:** The embedded server is the one with a launcher: a plugin's
  outside programs run on this machine once an admin
  approves them ([Programs](plugins.md#programs)). Those it fetches are kept
  in the data directory's `programs` folder (portable: `<exe_dir>/data/programs`).
  With a copy kept, the window talks to the embedded server, so a plugin
  installed on this device launches here too; a client keeping no copy
  runs no programs.
- **Data directory & portable mode:** Stored in `%LOCALAPPDATA%\palantarr`
  (Windows), `~/Library/Application Support/palantarr` (macOS), or
  `$XDG_DATA_HOME/palantarr` / `~/.local/share/palantarr` (Linux). Place an
  empty `.portable` file beside the executable (an AppImage's own file; or set `PALANTARR_DATA_DIR`)
  to keep all data in `<exe_dir>/data`. With none of these (no home
  folder), it doesn't start until `PALANTARR_DATA_DIR` is set.
- **Upgrading:** back up first: with the app closed, copy its whole data
  directory (the database, any `-wal` file beside it, and `.secret-key`). To roll
  back, put the copy back under the previous version: the old version on
  upgraded data at best refuses to start.
- **Planned:** Signed pre-built installers for Windows/macOS/Linux, and
  phone apps in the stores ([Roadmap](../ROADMAP.md)).

To run or build the desktop app from a checkout:

```sh
cargo install tauri-cli
cd desktop
cargo tauri dev     # run locally
cargo tauri build   # produce an installer for your OS
```

## Linux and the Steam Deck

One file, an AppImage for x86_64, holds the app with its web view and
codecs. It needs glibc 2.35 or later (Ubuntu 22.04, Debian 12, SteamOS 3)
and the graphics drivers of a desktop. It's built in a container, then
started in another distribution's to check it:

```sh
./palantarr.sh linux    # desktop/gen/linux/palantarr-x86_64.AppImage
```

On a Steam Deck, in desktop mode:

1. Copy the file to a folder of yours, such as `~/Applications`.
2. In its **Properties → Permissions**, allow it to run as a program (or
   `chmod +x` it), and open it.
3. Set it up: **Connect to a server**, its address, then **Yes, keep a
   copy**, so it works away from it. Where the server has a login, open the
   address shown, here or on a phone, and enter the code.
4. In Steam, **Games → Add a Non-Steam Game → Browse**, and choose the file:
   it's then in Game Mode, under **Non-Steam**.

In Game Mode, **Steam + X** opens the keyboard. To upgrade, close the app
and put the new file in the old one's place, under the same name: Steam's
entry and the data (`~/.local/share/palantarr`) stay.

Without FUSE the file can't mount itself: start it with
`APPIMAGE_EXTRACT_AND_RUN=1` set. Video is decoded by the processor, not
the graphics card.

What the file bundles, and each part's licence, is listed in it: unpack it
with `--appimage-extract` and read
`squashfs-root/usr/share/doc/palantarr/NOTICES.txt`. Parts are under the
GPL, FFmpeg among them: passing the file on to others comes with its terms.

## Offering the app

`https://<your server>/get/` offers the app to people with no login: the file
for their device first, with its steps, size and SHA-256, and a code for a
phone to scan. Invites, the user menu and **Help → Get the app** link to it. A
platform with no file says so, and which setting offers one.

### Fetched from palantarr's release

Each is off until you turn it on:

| App | Compose (`.env`) | Kubernetes |
|---|---|---|
| Android | `PALANTARR_CLIENT_ANDROID_ENABLED=true` | `clients.android: true` |
| Linux and Steam Deck | `PALANTARR_CLIENT_LINUX_ENABLED=true` | `clients.linux: true` |
| Windows | `PALANTARR_CLIENT_WINDOWS_ENABLED=true` | `clients.windows: true` |
| Mac | `PALANTARR_CLIENT_MACOS_ENABLED=true` | `clients.macos: true` |

The server fetches the one of its own version, checks it against the listing
its release signed, and keeps it in its data folder: it's offered with no
internet too. After an upgrade the last version's stays until the new one is
here, then goes. They take up to 200 MB each.

`/get/` says how far one has got, and why one couldn't be fetched; so does
the Doctor, where **Fix** tries again at once. It's tried again by itself too.
Releases up to 0.1.2 have no signed listing, and a build that isn't a release
has no apps: neither fetches any.

`PALANTARR_CLIENTS_FROM` (`clients.from`) takes them from an address of yours
instead, holding a release's files as they are, `palantarr-clients.json` and
`palantarr-clients.json.sigstore.json` too. On Kubernetes, one in your
network is also let through by `networkPolicy.upstreams`.

### Files of your own

Those in a folder you give come before the fetched ones of their platform.
`.apk`, `.AppImage`, `.exe`, `.msi` and `.dmg` files are offered. A name's
version (`1.2.0`) and architecture (`arm64`, `x86_64`) are shown; letters,
digits, dots, `-` and `_` only. They're checked and listed once the web
container has started, and the page says so until they are: restart it after
changing one. From a checkout, gather what's been built:

```sh
./palantarr.sh apps                      # into apps/
./palantarr.sh apps palantarr_x64.msi    # and files built elsewhere
```

- **Compose:** `PALANTARR_APPS=./apps` in `.env`, then
  `docker compose up -d`; after a change, `docker compose restart web`.
- **Kubernetes:** `web.apps.existingClaim` names a claim holding them, and
  `web.apps.subPath` the folder in it: a folder of the shared media claim
  will do. With more than one web pod, on more than one node, it must be a
  volume several nodes can read. After a change,
  `kubectl rollout restart deploy/<fullname>-web`.

Giving someone the Linux file comes with the terms of what's in it
([above](#linux-and-the-steam-deck)). An Android update installs over the last
only if both were signed with the same key.

## A server with its own certificate

What the device trusts, the app does too. For a server whose certificate it
doesn't, tell the app, under *Advanced* where you give the address, or under
*Trust it another way* where it says the certificate isn't right:

- **Give its authority's certificate**, a PEM or DER file, or its text. Best:
  it goes on working as the server renews its own. Whoever holds that
  authority's key can pose as your server to the app.
- **Trust exactly the one it shows**: compare its SHA-256 with the server's
  first (`openssl x509 -in tls.crt -noout -fingerprint -sha256`). When it
  shows another, the app stops and asks again, saying it changed.
- **Check nothing**: anyone on the way can pose as the server, read what you
  send, your sign-in too, and change what you see. The server is marked as
  not checked for as long as it's on, its sign-in page too: in a bar above the
  page on a phone, in the window's title on a computer.

It's kept for that one server, its sign-in page and its media address, and is
gone when you connect to another; on Linux, what the window took counts until
the app is closed. On iOS, in a browser, and in the window on Android 7, only
the device's own trust counts.

To have the device trust an authority, for every app on it, install the authority's certificate on it, not the server's, which
changes as it's renewed.

- **Android**: Settings, *Security*, *Encryption & credentials*, *Install a
  certificate*, *CA certificate*.
- **Windows**: open the file, *Install Certificate*, into *Trusted Root
  Certification Authorities*.
- **macOS**: add it in Keychain Access, then set it to *Always Trust*.
- **Linux**: as your distribution has it (`update-ca-trust`,
  `update-ca-certificates`).

## Android

The same app runs on Android, embedding the server too, with the same
setup. Its camera is asked for only to scan an invite's code, which is read
on the device; without one, or refused, type the address or paste the link.
While it's the server, a notification says so and keeps it serving with the screen off;
its Stop closes the app. Saving titles to the device has one too, until
they're saved. Android 15 and later give both six hours a day. Android 13 and
later first ask to allow notifications. Android 17 asks to reach the home network, as the server and to
connect to one there; refused, allow *Nearby devices* for palantarr in Android's
settings. Its launcher
starts apps rather than programs: an approved program is the app a plugin
names, pinned by its package and signing certificate
([Programs](plugins.md#programs)). It's built in
containers, so nothing is installed on the machine:

```sh
ANDROID_ACCEPT_LICENSES=yes ./palantarr.sh android
```

`ANDROID_ACCEPT_LICENSES=yes` says you've read and accept the Android
SDK's license, which its install requires. The first run makes the build
image (the SDK, the NDK, the Rust targets) and the Android project
(`desktop/gen/android`, generated, not kept in the repository); later runs
reuse them. The result is a debug-signed APK, for phones (arm64) and the
emulator (x86_64), under `desktop/gen/android/app/build/outputs/apk/`.
Install it with `adb install`. `./palantarr.sh android --release` builds the app
as it would ship, smaller and for phones only, signed with the same debug key:
`arm64/release/app-arm64-release.apk` in the same folder. A release carries that one (`palantarr_<version>_arm64.apk`), signed with the same key each time, so a release installs over the last. CI keeps the debug APK with a run that built it (`palantarr-android-debug`). iOS needs macOS to build;
CI builds the app's Rust for iOS there.

## Running the server natively

`palantarr-server` runs on **Linux**, **macOS** and **Windows** with no
container. With a data directory it needs its two keys; given a file for each,
it makes them there on the first start. From a checkout:

```sh
export PALANTARR_DATA_DIR=./data
export PALANTARR_SECRET_KEY_FILE=./keys/secret-key
export PALANTARR_PLUGIN_TOKEN_KEY_FILE=./keys/plugin-token-key

# With in-process plugins, installing the defaults on first start
PALANTARR_PLUGIN_HOST=true PALANTARR_DEFAULT_PLUGINS=registry,calendar,library,search \
  cargo run --release -p palantarr-server --features plugin-host

# Or lean: standalone plugins only
cargo run --release -p palantarr-server
```

Unset, `PALANTARR_DEFAULT_PLUGINS` installs nothing.

Then serve `web/` with any static HTTP server (or open the desktop app) and
point it at `http://localhost:8080`. A standalone plugin beside it registers
with its own token, made from the same key. In another terminal:

```sh
export PALANTARR_PLUGIN_TOKEN_KEY_FILE=./keys/plugin-token-key
export PALANTARR_PLUGIN_TOKEN="$(cargo run --release -p palantarr-server -- plugin-token reports)"
PORT=8082 PALANTARR_SERVER_URL=http://localhost:8081 PALANTARR_PLUGIN_URL=http://localhost:8082 \
  cargo run --release -p palantarr-plugin-reports
```

It starts off: [turn it on](plugins.md#plugin-token).

See [Configuration](configuration.md) for all environment variables and [The dev loop](../developing/palantarr/dev-loop.md) for local development workflows.
