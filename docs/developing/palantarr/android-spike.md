# Android spike: the embedded server on a phone

What 225's Android bullet had to settle before Android embeds the server as
the desktop app does. Measured where it could be, cited where it couldn't
(2026-12-15).

## 1. wasmtime on aarch64 Android

**Built, unchanged.** `palantarr-server` with `plugin-host` (wasmtime 51.0.1,
Cranelift, `async`, `component-model`) cross-compiles for
`aarch64-linux-android` with no change to features, code or engine config.

| | |
|---|---|
| Image | the pinned `rust:1.98.1-bookworm` (by digest, `rust-toolchain.toml`) |
| NDK | r27c (27.2.12479018, the one `desktop/android.Dockerfile` pins), the zip from `dl.google.com`: 663,987,688 bytes, SHA-256 `59c2f6dc96743b5daf5d1626684640b20a6bd2b1d85b13156b90333741bad5cc` (SHA-1 `090e8083a715fdb1a3e402d0763c388abb03fb4e`) |
| Linker | `aarch64-linux-android24-clang` (minSdk 24, as the app), `llvm-ar` |
| Build | `cargo build --locked --release -p palantarr-server --features plugin-host --target aarch64-linux-android`: 130 s cold on 32 cores |
| Binary | 24,992,168 bytes (release profile: `opt-level = "z"`, thin LTO, stripped); PIE, `BIND_NOW`, needs only `libc.so`, `libm.so`, `libdl.so`, interpreter `/system/bin/linker64` |
| Without `plugin-host` | 15,041,960 bytes: the Wasm host is 9.5 MiB of it |

