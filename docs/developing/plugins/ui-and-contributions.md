# Views, screens and docs

Part of [The plugin contract](contract.md) and the [documentation](../../README.md).

## Views, slots and fills

Besides media types, a manifest may declare UI contributions (every
field, typed, in the [reference](reference.md#manifest)):

| Field | What |
|---|---|
| `views` | A sidebar entry and the screen behind it: `id`, `label`, `icon`, `section` (`main`, `activity`, `admin`; `activity` renders as a collapsible "Activity" group between `main` and `admin`; unknown values fall back to `main`), `order`, `ui`, `needs`, `by_media_type` (the sidebar lists under it each media type whose `services` (`GET /api/v1/media-types`) include one it `reads`, every type if it names none, each opening it with `type=<id>`), `unlisted` (no sidebar entry: reached by its route), `search_results` (it shows results for `q`: the app's search box opens it for "View all results"), `plugins_page` (it's the app's Plugins page: the sidebar's Plugins entry opens it; without one, the app shows its own plugin table) |
| `slots` | Places in the plugin's own screens that other plugins fill: `id` (`<plugin id>.<name>`), `label`, `accepts` (fill kinds) |
| `fills` | Contributions to a slot: `id`, `slot`, `label`, `order`, `content`, `needs`, `media_types` (an `item.*` fill's: see below) |
| `docs` | Markdown guides served under `/v1/docs/`: `id`, `label`, `path`, `section` (`operating` \| `administering`), `blurb`, `needs` |
| `connect` | The https origins its screens fetch from (`https://host[:port]`). Allowed to a framed screen only when the plugin is signed; an in-app screen isn't held to it |
| `viewers` | Ways to open an item's files (a reader, a player, a link elsewhere): `id`, `label`, `verb`, `accepts`, `open`, `needs`, `input`, `check`, `threads`. See [Viewers](#viewers) |
| `prompts` | Starter prompts for an assistant (a plugin offering `llm`, such as the [assistant plugin](../../../plugins/llm/docs/README.md)): `id`, `label`, `prompt`, `media_type`, `needs`. Unused without one |

The shell puts a view where its manifest says (its section and order): it
never groups views by plugin on its own. A demo plugin's labels say "demo".

`needs` names a permission (`request`, `approve_requests`, ...: see
[Security](../../administering/security.md)): a user without it doesn't get
the view or fill.

### Shell slots

| Slot | Takes |
|---|---|
| `home.widget` | `stat`, `stats`, `list`, `component` |
| `settings.section` | `component` |
| `item.panel` | `list`, `component` |
| `item.action` | `component` |
| `item.row_action` | `component`: on an item's row, where a screen places it (`host.slot`) |
| `tag.action` | `component`: on a tag (`prefix:value`) a screen shows, where it places it (`host.slot`); its context `{ prefix, value }` |
| `plugins.badge` | `stat`: a count or badge shown beside **Plugins** in the sidebar (e.g. available updates) |
| `doctor.panel` | `component`: a panel at the top of the **Doctor** page (e.g. the assistant's explanation of failing checks) |

### Fill content kinds

| `kind` | Drawn by | Data |
|---|---|---|
| `stat` | the shell | `GET /v1/fills/{id}` → `{"kind": "stat", "value", "caption", "tone", "link"}` |
| `stats` | the shell, a tile each | `GET /v1/fills/{id}` → `{"kind": "stats", "items": [{"label", "value", "caption", "tone", "link", "icon"}]}` |
| `list` | the shell | `GET /v1/fills/{id}` → `{"kind": "list", "items": [{"title", "subtitle", "image", "link", "at"}]}` (`at`: when, if dated) |
| `component` | the plugin | `ui`: its web component |

A fill in an `item.*` slot is for the items of its `media_types`, or of
every type with `["*"]`; without them, its plugin's own media types. A plugin
of no media type names them, or the server refuses its manifest. The shell
draws it only for an item of those types. It gets the item: `plugin`,
`media_type`, `item_id`, `title`, `image`, `in_library` (as the query, or a
component's `context`). Of a title several plugins have, a fill gets its own
plugin's copy if there is one, else the copy the title is shown by. The app fetches a fill's data through the server
(`GET /api/v1/fills/{plugin}/{id}`), which calls the plugin for the signed-in
user.

A `ui` is a web component: `module`, an ES module under the plugin's
`/v1/ui/`, and `element`, the custom element it defines.

The server merges every plugin's contributions in display order
(`GET /api/v1/contributions`), each `item.*` fill with its `media_types`
resolved. A fill appears once its slot's owner is live. A plugin not set up
(a required setting, or all of a required group, unset) adds no view, fill,
dataset or report until it is, and the server doesn't ask it for a fill's or
a dataset's data; its docs stay listed.

A screen draws within the scope it was opened in, and never past it: a view
for a type holds that type, the inspector holds its item's (within the scope
it was opened from), and every screen, fill and slot drawn inside them is
held to it (`mediaType`, `slot`, `showItem`). Home, an untyped view and the
admin pages hold every type.

```json
"views": [{ "id": "calendar", "label": "Calendar", "order": 20,
            "ui": { "module": "calendar.js", "element": "palantarr-calendar" } }],
"fills": [{ "id": "open-requests", "slot": "home.widget", "label": "Open requests",
            "content": { "kind": "stat" } }]
```

## A plugin's screens

A view and a `component` fill are web components the plugin serves:

| Plugin endpoint | Serves |
|---|---|
| `GET /v1/ui/{path}` | its UI files; the app gets them from `/api/v1/plugins/{id}/ui/{path}` |
| `GET`, `POST /v1/app/{path}` | its screens' calls to its backend, for the user (with their grant); the app reaches it at `/api/v1/plugins/{id}/app/{path}` |

A screen is one ES module file. It runs in a sandboxed frame with no
network, or in the app when the plugin is signed (verified at install), an
admin set it so, or `PALANTARR_IN_APP_PLUGINS` names it (see
[Security](../../administering/security.md#plugins)). A locally built image
is unsigned, so its screens run framed. So do all screens shown on a
device [following the server](../../administering/configuration.md#following-a-server)
the plugin runs on: there the merged views are that server's, and a call
fails with why while it can't be reached. Either way a screen reaches the app through its element's `this.palantarr`, the
host API:

| Name | Description |
|---|---|
| `version` | Host API version (`1`) |
| `user` | `{ id, name }` |
| `branding` | The deployment's branding: `{ app_name, has_custom_logo, logo_url, logo_animation, default_theme }` |
| `doctor` | Whether the user may open the Doctor (`manage_plugins`), where `unanswered` sends them |
| `context` | In an `item.*` slot: `{ plugin, media_type, item_id, title, image, in_library, external_ids, sources, variants, releases }` (`sources`: the title's copies in other plugins, `{ plugin, item_id }`; `releases`: the names of the releases its files came from) |
| `params` | In a view: its route's other parameters (`#view?plugin=&id=&open=x` → `{ open: 'x' }`) |
| `mediaType` | The one media type the screen is for (a view opened for a type, a fill in an `item.*` slot), or `null`. The merged views below then answer that type only, whatever the screen asks: it can't reach another type's plugins |
| `calendar(start, end, mediaType)`, `search(q, mediaType)`, `mediaTypes()` | The merged views |
| `pluginNames()` | The live plugins' names, by id |
| `userTags()` | The signed-in user's own tags (the `tag` field's, theirs), each once: `{ tags }` |
| `libraryPage(query)` | The merged library a page at a time: `{ fields, rows, total, offset, limit, facets, failures }`; `query`: `media_types`, `plugins` (comma-separated), `q` (words, and `<field>:<value>` terms: `genre:horror`), `have` (`yes`/`no`), `filter.<field>`, `shelf` (`in_progress`, `finished` or `added`: the latest first unless `sort` is given; the first two's rows with the user's `progress`), `sort`, `dir`, `group`, `limit`, `offset`; `key` (`<plugin>:<media_type>:<id>`) for one item |
| `call(method, path, { query, body })` | Its own `/v1/app/{path}`, by `GET` or `POST`. The host encodes each of `path`'s segments: give them as they are, not encoded |
| `toast(message, isError)` | Shows a toast notification |
| `navigate(route)` | Navigates to an app hash route, e.g. `#view?plugin=search&id=search`, `#home`, or `#view?reads=library&type=<id>`: whichever view browses the library, naming no plugin (`View::link_reading` in Rust) |
| `showEntry(entry)` | Opens a calendar entry in the app's inspector |
| `showItem(item)` | Opens an item (library item or search result) in the app's inspector, within the screen's scope |
| `openItem(item)` | Opens a library item in the viewer the device opens its media type in first, where the user got to; in the inspector when none can |
| `shelves()`, `saveShelves(list)` | The user's own shelves for the screen's media type (for a screen of no type, those over every one), in their order: `{ id, media_type, label, q, owned, filters }`, and `types`, `plugin` or `shelf` where set; saving takes the whole list. The sidebar links a type's under it, opening the view with `shelf=<id>` |
| `showPlugin(id, { settings })` | Opens a live plugin's details and settings in the app's inspector; with `settings: true`, its settings first, as after installing. Answers whether the plugin is registered |
| `storage(name)` | One value this browser keeps for the plugin and the signed-in user, `{ get, set, getJson, setJson }` (a null set removes it); another user on the same browser has their own. In a frame too: 50 values of up to 64 KiB, read as they were when it started and as it sets them. |
| `el(tag, attrs, children)` | Creates an element: `class`, `text`, `html`, `on<event>`, a boolean as its property, `value` after the children; null or false is left out. The app's own helper, in a frame too |
| `bytes(n)` | A byte size as the server writes one (`2 KiB`, `1.3 MiB`); empty for none. In a frame too |
| `fieldText(field, value)` | A field's value as text by its declared kind: a list comma-joined, a rating to one place; empty for none. In a frame too |
| `picture(src, { of, instead, cover, ...attrs })` | Art (an item's `image`) as an `<img>` with `attrs`. With `cover: true` it's whole in a 2:3 place whatever its own shape, or in one of the width over height given: the place's width is the element's, or `--w` where that isn't `100%`. Where there's none, or it doesn't load, what `instead()` gives (a node; nothing when left out), and one that failed is logged as `of`'s. Draw all art by it. In a frame too |
| `itemRow(item, { icon, meta, open, action })` | An item (a search result, a library item) as one of the app's rows: its picture (else `icon`), title, subtitle, `meta`, an In library tag and `action`; `open(item)` on a click or Enter. In a frame too |
| `typeColour(id)` | A media type's colour, the same everywhere for the same id. In a frame too |
| `localDay(date)` | A date's day in the local calendar, `YYYY-MM-DD`. In a frame too |
| `svgEl(tag, attrs)` | An SVG element with `attrs` set. In a frame too |
| `sameTitle(item, kept)` | Whether what's kept on one copy of a title (`{ plugin, media_type, item_id, external_ids }`) is of `item` (the `context`, or a library item): any plugin's copy of it, or one sharing an external id. Keep the `external_ids` with what a user keeps on a title, and match it by this, never by plugin and id alone: which copy is shown changes as plugins come and go. In a frame too |
| `queryTerms(q, fields)`, `termText(term)`, `typedTerms(text, fields)` | `libraryPage`'s `q` as the server reads it: its terms (`{ field, value }`, a declared filterable field's id) and other `words`; a term written back (`author:"Ana Bell"`); and what's typed in a search box, its whole terms taken out (`{ terms, rest, word }`, `word` the one being typed). In a frame too |
| `suggest(input, options, pick)` | `input` as a combobox: `options(input)` (`{ label, hint }`) listed as it's typed in or on ArrowDown, picked (`pick(option)`) by the arrows and Enter or a click, closed by Escape; the input and its list, to place. In a frame too |
| `held(handler)` | A `click`'s or `submit`'s handler, held while the promise it returned is unsettled, so two presses make one change. `el` holds its `onclick` and `onsubmit` already: have a handler that changes something return its work. In a frame too |
| `copyText(text)` | Copies `text`, over plain http too; rejects when the browser doesn't allow it. In a frame too |
| `permissionLabel(permission)` | A plugin permission in words, as the app's plugin details say it. In a frame too |
| `installLabel(kind)` | How a plugin is installed (`install.kind`) in words; `Own service` for none known. In a frame too |
| `unanswered(failures, name)` | A merged view's `failures` as one notice ("2 sources didn't answer: A, B."), by `name(id)` if given, linking the Doctor for those who manage plugins (`doctor`); one whose `kind` is `timed_out` as "A took too long."; `limited` as "A is limiting requests; trying again after <time>."; `refused` as "A refused palantarr's credentials" and `not_set_up` as "A isn't set up yet", each with a **Settings** button for those who manage plugins and "an admin ..." for anyone else. Null for none. Errors stay in the Doctor. In a frame too |
| `slot(id, context)` | In-app only: renders a shell slot's fills for `context` (an item, of a type the screen's scope holds) and returns an element to place |
| `module(path)` | Imports another of the plugin's own UI modules (e.g. `draw.js`) once and returns its exports: code its screens share, or a large library loaded only when it's used |
| `moduleSource(path)` | That module's text, which a frame's `module(path)` imports |
| `uiBytes(path, onProgress)` | One of the plugin's own static UI files under `/v1/ui/` (e.g. a wasm core), as `{ bytes, content_type }`, with `onProgress(loaded, total)` as it arrives (`total` 0 when unknown). In a frame too |
| `image(path)` | A plugin's image (`/api/v1/plugins/<id>/images/...`) as a Blob: its own plugin's, or one the core gave the screen (in a merged view's answer or the shell's `context`), never one only its route `params` or its own backend's answers name; any other is refused. A frame's own requests go without the login, so in a frame an `<img>` pointing there gets it this way, as a `blob:` URL, by itself |
| `following({ look })` | On a device whose server follows another: `{ server, pending, uncounted, last_synced, error }`, `pending` how many of the plugin's own changes for the user aren't on that server yet (`uncounted`: there may be more), `error` why the last pass stopped short. `null` where none is followed. With `look`, once the device has read that server's library and its copies of what's kept offline again: for a **Sync now** the user pressed |
| `confirm(text)` | Asks in the app's dialog, titled with the plugin's id: `true` for OK, `false` for Cancel, Escape or a click outside |
| `prompt(text, value)` | Asks for text in the app's dialog, starting as `value`: the answer, or `null` when cancelled |
| `download(name, data, type)` | Saves `data` (text or a Blob) as the file `name` (its last part, made safe), of MIME `type` (else the Blob's): whether it was. A framed screen's is asked of the user first |
| `pinToHome({ widget, title, parameters, w, h })` | Pins one of the plugin's own home widgets to the user's home (another plugin's is refused) |
| `refresh()` | In the app only: reads plugins, media types and contributions again (after installing a plugin, say) |
| `refreshStyles()` | Applies the `shell.style` fills' stylesheets again, after the screen changed what one serves |
| `itemAssets()` | In an item's context (a viewer): the item's files, `{ id, filename, content_type, size, role }` |
| `assetGrantUrl(assetId)` | In an item's context: `{ url, expires_in }`, a short-lived address for one of its files that needs no login, for a frame (Range works) |
| `itemProgress()`, `saveItemProgress(update)` | In an item's context: the user's progress through it, kept by the server and merged with the plugins keeping it on their account, and saving it to all of those (`{ position, cursor, finished }`; `position` 0 to 1) |
| `injectStyle(id, css)` | The screen's own stylesheet, put in the head once under `id`. In a frame too |
| `viewerLoading(step)` | A viewer's loading view (`{ node, update(step, loaded, total) }`: its step and bytes). In a frame too |
| `failed(message, error, retry)` | Any screen's failure: logged, and shown as `message` with its reason and a Retry calling `retry` (none without one). In a frame too |
| `watcher({ waiting, done })` | Watches what a screen waits for: `watch(what, promise)` answers as the promise does; one unsettled past ten seconds is logged by name as `waiting`, and `onChange(fn)` is told those still waited for, `[{ what, since }]`, as they change. The app's own requests are watched already. In a frame too |
| `readWithProgress(response, onProgress)`, `fetchWithProgress(url, onProgress, init)` | A body's bytes, read with `onProgress(loaded, total)` after each chunk. In a frame too |
| `fetchStart(url, count)` | A file's first `count` bytes (or all of a shorter one), and no more read, to tell what it is before fetching it. In a frame too |
| `progressSaver(save, notify)` | Saves progress through `save` without interrupting: a failure logged, and told once per run of failures. In a frame too |
| `savedProgress(read, retry)` | The saved place through `read` (`itemProgress`), as `{ items, saving, notice }`: one that can't be read is logged, gives no items and `saving` false (save nothing over it), and a `notice` with a Retry calling `retry` to show above the viewer. In a frame too |
| `readAll(reads, retry)` | Reads beside a screen's own (media types, plugin names, ...), `{ name: [promise, fallback] }`, settled together: `{ values, failed, notice }`, each value or its fallback when it failed, logged, and a `notice` naming what failed with a Retry calling `retry` (null when none did). Never `.catch(() => fallback)`: a web test refuses it. In a frame too |

A frame's sandbox allows scripts only: the browser's `confirm()`,
`prompt()`, `alert()` and download links do nothing in it, so a screen uses
the host's (a web test holds every plugin screen to it). One dialog shows at
a time; asking another answers the open one as cancelled.

A test of a plugin's screen imports nothing from `web/`: the plugin's folder
moves to a repository without it. Pass the code under test the helpers it
takes, each written in the test as the table has it
(`plugins/palantarr-reader/tests/zip.test.mjs` has a `readWithProgress`). For
a plugin that can move, `.github/scripts/tests/lift-plugin.test.mjs` checks it.

Calls return promises. The frame gets the app's colours as CSS variables
(`--fg-primary`, `--bg-surface`, `--accent-primary`, `--border`, ...), sent
again with its colour scheme when the app's theme changes, and the
app's stylesheets, and sizes itself to its content. A screen names classes, the
app's (`web/linear.css`'s helpers: `flex`, `gap-8`, `text-sm`, `mt-6`, ...) or
its own in a `<style>` it adds, and keeps an inline style only for a value it
computes.

In Rust: `Plugin::ui_file` (`UiFile::module(include_str!(...))`) and
`Plugin::app`. The [Demo books plugin](../../../plugins/demo-books/docs/README.md)'s Book
notes view is an example.

## Viewers

A viewer opens an item: a reader, a player, an emulator, or a link to
another app. An item lists its files' content types in `asset_types`; a
viewer whose `accepts` matches one (exactly, or `type/*`) is offered on it,
as one button named by its `verb` (`read`, `play`, `launch`). With several,
they're tried in the order the user keeps on that device (a picker beside the
button puts one first), for the first of the item's types a viewer names, else
for its media type; without one, the best at opening it first (`fits`). `needs` is a permission, as a
view's is. Its `open` is one of:

- `{"kind": "link"}`: the app asks the server, which checks the policies
  on the item, then the plugin's `GET /v1/open/{viewer}?item=<id>`; the
  plugin answers `{url}`, an `http:` or `https:` address the app opens. It
  is offered only on items its own plugin has (theirs, or a source's), and
  with `accepts` of `*/*` on every one. In Rust: `Viewer::link` and
  `Plugin::open_viewer`.
- `{"kind": "component", "module": "…", "element": "…"}`: a web component under the
  plugin's `/v1/ui/`, as a screen is, in an overlay that can float as a
  miniplayer or dock to the bottom bar. A title several plugins hold offers it
  once for each copy it can open (`sources[].asset_types`): its item is the
  copy picked, and its progress the title's. It runs framed or in the app as the
  plugin's screens do.
- `{"kind": "session"}`: the app's own player, showing a program the plugin
  runs ([Sessions](sessions.md)). It overlays as a component does, always
  framed.

`input` is `shared` (the default) or `captured`: a captured viewer (a
game) takes the keys and gamepad while it's open full. The app's arrow,
Back and pad navigation stand aside, and Esc no longer closes it: holding
Esc does, or a pad's Select and Start together.

`check` names one of the plugin's declared `checks` that says whether the
viewer can open items now (a program installed, a host up): the app asks
the server (`GET /api/v1/viewers/{plugin}/{viewer}/available`), which asks
the plugin's `GET /v1/checks/{id}?types=a,b` with the types of the item to
open (`Plugin::check_for`), so a viewer of many kinds can say no to one of
them; the Doctor asks it of none. One failing is skipped for the next in
the user's order, its `message` shown as what's missing, so it should say
what to do. A viewer with no `check` is always tried. Several instances of
one plugin (several hosts) are separate viewers, ordered alike.

`fits` says how well it opens any of its `accepts`:

```json
"accepts": ["type/a", "tag:b", "tag:c"],
"fits": { "type/a": { "is": "well" }, "tag:b": { "is": "partly", "why": "in-game saves aren't kept" } }
```

- `well`: every one you tried opened, with nothing known to be missing;
- `partly`: some did, or something is missing, and `why` must say what;
- `untried`: it should, and nobody has. Also what no entry means.

The words mean the same in every plugin, so say what you saw. An item of
several types takes the best. It only sorts and says (`why`, in a few words,
is shown where the user chooses): no viewer is hidden, and the user's order
comes first.

`threads: true` is for a component whose code shares memory between workers
(WebAssembly with threads). An admin approves it (`threads.<viewer>`), and it
opens only over https in a browser that gives its frame a process of its own
(Chromium on a computer); elsewhere it's passed over for the next, saying why.
It's framed whatever its plugin's trust. Leave a viewer without threads beside
it for what doesn't need them
([Security](../../administering/security.md#plugins)).

A component viewer gets the item as `context` (with its `subtitle`,
`overview`, `fields`, `parts`, `files` and `asset_types`), and through the host API:

- its files: `itemAssets()`, the item's plugin's
  `GET /v1/assets/{media_type}/{id}` (`assets` in its `offers`), and
  `assetGrantUrl(id)`, a short-lived address for one that needs no login,
  which a frame streams from (`<video>`, `<audio>`, Range fetches);
- the user's place: `itemProgress()`, merged from the plugins offering
  `progress` for its media type on their account, and
  `saveItemProgress(update)`, sent to every such one offering `progress.write` ([Endpoints](contract.md#endpoints));
  `savedProgress` and `progressSaver` wrap them so that a failure is shown
  and logged, and a place that couldn't be read isn't saved over;
- its loading and failures: `viewerLoading`, `failed`,
  `fetchWithProgress`.

As it's closed, its element gets a `palantarr:closing` event first:
`event.detail.waitUntil(promise)` keeps it open until the promise settles
(at most 15 s, then it's closed anyway, said), and one resolving to `false`
holds it open: the viewer says why, and how to try again.

A viewer's frame allows more than other screens' (see **Viewer frames** in
[Security](../../administering/security.md#plugins)).

## Ready-made frontends

A plugin can declare custom frontends (`frontends`,
[PremadeFrontend](reference.md#premadefrontend)) for an admin to enable in one
click: the views and widgets it shows, its own or another plugin's by id, the
`media_types` it's limited to, `large` controls, and the offline rules
(`keep`) a device starts with. A plugin named there and not installed leaves
its screens out.

## Plugin documentation

Every plugin ships two guides in `plugins/<id>/docs/` and declares them in
`manifest.docs` (`Doc { id, label, path, section, blurb, needs }`), one per
`section`; CI fails a plugin without both (`.github/scripts/plugin-docs.mjs`):

- `operating` — a friendly, non-technical user guide shown under **Operating → Plugins** (e.g. `operating.md`).
- `administering` — an operator/admin setup and settings guide shown under **Administering → Managing plugins** (e.g. `README.md`, typically gated with `needs: "manage_plugins"`).

The server merges live plugins' `docs` into `GET /api/v1/contributions`
(filtered by `needs`) and proxies files through the app port:

| Plugin endpoint | Serves |
|---|---|
| `GET /v1/docs/{path}` | its markdown guides and embedded images; the app fetches them from `/api/v1/plugins/{id}/docs/{path}` |

Only safe documentation content types (`text/markdown`, `text/plain`, and
images) pass through as declared; anything else (such as HTML) is downgraded
to `application/octet-stream` with `X-Content-Type-Options: nosniff`. The
in-app documentation viewer lists installed plugins' guides in the matching
submenu while the plugin is running.

In Rust: `Doc::operating(label, blurb)` and `Doc::administering(label, blurb)`
in `manifest()`, and `palantarr_sdk::guides!();` in `impl Plugin` to serve
`docs/operating.md` and `docs/README.md`.

## Configurable Home widgets

Any `home.widget` fill can opt into grid sizing, per-instance parameters, and
the dashboard's shared time range (all additive on `Fill`):

- `size`: `WidgetSize { w, h, min_w, min_h, max_w, max_h }` on a 12-column grid
  (`WidgetSize::new(6, 4).min(3, 2)`).
- `parameters`: `Vec<WidgetParam>` (`text`, `number`, `boolean`, `select`) so
  users can place the same widget multiple times with different configurations.
  Parameter values are forwarded to declarative fills as `param.<id>` query
  parameters (read via `FillContext::param("id")`) and to component widgets in
  `this.palantarr.params`. A `select` whose choices the plugin learns as it
  runs names a path in its own app (`.options_from("report-options")`, a
  `GET` answering `[ParamOption]`, each in an optional `group`); one the
  widget can't do without is `.required()`, and a Home made automatically
  leaves the widget out.
- `uses_time_range`: when `true`, the Home toolbar's shared window (e.g. `7d`,
  `14d`, `30d`, `90d`) is forwarded as `FillContext::time_range` and
  `this.palantarr.params.time_range` (widgets may override it via their own
  parameters).
- **Pin to Home:** Any plugin screen can call
  `this.palantarr.pinToHome({ widget, title, parameters, w, h })` to append one
  of its own `home.widget` fills to the user's Home layout.
