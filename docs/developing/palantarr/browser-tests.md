# Browser tests

palantarr in a real browser (Playwright), against a deployed stack, signed
in through its real login. Not the [live end-to-end tests](e2e-tests.md),
which hold plugins to the outside services they talk to.

## Running

```sh
./palantarr.sh verify            # part of it: a throwaway stack, then these
./palantarr.sh e2e               # against the running stack (`up`)
./palantarr.sh e2e specs/home.spec.mjs --grep "widget"
```

They run in the Playwright image of the version `tests/e2e/package.json`
pins (`tests/e2e/run.sh`). A failure keeps its trace and screenshot:
`tests/e2e/results/report` (open `index.html`), or one trace with
`npx playwright show-trace <trace.zip>`. There are no retries: a test that
fails once is looked at.

## Where they live

- `tests/e2e/specs/`: the stack's own screens (home, plugins, users, the
  Doctor, the shell) and what holds for every screen.
- `plugins/<name>/e2e/`: a plugin's own screens, so they move with it. Each
  plugin with an `e2e/` folder is a project of its own. Its specs import
  only packages, never a path out of the plugin's folder.
- `@palantarr/e2e` (`crates/sdk/e2e`): what they're written with: `test` (a
  page signed in as the admin, `as('user')` for another, `errors` watched),
  `openView`, `openYourSettings`, `openItem` and `openViewer` (an item's
  panel, and its viewer by verb, whichever plugin lists it), `running`, which
  waits until what a viewer opened runs: by the `data-running` its screen has
  then, never by a picture, which may be a menu over content that was refused.
  Also `screen`, which
  finds a plugin's screen in the page or in its frame, `fakeApp`, which
  stands in for a plugin's backend so nothing pressed is kept, `offerView`,
  which shows a view its plugin leaves out until it's set up,
  `closeSession` and `withSessionsFull`, for a viewer that opens as a
  session, and `needsPlugin`, which skips a test on a stack not running its plugin
  (verify runs a few).
- `@palantarr/manager-e2e` (`crates/manager/e2e`): the tests every
  manager's screens share, as the managers share `crates/manager`.

A crate's `e2e/` with a `package.json` is a package: `run.sh` links each
in under its name. A plugin in a repository of its own depends on them as
it depends on the SDK.

One spec per screen (`<screen>.spec.mjs`), its selectors in a module beside
it (`<screen>.selectors.mjs`): roles and visible text first, a `data-testid`
where nothing else holds still.

A browser test is for what a person would notice, or what guards data, access
or something that can't be undone, and what no faster test covers. A
`test.fixme` is one of those not written yet: never a list of everything a
screen does, for each shows as skipped in every run.

## Users

The local stacks' Dex users: `admin@example.com` (an admin) and
`user@example.com`, both `password` (`deploy/helm/palantarr/ci/minikube-values.yaml`).
Another stack's are given as `E2E_ADMIN_EMAIL`, `E2E_ADMIN_PASSWORD`,
`E2E_USER_EMAIL` and `E2E_USER_PASSWORD`.

Setup needs the app around the page, so its specs, and the invites', put a
stand-in for it there (`specs/device.stand-in.mjs`): the device's endpoint,
finding only the stack's own server. Their steps
(`specs/setup.steps.mjs`) are the ones the installed app is driven by.

## The installed app

```sh
ANDROID_ACCEPT_LICENSES=yes ./palantarr.sh android
PALANTARR_TAG=main ./palantarr.sh android-e2e
./palantarr.sh android-e2e --grep setup_opens_the_app
```

Drives the APK's own WebView on an emulator (`ANDROID_HOME`'s, as
`android-run`), with a throwaway Compose stack beside it, first with no
login and then with its login overlay. The images are `PALANTARR_TAG`'s
(`main`), pulled, or built by `./palantarr.sh build`. The device knows the
server as `localhost:8080`: the tests hold that port on this machine
(`E2E_PORT` names another, except on Linux) and pass it on, and close it to
take the server away.

The journeys are in `tests/e2e/app/journeys`. Each starts with the app's
data cleared, so it runs on an emulator only. A failure keeps each start's
trace, the screen and the device's log in `tests/e2e/results/android`. The
server keeps its data for the whole run, so a journey that reads on in a book
runs out of pages under `--repeat-each`. An emulator that freezes (its log has
`watchdog: Blocked in`) fails whatever is running: restart it.

- `PALANTARR_EMULATOR_GPU` is the emulator's `-gpu` (`host`), for a machine
  without a GPU (`software`).
- `E2E_OPEN_SERVER` and `E2E_LOGIN_SERVER` (`host:port`) use a server that's
  already up.

`.github/workflows/android-e2e.yml` runs it on demand.

```sh
PALANTARR_TAG=main ./palantarr.sh windows-e2e
```

The same journeys in the app's own window, on Windows: the executable built
here, driven by its WebView's debugging port (`tests/e2e/app/windows.mjs`).
A window opens and closes for each start. The tests run in the container, so
`windows-host.mjs` starts and closes the app on the machine for them, its data
in a temporary folder of its own; an app installed there is never touched.
Port 8080 must be free. Each journey closes the window as its user would, and
fails if the app is still running after it.

Each device has journeys of its own: `phone.spec.mjs` (the status bar, the
lock screen), `window.spec.mjs`. On Linux, `./palantarr.sh linux` opens the
package's window and goes through setup
([starts.sh](../../../desktop/linux/starts.sh)).