**JIT is allowed.** Android's SELinux policy gives every app domain
`execmem` ("WebView and other application-specific JIT compilers",
[`private/app.te`](https://android.googlesource.com/platform/system/sepolicy/+/refs/heads/main/private/app.te)),
so Cranelift's anonymous W→X mappings work in an app process. What
Android 10 forbade for targetSdk ≥ 29 is `execve()` of files in the app's
writable home, and `PROT_EXEC` mappings through a writable fd
([behavior changes](https://developer.android.com/about/versions/10/behavior-changes-10)).
The kept compilations (`plugin_host/wasm/compiled.rs`) load with
`Component::deserialize(bytes)`, which copies into anonymous memory, not
`deserialize_file`: keep it that way. Pulley (Tier 2) or Winch aren't
needed; not measured.

**Tier 3, one known bug, fixed.** `aarch64-linux-android` is Tier 3
([tiers](https://docs.wasmtime.dev/stability-tiers.html)): CI-tested, no
maintainer. Async fibers crashed on Android arm64 (`SIGILL` at `autiasp`:
Android's per-thread PAC key, fibers resumed on another thread,
[#12778](https://github.com/bytecodealliance/wasmtime/issues/12778)); fixed
by removing pointer authentication from fibers
([#13118](https://github.com/bytecodealliance/wasmtime/pull/13118), April
2026), in 51.0.1. ART chains its own signal handlers in front of the app's
(libsigchain); wasmtime's trap handlers sit behind them, untested here.

**Run on an emulator** (below): the server, alone and embedded in the
APK, with a Wasm plugin hosted. Not yet on an arm64 device: the emulator
is x86_64.

## 2. The server's lifetime

Tauri 2 on Android loads the Rust app as a library into the activity's
process (`System.loadLibrary` in the generated `Rust.kt`; `run()` on the
first activity's creation), so the embedded server is threads in the app's
own process and lives exactly as long as it.

- In the foreground (activity resumed) it's a foreground process, killed
  last. Backgrounded with nothing else, it's cached: "free to kill it as
  needed", and from Android 13 "may receive limited or no execution time"
  ([process lifecycle](https://developer.android.com/guide/components/activities/process-lifecycle)).
  Downloads, jobs and requests from other devices stop with the screen.
- A foreground service in the same app (same process by default) makes it
  a visible process, "not killed unless doing so is required to keep all
  foreground processes running" (same page). It needs `FOREGROUND_SERVICE`,
  a typed permission and a notification
  ([types](https://developer.android.com/develop/background-work/services/fgs/service-types)).
- Which type: `dataSync` (downloads, imports, fetch) is capped, targetSdk
  ≥ 35, at 6 hours in 24 in the background, reset when the user opens the
  app ([timeout](https://developer.android.com/develop/background-work/services/fgs/timeout));
  not startable from `BOOT_COMPLETED`. `specialUse` (a server for the
  user's other devices) has no cap but a free-text use case Play reviews.
  `shortService` is 3 minutes.
- Tauri has no service API; a Tauri Android plugin is Kotlin
  ([mobile plugins](https://v2.tauri.app/develop/plugins/develop-mobile/)),
  so the service is ours: a small Kotlin plugin in the app.

**Decision:** server mode on Android runs a foreground service while it has
work (a queue, a download, a launch) or the user leaves it serving;
`dataSync`, started from the user's action, stopping on `onTimeout`; a
"keep serving" setting adds `specialUse`. Without it the server pauses with
the app, which the first-run choice says.

## 3. Cleartext loopback in the WebView

The window loads the app's own pages from `https://tauri.localhost`
(`use_https_scheme(true)` in `desktop/src/lib.rs`; Tauri serves Android from
`https://` regardless,
[config](https://v2.tauri.app/reference/config/)) and calls
the embedded server at `http://127.0.0.1:<port>`, as on Windows.

- **Mixed content: not blocked.** `127.0.0.1` is a potentially trustworthy
  origin, so a fetch to it from an `https:` page isn't mixed content
  ([Mixed Content](https://w3c.github.io/webappsec-mixed-content/); the arrangement Windows' WebView2 already runs).
  Chrome's Local Network Access prompt doesn't apply in WebView ("granted
  unconditionally",
  [Intent to Ship](https://groups.google.com/a/chromium.org/g/blink-dev/c/cwu_RUmBpzY)).
- **Cleartext: needs config.** From targetSdk 28 cleartext is off;
  `WebView` honours the process-wide `isCleartextTrafficPermitted()` from
  targetSdk 26
  ([NetworkSecurityPolicy](https://developer.android.com/reference/android/security/NetworkSecurityPolicy#isCleartextTrafficPermitted())).
  Android 17 adds an implicit localhost config allowing cleartext
  ([security config](https://developer.android.com/privacy-and-security/security-config)),
  but the app runs from API 24, and whether WebView reads a per-host config
  is undocumented. The generated project sets `usesCleartextTraffic` true
  only in debug builds.
- **Local network: a permission.** At targetSdk 37 (the app's) outgoing and
  incoming LAN connections need the runtime `ACCESS_LOCAL_NETWORK`, WebView
  traffic included
  ([local network permission](https://developer.android.com/privacy-and-security/local-network-permission)):
  client mode reaching a LAN server, and server mode serving other devices.
  Loopback isn't listed as local.

**Decision:** client mode has to reach `http://<lan address>` servers, which
no `domain-config` can list, so the release build permits cleartext
app-wide, as the debug build does:

```xml unchecked: Android's own configuration
<!-- res/xml/network_security_config.xml, android:networkSecurityConfig on <application> -->
<network-security-config>
    <base-config cleartextTrafficPermitted="true" />
</network-security-config>
```

and declares `ACCESS_LOCAL_NETWORK`, asked for when the user picks a LAN
server or turns on serving.

**Built** without committing `desktop/gen`: the app's Tauri plugin
(`desktop/android`) carries a Kotlin library whose manifest merges into the
generated one (tauri-build includes it in the Gradle project from the
crate's `links`). It declares `INTERNET`, `ACCESS_LOCAL_NETWORK`, the
foreground service's permissions and `POST_NOTIFICATIONS`, and this config
(system certificates only). It replaces `rustls-platform-verifier`'s own,
which permits `http` only to CAs' revocation lists.

## 4. Scoped storage

The picker is SAF's `ACTION_OPEN_DOCUMENT_TREE` (API 21+): it returns a
`content://…/tree/…` URI, kept across restarts with
`takePersistableUriPermission`
([documents](https://developer.android.com/training/data-storage/shared/documents-files)).
From Android 11 it refuses the storage root, an SD card's root and
`Download`. A tree URI isn't a path: listing is a `ContentResolver` query of
`DocumentsContract.buildChildDocumentsUriUsingTree`, opening is
`openFileDescriptor(uri, "r" | "w" | "rwt")`, whose fd native code takes
with `detachFd()`
([media](https://developer.android.com/training/data-storage/shared/media));
create, rename and delete are `DocumentsContract` calls. Large listings are
slow (the same page's caution).

Today a `Directory` setting is an absolute path, and a hosted plugin gets it
as a WASI preopen (`wasi.preopened_dir`, `plugin_host/wasm/bridge.rs`), which
wasmtime-wasi opens as a real directory. A `content://` tree has no
directory fd, so it can't be preopened: taking one means a host-side WASI
filesystem over a bridge (list, stat, open-as-fd, create, rename, delete by
tree URI, over JNI to Kotlin), in place of wasmtime-wasi's for that
preopen.

The alternatives with real paths, so preopens work unchanged:

- App-specific storage (`getExternalFilesDir`): a path, no permission, but
  removed with the app: fine for the server's data, wrong for a library.
- `MANAGE_EXTERNAL_STORAGE` ("All files access", a settings toggle): read
  and write by path to all shared storage but `Android/data`
  ([manage all files](https://developer.android.com/training/data-storage/manage-all-files));
  Play allows it only for listed uses (file managers, backup, document
  management, …).
- Direct paths for media (Android 11+) read only images, video and audio
  through `READ_MEDIA_*`: not books, comics or ROMs.

**Decision:** the `Directory` setting on Android is the system folder picker,
its value the tree URI. The server gains a storage bridge (the host's,
not a plugin's: a Directory's root is either a path or a tree), and the Wasm
host serves that preopen from it. `MANAGE_EXTERNAL_STORAGE` with plain paths
is the fallback for a build outside Play, if the bridge's speed doesn't do.

## 5. On the emulator

Measured 2026-12-15 on the SDK's emulator (Android 15, API 35,
`google_apis` x86_64, WHPX), headless: `./palantarr.sh android-run`
(dev loop) repeats the app's part.

- **GPU.** With `-gpu swiftshader_indirect`, `angle_indirect` or `guest`
  the emulator segfaults once the app's WebView draws; `-gpu host` runs.
- **The server alone** (`palantarr-server --features plugin-host`,
  `x86_64-linux-android`, release: 31,922,240 bytes, 89 s), run from
  `adb shell`: `/healthz` 200. Idle: `VmSize` 10.3 GiB, `VmRSS` 24 MiB,
  8 threads; the 10 GiB is bionic's allocator (scudo's reserves) and the
  CFI shadow, not wasmtime. `demo-books` installed from a `file://` module
  in 2.4 s, its calendar answered: `VmPeak` 14.4 GiB during a call (a
  linear memory's 4 GiB reservation), `VmSize` back to 10.3 GiB, `VmRSS`
  63 MiB, 14 threads.
- **Embedded in the APK** (debug build, both ABIs: 426 MB, 36 MB before the
  server was linked): the app starts in 0.8–1.0 s and offers all three
  choices; "Use this device" keeps `{"mode":"server"}` through
  `/v1/device` and opens Home. The embedded server answers `/healthz`
  through `adb forward`. The app's process: `VmSize` 31.7 GiB (ART's and
  the WebView's reservations: 31–48 GiB without the server), `VmRSS`
  307 MiB, 70 threads. `demo-books` installed over HTTP in 8.8 s (a debug
  build's Cranelift), its calendar answered: `VmPeak` +3.7 GiB, `VmRSS`
  363 MiB.
- **HTTPS.** reqwest's rustls uses `rustls-platform-verifier`, which on
  Android calls the system's verifier over JNI: uninitialised, the first
  TLS handshake panicked its task. The plugin initialises it as it loads,
  before the server starts (`init_with_env`, with the JavaVM and the
  application Context tao keeps in `ndk-context`), and its Kotlin half is
  the AAR from the verifier's Maven archive at the version `Cargo.lock`
  pins. Through `/api/v1/host/install`: `https://example.com/` fetched
  (refused as not Wasm, 0.7 s); `self-signed.badssl.com`,
  `expired.badssl.com` and `untrusted-root.badssl.com` refused by the
  verifier (0.8–1.7 s; expired 7.6–21 s), no panic.
  The default plugins still aren't installed: the registry's index
  (`raw.githubusercontent.com`) answers 404 while the repository is
  private.
- **The foreground service.** While this device is the server, a
  `dataSync` service (`ServingService`) runs, with a silent notification
  "This device is the server" and a Stop; it stops itself on `onTimeout`.
  The first start asks for notifications (Android 13+) and, from Android
  17, the local network; the service starts whatever the answer. With
  the app sent home and the screen off for 30 s the process is
  `fg-service`, and `/healthz` answers. Stop drains the server, then
  ends the task and the process (`killProcess`: Tauri's `exit` runs the C
  exit handlers under the WebView's threads, which abort). The app's
  process at `/healthz`, over five runs: `VmSize` 31.8–32.0 GiB, `VmRSS`
  223–341 MiB, 40–72 threads (sampled as it starts); the debug APK
  640 MB (426 MB before).
- **The same service while a copy is fetched.** The server says when it
  starts and stops fetching (`Offline::on_fetching`), a run of the rules'
  titles as one, since Android refuses a service started while the app is
  out of sight. It holds a wake lock, and has no Stop. Checked by
  `a_title_goes_on_being_saved_with_the_phone_locked` (`android-e2e`).
- **What plays, a service of its own.** The WebView has no Media Session and
  no picture-in-picture: a script that runs first in every frame
  (`res/raw/palantarr_media.js`) adds both as the web has them, so a viewer
  uses the standard ones, and `MediaControls` hands them to Android. A
  `mediaPlayback` service (`PlayingService`) runs from the first sound,
  with a wake lock; paused, it lets go of that after a minute and stops
  after ten. A film pops out as the app's own window, the film filling it.
  Any frame can call it, a hostile plugin's widget too, so what's said is held
  to a size, and nothing is shown, kept awake for or popped out but while a
  viewer is open, which the app's own page is asked.
  Checked by the two journeys that play (`android-e2e`).
- **The launcher starts apps.** A fetched program can't be `execve`d from
  the app's storage, so the app's launcher (`embedded::launcher`, given the
  Android plugin's `Apps`) starts intents through the Kotlin plugin
  (`startIntent`, after `signer` read the package's signing certificates
  for the approval), each call from a blocking thread, never the main one.
  `<queries>` for launcher activities makes those apps' certificates
  readable. On the emulator, through `adb forward` and `adb reverse`, a
  demo plugin served from the host declared Settings' app-details intent
  (`data` a slot after `package:`); approved with no path (pinned
  `com.android.settings` and its signer), `POST /api/v1/launches` answered
  `201` `exited` and Settings opened palantarr's App info, logged `app
  started` with the intent; `--es=x` as the value and an `EXTRA` value were
  refused `422`, unlaunched.

## What's then to build

1. **Done**: the desktop crate links `palantarr-server` on Android,
   started from `run()` with its data in the app's data folder.
2. **Done** on the x86_64 emulator (`./palantarr.sh android-run`): the
   server starts, `/healthz` answers, a hosted plugin runs. An arm64
   device is left.
3. **Done**, in the app's Android plugin (`desktop/android`), not the
   generated project: the network security config, `ACCESS_LOCAL_NETWORK`,
   the verifier's Kotlin half and JNI initialisation (HTTPS works), and
   the `dataSync` service while this device is the server.
4. **Done**: `ACCESS_LOCAL_NETWORK` is asked for as setup looks for a server
   on the home network (not run on Android 17 yet). The
   service runs while a copy is fetched too. The notifications' icon is one
   colour, made from the logo by `assets/icons.sh`. Left of the Kotlin
   plugin: the `specialUse` "keep serving" mode; the SAF bridge (picker, persisted grants, list/stat/open/create/rename/delete by tree
   URI).
5. The storage bridge in the server and a WASI filesystem over it for a
   tree-URI preopen.
6. **Done**: 226's launcher on Android is intents only (a downloaded
   program can't be `execve`d from the app's storage, targetSdk ≥ 29). A
   launch while the app is in the background isn't shown (Android's
   background activity start limits); not yet on an arm64 device.