## The demo

```sh
./palantarr.sh demo                      # build what it opens, then its specs
node .github/scripts/demo-media.mjs      # what it opens, alone
```

`tests/e2e/demo` holds the static demo (`app.html?demo=1`), served as GitHub
Pages serves it (`tests/e2e/serve-demo.mjs`: under a path, byte ranges, no
preflight): a title of each media type opened in its viewer, and what a
visitor changes, theirs for the visit. Needs no stack, and isn't part of
`verify`, `e2e` or `check`; `pages.yml` runs it before it publishes, so a
demo that fails it is never put up.

`whole.spec.mjs` opens every screen, a title of each kind, Settings and a
plugin's settings at a desktop's, a small window's and a phone's size, and
fails naming each button, link or field its container cuts off
(`tests/e2e/cut.mjs`: `cutOff(page)`, `cutAtSizes(page)`, for any other spec
too). What scrolls, and text shortened with an ellipsis, isn't cut, but for
the words of a static list row that doesn't open. On a real
stack `screens.spec.mjs` does the same, with every installed plugin's
settings, so `verify` holds to it. `frame-height.spec.mjs` holds
a plugin's frame to its content's height, in a hidden tab too.

What it opens is `.github/demo-media.json`: each file's source (an address, or
a `path` here), pinned by size and checksum, its licence, the page saying so
and the credit shown with the title. `demo-media.mjs` fetches, cuts and packs them into
`web/assets/demo/media`, never committed; `pages.yml` runs it for the site.
Without it, the demo opens nothing and its console says why.

A session needs a server, so an item with a `recording` shows one in the
session player, whichever viewer opens it: the player says it's a recording,
and what a real one `needs`. `recordSession` (`@palantarr/e2e/recording`)
records any plugin's: its pictures and sound as the player was sent them, for
ffmpeg to make a clip of; a plugin's is taken by its
`plugins/<name>/e2e/recording.capture.mjs`, and kept in `.github/demo-media`.

`web/lib/demo.js` answers in the server's place: the fixtures in
`web/assets/demo`, what a visitor changes in them kept in the tab's session
storage, and a plugin's own behaviour in `web/assets/demo/stand-ins`. A write
none of them takes says it needs a server.

## Screenshots

```sh
./palantarr.sh screenshots
```

Captures `docs/assets/screenshots/*.png` (copying `home.png` to
`assets/screenshot.png`) and `registry/screenshots/*.png` (for plugin store
listings) at 1920x1080 in dark mode against the static demo
(`app.html?demo=1`) and the media it opens, served inside the same Playwright
container. It runs on its own config
(`tests/e2e/screenshots/playwright.config.mjs`) and never runs as part of
`verify`, `e2e` or `check`.

```sh
./palantarr.sh own-managers --pictures    # and films-and-tv, family-reading, second-device
./palantarr.sh listings
```

Captures the listings' pictures the demo can't: a
[scenario](e2e-tests.md#a-second-device) runs until there's something to show, takes its folder's
`pictures.spec.mjs` and stops; `listings` runs the plugins no scenario has.
Each names its files as `registry/index.yaml` does. Look at a picture before
committing it: open, public-domain or made-up titles only. The demo's art in
them is credited in its plugins' pages
([films and music](../../../plugins/demo-films-music/docs/README.md),
[comics](../../../plugins/demo-manga-comics/docs/README.md),
[games](../../../plugins/demo-games/docs/README.md),
[books](../../../plugins/demo-books/docs/README.md)).

A plugin that needs an upstream is shown by a capture in its own folder,
`plugins/<name>/e2e/listing.capture.mjs`. It gives the plugin's settings, what
its upstream answers (those its tests recorded, or made up in their shape), and
the pictures to take: its titles, a search, a view, a Home widget. The kit
(`@palantarr/e2e/listing`, `crates/sdk/e2e/listing.mjs`) answers as the
upstream; nothing goes to the internet but the files a plugin fetches once approved. `./palantarr.sh listings <name>` takes
one plugin's. A plugin with only settings to show is shown by them, and has no
capture unless they need an upstream's answers.

A capture approves what the plugins there ask for, as an admin would, then
waits until the Doctor minds nothing, and refuses to take a picture
while it does, saying what. So the stack has what its plugins need: a volume
for media, the plugins a capture's first lines name (`// Beside: <name>`), and
a provider of each capability it `needs`, set up as
`tests/e2e/listings/providers.mjs` says.

A listing's picture (`@palantarr/e2e/still`) of a page whose content ends in
its top half is cut to that content, without the sidebar, and one of a page
that runs on below to its last whole row; any other is the whole page. A
plugin's frame is waited for until it's as tall as what's in it.

A plugin with a view, a library or a Home widget has a picture of it, with its
`kind` (`view`, `widget`): `.github/scripts/listing-pictures.mjs`, in the check,
says which don't, and its baseline only shrinks.

```sh
./palantarr.sh android-e2e --guide
```

Captures the guides' phone pictures, `docs/assets/screenshots/phone-*.png`,
from the installed app on the journeys' steps, in dark mode with the demo
titles only. Its config is its own (`tests/e2e/app/guide.config.mjs`),
so no test run writes a picture. `E2E_GUIDE_DIR` is another folder in the
checkout to write to.
