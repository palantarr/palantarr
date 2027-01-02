# Server API reference

Part of the [documentation](../../README.md). What the server sends its own
UI and takes from it, beside the plugin contract: branding, frontends,
jobs, providers and broker grants. Plugins never see these (their
types are in the [contract reference](../plugins/reference.md)), so an
admin screen can change without a contract version. Generated from
`crates/api` (`tests/reference.rs`); a field that isn't required may be
left out. A write with a field the server doesn't know is refused (422),
naming it.

Don't edit this page: change the types, then run
`PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test reference`.

[BrandingUpdate](#brandingupdate) · [BrandingView](#brandingview) · [BringCopy](#bringcopy) · [BringLine](#bringline) · [BrokerGrantsView](#brokergrantsview) · [Brought](#brought) · [CellFrom](#cellfrom) · [ChangeStorage](#changestorage) · [CopyFailure](#copyfailure) · [CopyForm](#copyform) · [CopyOptions](#copyoptions) · [CopyStep](#copystep) · [CopyWhen](#copywhen) · [CustomFrontend](#customfrontend) · [CustomFrontendUpdate](#customfrontendupdate) · [DataPart](#datapart) · [DeviceModule](#devicemodule) · [DeviceModules](#devicemodules) · [DispatchMode](#dispatchmode) · [FailingStorage](#failingstorage) · [Failure](#failure) · [FailureKind](#failurekind) · [Field](#field) · [FieldKind](#fieldkind) · [FieldOption](#fieldoption) · [FileSetView](#filesetview) · [FilesGo](#filesgo) · [FillContent](#fillcontent) · [FillFromPlugin](#fillfromplugin) · [Fit](#fit) · [FollowedServer](#followedserver) · [FollowedUser](#followeduser) · [FrontendBootstrap](#frontendbootstrap) · [FrontendBrandingOverride](#frontendbrandingoverride) · [FrontendViewRef](#frontendviewref) · [FrontendWidgetRef](#frontendwidgetref) · [GroupFrontendLock](#groupfrontendlock) · [ItemFromPlugin](#itemfromplugin) · [JobRunDetails](#jobrundetails) · [JobRunView](#jobrunview) · [JobsOverview](#jobsoverview) · [KeepProgress](#keepprogress) · [KeepRules](#keeprules) · [KeptCopies](#keptcopies) · [KeptCopy](#keptcopy) · [KeptItem](#keptitem) · [KeptItems](#keptitems) · [LeftOut](#leftout) · [LinkStorage](#linkstorage) · [LinkedStorage](#linkedstorage) · [LogoAnimation](#logoanimation) · [MediaAddressUpdate](#mediaaddressupdate) · [MediaAddressView](#mediaaddressview) · [MediaTypeView](#mediatypeview) · [MyData](#mydata) · [MyDataUpload](#mydataupload) · [NeedsServer](#needsserver) · [OnDevices](#ondevices) · [OpenSession](#opensession) · [OutOfReach](#outofreach) · [OwnStorages](#ownstorages) · [ParamKind](#paramkind) · [ParamOption](#paramoption) · [PassedOver](#passedover) · [PassedPlace](#passedplace) · [PluginGrantView](#plugingrantview) · [PluginSwitch](#pluginswitch) · [ProgramSource](#programsource) · [ProgressItem](#progressitem) · [ProviderPref](#providerpref) · [ProviderView](#providerview) · [RefusedPlace](#refusedplace) · [ReplacedPlugin](#replacedplugin) · [ReplacedPlugins](#replacedplugins) · [RequestedItems](#requesteditems) · [RuleAct](#ruleact) · [ScheduledJobView](#scheduledjobview) · [Section](#section) · [ServerCopy](#servercopy) · [SessionInputs](#sessioninputs) · [SessionOpened](#sessionopened) · [SessionPlace](#sessionplace) · [SessionSize](#sessionsize) · [Setting](#setting) · [SettingKind](#settingkind) · [SidebarGroupView](#sidebargroupview) · [StorageKind](#storagekind) · [StorageOffer](#storageoffer) · [StorageTrouble](#storagetrouble) · [SyncChange](#syncchange) · [SyncChanges](#syncchanges) · [SyncRun](#syncrun) · [SyncStatus](#syncstatus) · [SyncWrite](#syncwrite) · [SyncedSettings](#syncedsettings) · [TableColumn](#tablecolumn) · [TableRows](#tablerows) · [TaggedItem](#taggeditem) · [TakenPlugin](#takenplugin) · [TakenPlugins](#takenplugins) · [Ui](#ui) · [UserTable](#usertable) · [UserTags](#usertags) · [Variant](#variant) · [ViewFromPlugin](#viewfromplugin) · [ViewerFit](#viewerfit) · [ViewerInput](#viewerinput) · [ViewerOpen](#vieweropen) · [ViewerVerb](#viewerverb) · [WaitingFor](#waitingfor) · [WidgetParam](#widgetparam) · [WidgetSize](#widgetsize)

## BrandingUpdate

Admin update payload for `PUT /api/v1/branding`. Omitted fields are left
unchanged; an empty string clears `app_name`, `logo_data_url`, or `default_theme`.

| Field | Type | Required | Description |
|---|---|---|---|
| `app_name` | string (or null) |  | New instance name; `Some("")` clears to default (`"palantarr"`). |
| `clear_logo` | boolean |  | Explicit flag to remove the custom logo and restore the default. |
| `default_theme` | string (or null) |  | Default theme id (`"light"`, `"dark"`, `"system"`, or `"<plugin>:<fill_id>"`); `Some("")` clears to default. |
| `logo_animation` | [LogoAnimation](#logoanimation) (or null) |  | Instance-wide animation mode for the built-in palantarr logo. |
| `logo_data_url` | string (or null) |  | Validated `data:image/(png\|webp\|svg+xml);base64,...` or `http(s)://` logo; `Some("")` clears the custom logo. |

## BrandingView

Resolved instance branding returned by `GET /api/v1/branding` (fast boot).

| Field | Type | Required | Description |
|---|---|---|---|
| `app_name` | string | required | Display name for the instance (`PALANTARR_APP_NAME` → stored → `"palantarr"`). |
| `app_name_locked` | boolean | required | True when `PALANTARR_APP_NAME` locks the instance name. |
| `default_theme` | string (or null) |  | Optional instance-wide default theme id (`"light"`, `"dark"`, `"system"`, or `"<plugin>:<fill_id>"`). |
| `has_custom_logo` | boolean | required | True when a custom logo (via env or admin upload) replaces the default logo. |
| `logo_animation` | [LogoAnimation](#logoanimation) | required | Effective logo animation (`Off` whenever `has_custom_logo` is true). |
| `logo_locked` | boolean | required | True when `PALANTARR_APP_LOGO` locks the instance logo. |
| `logo_url` | string (or null) |  | URL to fetch the custom logo (`<img>` / favicon), or `None` for the built-in logo. |
| `stored_logo_animation` | [LogoAnimation](#logoanimation) | required | Configured logo animation preference (preserved if a custom logo is later removed). |

## BringCopy

`POST /api/v1/my-data/storage/{id}/bring`: brings one back.

| Field | Type | Required | Description |
|---|---|---|---|
| `copy` | string | required |  |

## BringLine

A line of `POST /api/v1/my-data/bring` and `/match` (NDJSON): how far
it is, then what came of it.

| Value | Description |
|---|---|
| { `done`: integer (uint64), `line`: `"step"`, `of`: integer (uint64), `step`: string } |  |
| { `line`: `"brought"` } |  |
| { `error`: string, `line`: `"failed"` } |  |

## BrokerGrantsView

`GET /api/v1/broker/grants` (UI port, admins): what the live plugins ask
for, and what's approved.

| Field | Type | Required | Description |
|---|---|---|---|
| `apps` | boolean |  | Whether its launcher starts apps, by intent, rather than programs at paths (the Android app's): each program is the app it declares. |
| `grants` | list of [PluginGrantView](#plugingrantview) |  |  |
| `launcher` | boolean |  | Whether this server runs plugins' programs: only on the user's own machine (the desktop app's), so only there is one approved. |

## Brought

What came of bringing an archive back.

| Field | Type | Required | Description |
|---|---|---|---|
| `added` | integer (uint64) | required | Kept now. |
| `both` | integer (uint64) | required | Different here: both are kept. |
| `left_out` | list of [LeftOut](#leftout) | required |  |
| `there` | integer (uint64) | required | Here already, or something later is. |
| `waiting` | list of [WaitingFor](#waitingfor) | required |  |

## CellFrom

What's in a column: empty, for a title that has none.

| Value | Description |
|---|---|
| { `kind`: `"title"` } |  |
| { `kind`: `"id"`, `length`: integer (uint32) (or null), `scheme`: string } | Its id of a scheme (`Item::external_ids`). |
| { `field`: string, `kind`: `"field"` } | A field of its (`Item::fields`), a list's values with a comma between. |
| { `kind`: `"finished_at"`, `slashes`: boolean } | The day it was finished: `2026-03-01`. |
| { `finished`: string, `kind`: `"state"`, `started`: string } | One word for a title finished, another for one only started. |
| { `kind`: `"tags"` } | The user's tags on it, a comma between. |
| { `kind`: `"unknown"` } | One a newer SDK names: left empty. |

## ChangeStorage

`PATCH /api/v1/my-data/storage/{id}`: what's here is changed.

| Field | Type | Required | Description |
|---|---|---|---|
| `options` | [CopyOptions](#copyoptions) (or null) |  |  |
| `values` | object (or null) |  | All it's reached by, but for the secrets left out, which stay. |

## CopyFailure

Why the last copy wasn't made.

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) | required |  |
| `error` | string | required |  |
| `next` | string (date-time) (or null) |  | When it's tried again: none, only when asked. |
| `refused` | boolean | required | The sign-in was refused: only another one helps. |
| `since` | string (date-time) | required | When the first of those since the last copy failed. |

## CopyForm

What a copy is, there.

| Value | Description |
|---|---|
| `"files"` | A folder of ordinary files. |
| `"zip"` | The same, in one zip. |

## CopyOptions

When copies are made, how many days have one, and what each is.

| Field | Type | Required | Description |
|---|---|---|---|
| `form` | [CopyForm](#copyform) |  |  |
| `keep` | integer (uint32) |  | The last copy of each day is kept, of this many days that have one. |
| `leave_out` | list of string |  | What isn't in it, each a `DataPart`'s `id`. |
| `when` | [CopyWhen](#copywhen) |  |  |

## CopyStep

How far a copy is: `done` of `of` bytes, once that's known.

| Field | Type | Required | Description |
|---|---|---|---|
| `done` | integer (uint64) | required |  |
| `of` | integer (uint64) | required |  |
| `step` | string | required |  |

## CopyWhen

When a copy is made.

| Value | Description |
|---|---|
| `"daily"`, `"weekly"` |  |
| `"soon"` | Soon after something of theirs changes. |
| `"asked"` | Only when they ask. |

## CustomFrontend

One admin-configured custom frontend stored on the server.

| Field | Type | Required | Description |
|---|---|---|---|
| `allow_search` | boolean |  |  |
| `allowed_groups` | list of string |  | Groups allowed to open this frontend (empty means all signed-in users). |
| `branding` | [FrontendBrandingOverride](#frontendbrandingoverride) (or null) |  |  |
| `description` | string (or null) |  |  |
| `enabled` | boolean |  |  |
| `hide_sidebar` | boolean |  |  |
| `keep` | [KeepRules](#keeprules) (or null) |  | What a device starts by keeping offline (`palantarr_sdk::PremadeFrontend::keep`). |
| `large` | boolean |  | Large type and controls that never wait for a hover (`palantarr_sdk::PremadeFrontend::large`). |
| `media_types` | list of string |  | The media types it shows (`palantarr_sdk::PremadeFrontend::media_types`; none: all). |
| `name` | string | required |  |
| `public` | boolean |  | Opt-in unauthenticated public access at `/p/<slug>` and `/api/v1/public/frontends/<slug>/...`. Always `false` by default; requests execute strictly as a read-only `anonymous` principal. |
| `slug` | string | required |  |
| `source_plugin` | string (or null) |  |  |
| `source_premade_id` | string (or null) |  |  |
| `views` | list of [FrontendViewRef](#frontendviewref) |  |  |
| `widgets` | list of [FrontendWidgetRef](#frontendwidgetref) |  |  |

## CustomFrontendUpdate

Admin update payload for `PUT /api/v1/frontends/{slug}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `allow_search` | boolean (or null) |  |  |
| `allowed_groups` | list of string (or null) |  |  |
| `branding` | [FrontendBrandingOverride](#frontendbrandingoverride) (or null) |  |  |
| `description` | string (or null) |  |  |
| `enabled` | boolean (or null) |  |  |
| `hide_sidebar` | boolean (or null) |  |  |
| `keep` | [KeepRules](#keeprules) (or null) |  | Rules that keep nothing clear it. |
| `large` | boolean (or null) |  |  |
| `media_types` | list of string (or null) |  |  |
| `name` | string (or null) |  |  |
| `public` | boolean (or null) |  |  |
| `views` | list of [FrontendViewRef](#frontendviewref) (or null) |  |  |
| `widgets` | list of [FrontendWidgetRef](#frontendwidgetref) (or null) |  |  |

## DataPart

Something of theirs they may leave out of an archive, by its `id`: as
`?leave_out=` of `GET /api/v1/my-data/archive` has it, ids with a comma
between, and the `leave_out` of a link's options.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required | `<plugin>/<collection>`, or the server's own (`@places`); the plugin's id alone leaves out all it keeps, now or later. |
| `label` | string | required | What it is, as they call it. |
| `plugin` | string (or null) |  | The plugin that keeps it, as it's called. |
| `things` | integer (uint64) | required | How many things it is. |

## DeviceModule

One plugin's module, fetched at `GET /api/v1/modules/{plugin}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `name` | string | required |  |
| `on_devices` | [OnDevices](#ondevices) | required | Whether the device takes it by itself or its user asks, as its manifest says. |
| `plugin` | string | required |  |
| `sha256` | string | required | Its SHA-256, hex: what's fetched is held to it. |
| `size_bytes` | integer (uint64) | required |  |
| `version` | string | required |  |

## DeviceModules

The plugins a server has for a device to run itself, each with its
module (`GET /api/v1/modules`), for who may keep things offline.

| Field | Type | Required | Description |
|---|---|---|---|
| `failures` | list of [Failure](#failure) | required | Plugins that didn't say what theirs is. |
| `modules` | list of [DeviceModule](#devicemodule) | required |  |

## DispatchMode

How the broker dispatches a capability call across matching offering plugins.

| Value | Description |
|---|---|
| `"merge"` | Fan out in parallel to every matching plugin and return all answers and failures. |
| `"one"` | Try matching plugins in priority order (falling back on failure) and stop on the first answer. |
| `"all"` | Broadcast in parallel to every matching plugin and collect every outcome and failure. |

## FailingStorage

| Field | Type | Required | Description |
|---|---|---|---|
| `label` | string | required |  |
| `since` | string (date-time) | required |  |

## Failure

A plugin that didn't answer a merged call: shown beside what the others
returned.

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required |  |
| `kind` | [FailureKind](#failurekind) |  | Why, in words any view can say: `error` is detail, maybe an upstream's, and never shown for it. |
| `plugin` | string | required |  |
| `retry_after` | string (date-time) (or null) |  | `limited`: when it may be asked again, if it said. |
| `stale` | boolean |  | Shown in its place: the plugin's last good answer. |

## FailureKind

Why a plugin failed a call.

| Value | Description |
|---|---|
| `"not_set_up"` | Missing settings it requires: never asked until an admin sets it up. |
| `"timed_out"` | It, or what it asked, ran out of time. |
| `"refused"` | What it talks to refused its credentials: an admin sets working ones. |
| `"limited"` | What it talks to is limiting its requests: ask again after `retry_after`, if it said. |
| `"unanswered"` | It didn't answer, or answered wrong: why is in its `error`. A kind from a newer contract is this one. |

## Field

One piece of an item's metadata, e.g. a genre or a rating. Fields with
the same id are the same field, whichever plugin or media type they come
from: `year` on films and on books sorts together. A field several
plugins fill is declared with its constructor (`Field::year()`), so
they agree on its kind and values.

A field of kind `FieldKind::Tags` is a tag: its id the prefix, each
value a tag (`genre:horror`), and the library is filtered by them
across media types. Ids are singular (`genre`, `author`).

| Field | Type | Required | Description |
|---|---|---|---|
| `filter` | boolean |  | Whether the UI offers to filter, sort and group by it. |
| `group` | boolean |  |  |
| `id` | string | required | The key in `Item::fields`, e.g. `year`, `genre`, `author`. |
| `kind` | [FieldKind](#fieldkind) | required |  |
| `label` | string | required | As shown in the UI, e.g. `Year`. |
| `options` | list of [FieldOption](#fieldoption) |  | Optional known values with display labels and icons (e.g. platforms). |
| `personal` | boolean |  | Its value comes from what the plugin's one upstream account did (how often it played a title), so it's one user's: the server drops the field, and its values, for everyone but the user whose account an admin said that is. |
| `sort` | boolean |  |  |

## FieldKind

What a [`Field`](#field)'s values are, and so how the UI treats them.

| Value | Description |
|---|---|
| `"text"` | A string. |
| `"number"` | A JSON number. |
| `"date"` | A `YYYY-MM-DD` string. |
| `"enum"` | A string from a small set (a status, a format). |
| `"tags"` | An array of strings (genres, tags). |
| `"rating"` | A number from 0 to 10. |
| `"bytes"` | A JSON number of bytes: a size, shown in its largest whole unit. |
| `"unknown"` | A kind from a newer contract: shown as text. |

## FieldOption

One declared choice for a filterable [`Field`](#field) (e.g. a platform, status, or
genre), optionally carrying a display label and a `data:image/` icon URL.

| Field | Type | Required | Description |
|---|---|---|---|
| `icon` | string (or null) |  | Optional icon as a `data:image/` URL (usually a small inline SVG). |
| `label` | string (or null) |  | Optional human-readable label (defaults to `value` in the UI). |
| `value` | string | required | Raw field value matched against `Item::fields`, e.g. `nes`, `snes`, `pc`. |

## FileSetView

The files of a plugin's set, as the admin approving them is shown.

| Field | Type | Required | Description |
|---|---|---|---|
| `changed` | boolean |  | They changed since they were approved: not allowed until approved again. |
| `count` | integer (uint) | required |  |
| `from` | list of string | required | The hosts they're fetched from. |
| `size` | integer (uint64) | required | Together, in bytes. |

## FilesGo

Which address a media type's files come by, given a media address.

| Value | Description |
|---|---|
| `"by_size"` | The media address from `from_mb` up, the app's below. |
| `"app"` | Always the app's own address. |
| `"media"` | Always the media address. |

## FillContent

What a fill is.

| Value | Description |
|---|---|
| { `kind`: `"stat"` } | A number or short text the shell draws, from the plugin's `GET /v1/fills/{id}` (`FillData::Stat`). |
| { `kind`: `"list"` } | A list the shell draws, from the same (`FillData::List`). |
| { `kind`: `"stats"` } | Stats the shell draws, one tile each, as many as the plugin has now (`FillData::Stats`). |
| { `kind`: `"component"`, `ui`: [Ui](#ui) } | A web component, for anything the shell can't draw. |
| { `kind`: `"stylesheet"`, `stylesheet`: string } | A CSS stylesheet, loaded by `<link rel="stylesheet">` (never inlined, preserving CSP): a file served under `/v1/ui/{stylesheet}`, or one made for the signed-in user, `app/<path>`, the plugin's app route `GET /v1/app/<path>` answering `{ "css": "…" }` (empty: none). |
| { `kind`: `"unknown"` } | A kind from a newer contract: not shown. |

## FillFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `content` | [FillContent](#fillcontent) | required |  |
| `id` | string | required | Unique within the plugin. |
| `label` | string | required | Its title where the slot shows one. |
| `media_types` | list of string |  | For an `item.*` slot only: the media types of the items it's shown for, or `"*"` (`ANY_MEDIA_TYPE`) for every one. None: its plugin's own; a plugin of none names them. The server lists it with these resolved. |
| `needs` | string (or null) |  | A permission the user must have to see it, as for `View::needs`. |
| `order` | integer (int32) |  | Where in the slot: lower comes first; ties go by label. |
| `parameters` | list of [WidgetParam](#widgetparam) |  | Per-instance parameters for `home.widget` fills. |
| `plugin` | string | required |  |
| `size` | [WidgetSize](#widgetsize) (or null) |  | Preferred grid dimensions for `home.widget` fills. |
| `slot` | string | required | The slot it goes in: one of `SHELL_SLOTS`, or a plugin's. |
| `uses_time_range` | boolean |  | Whether the widget responds to the dashboard's shared time range. |

## Fit

The same for every plugin, so that theirs can be compared.

| Value | Description |
|---|---|
| `"well"` | Every one tried opened, with nothing known to be missing. |
| `"partly"` | Some did, or something is missing. |
| `"untried"` | Not known: it should. Also a word from a newer SDK. |

## FollowedServer

The server a device's server follows, as its user is there (`GET
/api/v1/followed`): what the screens of its plugins shown on the device
go by. As last seen, so it's there offline; empty for a server
following none.

| Field | Type | Required | Description |
|---|---|---|---|
| `media_types` | list of [MediaTypeView](#mediatypeview) |  | Its media types, as its plugins offer them there. |
| `permissions` | list of string |  | What they may do there, by name. |
| `server` | string (or null) |  | Its address. |
| `user` | [FollowedUser](#followeduser) (or null) |  | Who the user is there: none until it's first asked. |

## FollowedUser

A user on the server followed.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `name` | string | required |  |

## FrontendBootstrap

Runtime bootstrap payload returned by `GET /api/v1/frontends/{slug}/bootstrap`.

| Field | Type | Required | Description |
|---|---|---|---|
| `allow_search` | boolean | required |  |
| `branding` | [BrandingView](#brandingview) | required |  |
| `description` | string (or null) |  |  |
| `fills` | list of [FillFromPlugin](#fillfromplugin) |  |  |
| `hide_sidebar` | boolean | required |  |
| `in_app` | list of string |  |  |
| `large` | boolean |  |  |
| `name` | string | required |  |
| `public` | boolean |  | True when served via the unauthenticated public route (`/p/<slug>`). |
| `slug` | string | required |  |
| `theme` | string (or null) |  |  |
| `threads` | list of string |  | The viewers whose threads an admin approved, each `"<plugin>:<id>"`. |
| `viewers` | list of [ItemFromPlugin](#itemfromplugin) |  | What opens an item, for a frontend with a screen of the library. |
| `views` | list of [ViewFromPlugin](#viewfromplugin) |  |  |
| `widgets` | list of [FrontendWidgetRef](#frontendwidgetref) |  |  |

## FrontendBrandingOverride

Optional per-frontend branding and theme overrides (inherits instance branding when omitted).

| Field | Type | Required | Description |
|---|---|---|---|
| `app_name` | string (or null) |  |  |
| `logo_url` | string (or null) |  |  |
| `theme` | string (or null) |  |  |

## FrontendViewRef

Reference to one plugin view included in a custom frontend.

| Field | Type | Required | Description |
|---|---|---|---|
| `plugin` | string | required |  |
| `view` | string | required |  |

## FrontendWidgetRef

Reference to one widget placed on a custom frontend's grid.

| Field | Type | Required | Description |
|---|---|---|---|
| `h` | integer (uint8) | required |  |
| `params` | object |  |  |
| `plugin` | string | required |  |
| `w` | integer (uint8) | required |  |
| `widget` | string | required |  |
| `x` | integer (uint8) |  |  |
| `y` | integer (uint8) |  |  |

## GroupFrontendLock

Locks members of `group` into `frontend_slug` (non-admin users only).

| Field | Type | Required | Description |
|---|---|---|---|
| `frontend_slug` | string | required |  |
| `group` | string | required |  |

## ItemFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `parts` | list of string |  | Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`. |
| `plugin` | string | required |  |
| `variant` | string (or null) |  | Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`). |

## JobRunDetails

What a job run's message counts, a line each
(`GET /api/v1/jobs/runs/{id}`, those who may run fixes: it names files).

| Field | Type | Required | Description |
|---|---|---|---|
| `details` | list of string | required |  |

## JobRunView

One recorded scheduled job execution (`GET /api/v1/jobs`).

| Field | Type | Required | Description |
|---|---|---|---|
| `details` | integer (int64) |  | How many lines `GET /api/v1/jobs/runs/{id}` has on it: only its job's last run has any. |
| `duration_ms` | integer (int64) | required |  |
| `finished_at` | string (date-time) | required |  |
| `id` | integer (int64) | required |  |
| `job_id` | string | required |  |
| `message` | string | required |  |
| `ok` | boolean | required |  |
| `plugin` | string | required |  |
| `started_at` | string (date-time) | required |  |

## JobsOverview

`GET /api/v1/jobs`: live declared scheduled jobs and recent run history.

| Field | Type | Required | Description |
|---|---|---|---|
| `jobs` | list of [ScheduledJobView](#scheduledjobview) |  |  |
| `runs` | list of [JobRunView](#jobrunview) |  |  |

## KeepProgress

How keeping an item goes: its step, bytes so far of how many, and why it stopped.

| Field | Type | Required | Description |
|---|---|---|---|
| `done_bytes` | integer (uint64) | required |  |
| `error` | string (or null) |  |  |
| `step` | string | required |  |
| `total_bytes` | integer (uint64) (or null) |  | None where the server followed didn't say every file's size. |

## KeepRules

What a device keeps offline without being asked (`PUT
/api/v1/kept/rules`), each off until the user turns it on. What a rule
kept, a rule may remove; what's kept by hand, none does.

| Field | Type | Required | Description |
|---|---|---|---|
| `converted` | boolean |  | What the server can convert as it plays is kept converted, in place of the file, however it came to be kept: for a device that can't play every file. |
| `leave_out` | list of string |  | The kinds of a title's files (`MediaAsset::kind`, in any case) that aren't kept, however it came to be kept: by default, its other copies. A title of nothing else is kept whole. |
| `limit_bytes` | integer (uint64) |  | The most everything kept may take for a rule to keep more; past it, what a rule kept goes, the least lately opened first. |
| `requested` | boolean |  | What the user asked for, as it arrives. |
| `tags` | list of string |  | What has one of these tags, in any case. |
| `unmetered_only` | boolean |  | Nothing is fetched by itself over a network known to be metered. |

## KeptCopies

`GET /api/v1/my-data/storage/{id}/copies`: the whole ones there, the
newest first, whichever server made them.

| Field | Type | Required | Description |
|---|---|---|---|
| `copies` | list of [KeptCopy](#keptcopy) | required |  |

## KeptCopy

| Field | Type | Required | Description |
|---|---|---|---|
| `form` | [CopyForm](#copyform) | required |  |
| `made_at` | string (date-time) | required |  |
| `name` | string | required |  |
| `ours` | boolean | required | Whether this server's link here made it. |

## KeptItem

One item kept offline (`PUT /api/v1/kept/{plugin}/{media_type}/{item_id}`
keeps one, `DELETE` removes it).

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | integer (uint) | required | Its files (art aside). |
| `item_id` | string | required |  |
| `kept_at` | string (date-time) (or null) |  | When it was kept; none while it's being kept, or failed. |
| `media_type` | string | required |  |
| `missing` | list of string |  | Kept files no longer there: it isn't available offline until kept again. |
| `needs_server` | string (or null) |  | Why a plugin here that opens it can't with the server out of reach. |
| `plugin` | string | required |  |
| `progress` | [KeepProgress](#keepprogress) (or null) |  | While it's being kept, or why it couldn't be. |
| `rule` | string (or null) |  | Why one of the user's rules keeps it, in words; none, it was kept by hand. |
| `server_copy` | [ServerCopy](#servercopy) |  | Whether the server has this copy still, when last asked. |
| `size_bytes` | integer (uint64) | required | Its files and art, kept so far. |
| `title` | string | required |  |

## KeptItems

What a device's server keeps offline of the server it follows (`GET
/api/v1/kept`): each item's files and art in its data folder, with
sizes. A server following none keeps nothing (`keeping` false).

| Field | Type | Required | Description |
|---|---|---|---|
| `did` | list of [RuleAct](#ruleact) |  | What the rules did lately, the latest first. |
| `items` | list of [KeptItem](#keptitem) | required | Kept, being kept, or failed to be, by title. |
| `keeping` | boolean | required | Whether this server keeps items offline: it follows one, with a data folder. |
| `metered` | boolean (or null) |  | Whether the network this device is on is a metered one; none where the app it's in doesn't say. |
| `openers_bytes` | integer (uint64) |  | Of it, the files of plugins' programs that open what's kept, each once. |
| `passed_over` | list of [PassedOver](#passedover) |  | What a rule matches and isn't kept, and why. |
| `permissions` | list of string |  | What the user may do on the server followed, by name, as it last said: empty until its listing is first taken. |
| `rules` | [KeepRules](#keeprules) |  | The user's rules for what's kept without asking. |
| `total_bytes` | integer (uint64) | required | What the kept files and art take on disk. |

## LeftOut

Something said of a user that isn't in the archive, or wasn't brought
back, and why.

| Field | Type | Required | Description |
|---|---|---|---|
| `plugin` | string (or null) |  |  |
| `what` | string | required |  |
| `why` | string | required |  |

## LinkStorage

`POST /api/v1/my-data/storage`: links one, tried before it's kept.

| Field | Type | Required | Description |
|---|---|---|---|
| `kind` | string | required |  |
| `options` | [CopyOptions](#copyoptions) |  |  |
| `plugin` | string | required |  |
| `values` | object | required |  |

## LinkedStorage

One they linked, and how its copies went.

| Field | Type | Required | Description |
|---|---|---|---|
| `bytes` | integer (uint64) | required |  |
| `checked_at` | string (date-time) (or null) |  | When it was last seen that the last copy has everything. |
| `copied_at` | string (date-time) (or null) |  | When the last copy was made. |
| `failure` | [CopyFailure](#copyfailure) (or null) |  |  |
| `files` | integer (uint64) | required | What the last copy came to. |
| `id` | string | required |  |
| `kind` | string | required |  |
| `label` | string | required | The kind, as it's called. |
| `options` | [CopyOptions](#copyoptions) | required |  |
| `plugin` | string | required |  |
| `running` | [CopyStep](#copystep) (or null) |  | A copy being made now. |
| `secrets` | list of string | required | The secrets that have a value. |
| `values` | object | required | What they filled in, but its secrets. |

## LogoAnimation

Instance-wide animation mode for the built-in palantarr logo mark.
Ignored (forced to `Off`) whenever a custom logo is configured.

| Value | Description |
|---|---|
| `"always"` |  |
| `"hover"` |  |
| `"click"` |  |
| `"off"` |  |

## MediaAddressUpdate

What an admin keeps of it (`PUT /api/v1/media-address`), whole: a field
left out goes back to its default.

| Field | Type | Required | Description |
|---|---|---|---|
| `certificates` | list of string (or null) |  |  |
| `from_mb` | integer (uint64) (or null) |  |  |
| `out_of_reach` | [OutOfReach](#outofreach) (or null) |  |  |
| `types` | map of [FilesGo](#filesgo) (or null) |  |  |

## MediaAddressView

The address large media comes by (`GET /api/v1/media-address`), and when
it does. With no `address`, everything comes by the app's.

| Field | Type | Required | Description |
|---|---|---|---|
| `address` | string (or null) |  | Its origin, from the deployment alone (`PALANTARR_MEDIA_ADDRESS`). |
| `certificates` | list of string |  | The SHA-256 of each certificate it may show, in hex: an app trusts those there and no other. None, whatever the device trusts. |
| `from_mb` | integer (uint64) |  | From what size a file comes by it, in MB; 0, every file. |
| `out_of_reach` | [OutOfReach](#outofreach) |  |  |
| `set_by_deployment` | list of string |  | Which of these the deployment set: what an admin keeps gives way. |
| `types` | map of [FilesGo](#filesgo) |  | The media types that don't go by size. |

## MediaTypeView

A media type as the live plugins offer it, merged (`GET /api/v1/media-types`).

| Field | Type | Required | Description |
|---|---|---|---|
| `browse_by` | string (or null) |  | The id of the one of its `fields` a library of it is browsed by (`genre`): one it offers to filter and group by, of a short, settled set of values, not one that grows with the library (`author`). The sidebar lists the field's values under the library, each opening it filtered to that value; each user can turn it off. It's the one most of the type's plugins name, of as many the first's (by id). None: it isn't split; a plugin offering a library names one. |
| `fields` | list of [Field](#field) |  | What this type's `Item`s carry in `Item::fields`, so the UI can show, filter, sort and group by them knowing nothing of the type. |
| `icon` | string (or null) |  | An icon the browser can show without reaching the plugin: a `data:` URL, usually a small SVG. The UI has a generic one for types without. |
| `id` | string | required | e.g. `movie`, `series`, `book`, `comic`. |
| `name` | string | required | Plural, as shown in the UI, e.g. `Movies`. |
| `plugins` | list of string | required | The ids of the plugins offering it. |
| `services` | list of string | required | The services those plugins offer for it, merged. |
| `tables` | list of [UserTable](#usertable) |  | Tables of a user's own titles of this type, as another program imports them: in what they take away of theirs. |
| `variants` | list of [Variant](#variant) |  | Named variants selectable on requests or carried on items (e.g. `4k`, `ebook`). |

## MyData

`GET /api/v1/my-data`: what an archive of theirs has in it.

| Field | Type | Required | Description |
|---|---|---|---|
| `bytes` | integer (uint64) | required | About how large the archive is. |
| `documents` | integer (uint64) | required | What plugins keep for them, and hold of them. |
| `files` | integer (uint64) | required |  |
| `left_out` | list of [LeftOut](#leftout) |  |  |
| `may_bring` | boolean | required | Whether they may bring an archive back here. |
| `parts` | list of [DataPart](#datapart) |  | What it's made of, each to be left out if they say so. |
| `places` | integer (uint) | required | Where they got to in titles. |
| `settings` | integer (uint) | required |  |
| `tags` | integer (uint) | required |  |
| `unasked` | list of [Failure](#failure) |  | The plugins that couldn't say what they hold of them, and why. |
| `waiting` | list of [WaitingFor](#waitingfor) |  | What was brought back and waits for its title or plugin. |

## MyDataUpload

`PUT /api/v1/my-data/upload?size=&at=`: how much of the archive is there.

| Field | Type | Required | Description |
|---|---|---|---|
| `got` | integer (uint64) | required |  |

## NeedsServer

Why a device's server couldn't pass a call on to the server it follows
(`503`): what was asked needs that server.

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required | For the user: what's the matter, and whether what they sent went. |
| `needs_server` | string | required | The server's address. |
| `sign_in` | boolean | required | It wants the user signed in again; else it can't be reached. |

## OnDevices

How a plugin is used on a device that keeps a copy of its server
(`Manifest::on_devices`).

| Value | Description |
|---|---|
| `"no"` | Only on the server. |
| `"always"` | Each device takes it by itself, and each later version, so its screens work with the server out of reach. |
| `"on_request"` | Offered: the device's user installs it, and each later version. For one that's given something of the device's, its folders say. |
| `"on_request_for_shared_folders"` | The same, for files other programs keep on the device: one whose system hides those from the app isn't offered it. |
| `"unknown"` | One a newer SDK names: no device takes it. |

## OpenSession

Opens an item in a session viewer
(`POST /api/v1/viewers/{plugin}/{viewer}/sessions`).

| Field | Type | Required | Description |
|---|---|---|---|
| `item` | [ItemFromPlugin](#itemfromplugin) | required | The item, and the plugin it's from. |
| `place` | [SessionPlace](#sessionplace) (or null) |  | Where the user last got to in it, as their progress has it: handed to the plugin. |
| `size` | [SessionSize](#sessionsize) (or null) |  | The screen's size, in its own pixels. |

## OutOfReach

What's done when the media address can't be reached.

| Value | Description |
|---|---|
| `"say"` | It's said, and nothing is played or fetched. |
| `"app"` | The app's own address is used. |

## OwnStorages

`GET /api/v1/my-data/storage`: what can be linked, and what is.

| Field | Type | Required | Description |
|---|---|---|---|
| `closed` | string (or null) |  | Why nothing can be linked here, whatever plugins there are. |
| `linked` | list of [LinkedStorage](#linkedstorage) | required |  |
| `offered` | list of [StorageOffer](#storageoffer) | required |  |
| `unasked` | list of [Failure](#failure) |  | The plugins that couldn't say what they reach, and why. |

## ParamKind

What kind of value a [`WidgetParam`](#widgetparam) accepts.

| Value | Description |
|---|---|
| `"text"`, `"number"`, `"bool"`, `"select"` |  |
| `"unknown"` | A kind from a newer contract: edited as text. |

## ParamOption

One choice of those a setting or a widget parameter has.

| Field | Type | Required | Description |
|---|---|---|---|
| `group` | string (or null) |  | The heading it's listed under, with the others of its group. |
| `label` | string | required |  |
| `value` | string | required |  |

## PassedOver

An item a rule matches that isn't kept.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `plugin` | string | required |  |
| `title` | string | required |  |
| `why` | string | required |  |

## PassedPlace

A place in an item of `plugin`'s that gave way to one reached later
(`SyncStatus::passed_places`).

| Field | Type | Required | Description |
|---|---|---|---|
| `left` | [ProgressItem](#progressitem) | required | The one that gave way. |
| `plugin` | string | required |  |
| `stands` | [ProgressItem](#progressitem) | required | The one that stands. |

## PluginGrantView

One declared inter-plugin capability need and its current grant state.

| Field | Type | Required | Description |
|---|---|---|---|
| `approved` | boolean (or null) |  | Explicit admin decision (`Some(true)` approved, `Some(false)` revoked, `None` default). |
| `capability` | string | required |  |
| `consumer` | string | required |  |
| `consumer_name` | string | required |  |
| `download` | [ProgramSource](#programsource) (or null) |  | For a program, its download for the server's machine: what the server fetches, checks and keeps if an admin approves it without a path. |
| `effective_allowed` | boolean | required | Whether the broker allows it now: only when an admin approved it. |
| `files` | [FileSetView](#filesetview) (or null) |  | For a file set (`fetches.<set>`), what it comes to: approving it lets the server fetch each file as the plugin first needs it, on any server. |
| `media_types` | list of string |  |  |
| `mode` | [DispatchMode](#dispatchmode) |  | One answer, or every provider's. |
| `package` | string (or null) |  | For a program, on a server whose launcher starts apps (Android): the package of the app it declares, approved as installed with its signing certificate. None: it declares none, and isn't launched there. |
| `path` | string (or null) |  | For a program (`runs.<program>`), the path it was approved at. |
| `providers` | list of string |  | Live plugins currently offering this capability. |
| `reason` | string (or null) |  |  |
| `required` | boolean |  | The plugin can't do its job without it. |

## PluginSwitch

Whether a plugin that offers no service is on
(`PUT /api/v1/plugins/{id}/switch`). One that offers any is switched for
each ([`ProviderPref`](#providerpref)).

| Field | Type | Required | Description |
|---|---|---|---|
| `enabled` | boolean | required |  |

## ProgramSource

Where a `Program` is got for one platform: the program's own file, or
an archive holding it (`ProgramSource::member`). Where an admin
approves the program without a path, a launcher's server may fetch it,
check it and keep it.

| Field | Type | Required | Description |
|---|---|---|---|
| `arch` | string | required | `x86_64` or `aarch64`. |
| `member` | string (or null) |  | Where the file is an archive of the program (a `.zip`, `.tar.xz` or `.tar.gz`, as its URL names it): the program's path inside it, `/`-separated, e.g. `tool-1.2/bin/tool`. Only that is unpacked and kept; `sha256` and `size` are the archive's. None: the file is the program. |
| `os` | string | required | `windows`, `linux` or `macos`. |
| `sha256` | string | required | Its SHA-256, lower-case hex. |
| `size` | integer (uint64) (or null) |  | Its size in bytes, as the admin approving it is shown: a fetch of any other size is refused. |
| `url` | string | required | An `https` URL of the file. |

## ProgressItem

A title, how far it got and when.

| Field | Type | Required | Description |
|---|---|---|---|
| `count` | integer (uint64) |  | Times taken up. |
| `cursor` | string (or null) |  | Opaque viewer-defined position token (e.g. page number, CFI, seconds). |
| `external_ids` | map of string |  |  |
| `finished` | boolean |  | Got to the end. |
| `item_id` | string | required |  |
| `last_at` | string (date-time) (or null) |  | Last taken up. |
| `media_type` | string | required |  |
| `position` | number (double) (or null) |  | How far, from 0 to 1, into one started and not finished. |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `title` | string | required |  |

## ProviderPref

An admin's place for one provider of a service.

| Field | Type | Required | Description |
|---|---|---|---|
| `enabled` | boolean |  |  |
| `plugin` | string | required |  |

## ProviderView

A live provider of a service, in order (`GET /api/v1/providers/{service}`).

| Field | Type | Required | Description |
|---|---|---|---|
| `enabled` | boolean | required |  |
| `name` | string | required |  |
| `plugin` | string | required |  |

## RefusedPlace

A place in an item the server followed refused, and why
(`SyncStatus::refused_places`).

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required |  |
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `plugin` | string | required |  |

## ReplacedPlugin

A plugin another can take over from
(`POST /api/v1/plugins/{id}/replaces/{plugin}`).

| Field | Type | Required | Description |
|---|---|---|---|
| `documents` | integer (uint64) | required | How many documents it keeps, its own and its users'. |
| `name` | string | required |  |
| `plugin` | string | required |  |
| `running` | boolean | required | It still runs: it's stopped first. |

## ReplacedPlugins

`GET /api/v1/plugins/{id}/replaces` (UI port, admins): what a live
plugin can take over of those it replaces (`Manifest::replaces`).

| Field | Type | Required | Description |
|---|---|---|---|
| `plugins` | list of [ReplacedPlugin](#replacedplugin) | required | Only those that keep something. |

## RequestedItems

What the user asked for (`GET /api/v1/requested`), as each plugin that
takes requests says it (`requested`).

| Field | Type | Required | Description |
|---|---|---|---|
| `failures` | list of [Failure](#failure) |  |  |
| `items` | list of [ItemFromPlugin](#itemfromplugin) | required | Each item, by the plugin that has it. |

## RuleAct

What a rule did with a title, in words.

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) | required |  |
| `title` | string | required |  |
| `what` | string | required |  |

## ScheduledJobView

A live scheduled job with its most recent recorded run.

| Field | Type | Required | Description |
|---|---|---|---|
| `cron` | string (or null) |  |  |
| `description` | string (or null) |  |  |
| `id` | string | required |  |
| `interval_secs` | integer (uint64) (or null) |  |  |
| `label` | string | required |  |
| `last_run` | [JobRunView](#jobrunview) (or null) |  |  |
| `plugin` | string | required |  |
| `plugin_name` | string | required |  |

## Section

The parts of the sidebar a view can go in.

| Value | Description |
|---|---|
| `"main"` | With Home, Library and Calendar: what people use. |
| `"activity"` | Operational and activity views, grouped in a collapsible "Activity" section between `main` and `admin`. |
| `"admin"` | With Plugins: running palantarr. |
| `"unknown"` | A section from a newer contract: shown in `main`. |

## ServerCopy

A kept copy against the server's, each file's `version` compared.

| Value | Description |
|---|---|
| `"same"` |  |
| `"changed"` | The kept copy is out of date. |
| `"unknown"` | Not asked yet, or a file's version isn't known. |

## SessionInputs

The input a session takes: the rest the player doesn't send.

| Field | Type | Required | Description |
|---|---|---|---|
| `keys` | boolean |  |  |
| `pads` | integer (uint8) |  | How many gamepads. |
| `pointer` | boolean |  |  |

## SessionOpened

What [`OpenSession`](#opensession) answers.

| Value | Description |
|---|---|
| { `alive_every_secs`: integer (uint64), `id`: string, `inputs`: [SessionInputs](#sessioninputs), `state`: `"started"`, `url`: string } | It's starting. `POST …/sessions/{id}/alive` every `alive_every_secs` while it's open (answered with a `palantarr_sdk::SessionState`), and `DELETE …/sessions/{id}` to close it. |
| { `message`: string, `state`: `"full"` } | Its plugin runs as many as it can, and says so in `message`. |

## SessionPlace

Where a user got to in an item, kept as a component viewer's place is
(`crate::ProgressUpdate`).

| Field | Type | Required | Description |
|---|---|---|---|
| `cursor` | string (or null) |  | The place in the viewer's own words, up to 1024 bytes. Another viewer of the item may have kept the last one: one that can't be read leaves `position`. |
| `finished` | boolean |  | They got to the end. |
| `position` | number (double) (or null) |  | How far through, 0 to 1, when it's known: what the app shows. |

## SessionSize

A picture's or screen's size, in pixels.

| Field | Type | Required | Description |
|---|---|---|---|
| `height` | integer (uint32) | required |  |
| `width` | integer (uint32) | required |  |

## Setting

A setting a plugin declares.

| Field | Type | Required | Description |
|---|---|---|---|
| `default` | any |  | The value when nothing else sets it. Never for a secret. |
| `description` | string (or null) |  |  |
| `example` | string (or null) |  | A value to show where it's asked for: the form's placeholder, the deployment files' examples. Never for a secret. |
| `fields` | list of [Setting](#setting) |  | Sub-fields for a `SettingKind::List` setting (each list item is a JSON object whose keys match these sub-fields). |
| `id` | string | required | e.g. `apiKey`, `api_key` or `api-key`: letters, digits, `_` and `-`, starting with a letter. |
| `kind` | [SettingKind](#settingkind) | required |  |
| `label` | string | required |  |
| `multiline` | boolean |  | Its text may be of several lines (a key file's), which a form's one-line field would lose. |
| `options` | list of [ParamOption](#paramoption) |  | The only values a text setting may have, each with the label it's picked by; none, any text. |
| `required` | boolean |  | The plugin can't work without it. |
| `required_group` | string (or null) |  | Required with the other settings of this group: the plugin can't work until any one of them has a value. |
| `several` | boolean |  | Any number of the `options` at once: text, with commas between. |
| `testable` | boolean |  | Whether the plugin implements `POST /v1/settings/test/{id}` so the UI can offer a per-entry Test action. |

## SettingKind

What a setting holds.

| Value | Description |
|---|---|
| `"text"`, `"number"`, `"bool"` |  |
| `"url"` | An `http` or `https` URL. |
| `"secret"` | Text that's never shown back: an API key, a password. |
| `"list"` | A list of structured entries described by `Setting::fields`. |
| `"directory"` | An absolute directory on the machine the plugin runs on, which it reads and writes. A hosted Wasm plugin is given the one an admin set (not its default), opened by `local_path`; so is one in a list's entry, which has no default. |
| `"media_type"` | A media type, by its id: picked by name from those there are. |
| `"unknown"` | A kind from a newer contract: held as text. |

## SidebarGroupView

Merged sidebar group returned by `GET /api/v1/contributions`.

| Field | Type | Required | Description |
|---|---|---|---|
| `collapsible` | boolean |  |  |
| `icon` | string (or null) |  |  |
| `id` | string | required | Globally qualified group identifier (`"<plugin>:<group_id>"`). |
| `label` | string | required |  |
| `order` | integer (int32) |  |  |
| `plugin` | string | required | Owning plugin id. |
| `section` | [Section](#section) |  |  |
| `shareable` | boolean |  |  |

## StorageKind

A kind of storage, and what links one.

| Field | Type | Required | Description |
|---|---|---|---|
| `description` | string (or null) |  | What a user should know before they link one: where to get what the fields ask for. |
| `fields` | list of [Setting](#setting) | required | What they fill in. A `secret` is never shown again. |
| `id` | string | required |  |
| `label` | string | required |  |

## StorageOffer

What one plugin reaches.

| Field | Type | Required | Description |
|---|---|---|---|
| `kinds` | list of [StorageKind](#storagekind) | required |  |
| `name` | string | required |  |
| `not_ready` | string (or null) |  |  |
| `plugin` | string | required |  |

## StorageTrouble

`GET /api/v1/my-data/storage/trouble`: what of it they should know
wherever they are in the app.

| Field | Type | Required | Description |
|---|---|---|---|
| `failing` | list of [FailingStorage](#failingstorage) | required | What no copy has reached for a while. |
| `uncopied` | boolean | required | They have something to lose, storage could be linked, and none is. |

## SyncChange

One of the signed-in user's documents as it last changed
(`GET /api/v1/sync/changes`): a server following this one, a device's,
pulls these, and pushes its own with
`PUT /api/v1/sync/docs/{plugin}/{collection}/{key}` (a [`SyncWrite`](#syncwrite),
`If-Match: "<version>"` or `If-None-Match: *`; a `Written`, or 409) and
`DELETE` (204, 404 or 409).
The server never reads a document: `body` is stored text, moved as it
came. A collection its plugin keeps on the device is never sent, nor
taken (422).

| Field | Type | Required | Description |
|---|---|---|---|
| `body` | string (or null) |  | The document as stored; absent, it was deleted. |
| `collection` | string | required |  |
| `key` | string | required |  |
| `plugin` | string | required |  |
| `seq` | integer (int64) | required | Where it is in the order changes were made here. |
| `version` | integer (int64) | required | Its version here; for a deletion, one more than its last. |
| `written_at` | string (date-time) | required |  |

## SyncChanges

A page of changes after `since` (`GET /api/v1/sync/changes?since=&limit=&run=`),
in order: pass `next` as `since` for the rest, while `more`. `run` is the
last of its runs the follower knows.

| Field | Type | Required | Description |
|---|---|---|---|
| `changes` | list of [SyncChange](#syncchange) | required |  |
| `more` | boolean |  |  |
| `next` | integer (int64) | required |  |
| `runs` | list of [SyncRun](#syncrun) (or null) |  | The server's runs, in order, if `run` wasn't the one it's in: a follower tells by them whether it's still the server it was. |

## SyncRun

A server's changes from one start to the next.

| Field | Type | Required | Description |
|---|---|---|---|
| `first` | integer (int64) | required | The `seq` of the last change before it. |
| `id` | string | required | Random, and no other server's but one restored from its backup. |

## SyncStatus

How a server following another (a device's, keeping a copy of the
server it connects to) keeps in step with it (`GET /api/v1/sync/status`;
`POST /api/v1/sync/now` runs a pass at once and answers the same, and
with `?look=true` one that reads the server's library and its copies of
what's kept offline too, however lately it did): what the user is shown. A server following none has no `following`.

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string (or null) |  | Why the last pass stopped short; what's left goes next pass. |
| `following` | string (or null) |  | The server followed: its address. |
| `last_synced` | string (date-time) (or null) |  | When a pass last got through. |
| `last_tried` | string (date-time) (or null) |  | When a pass was last tried. |
| `passed_places` | list of [PassedPlace](#passedplace) |  | The places that gave way to one reached later, on this device or another, though they were further on: each until there's another place in its item. |
| `pending` | integer (uint) |  | The changes made here waiting to go (counted to a thousand). |
| `pending_by_plugin` | map of integer (uint) |  | The same, by the plugin whose they are: none, nothing of its waits. |
| `plugins` | [TakenPlugins](#takenplugins) |  | The plugins taken from the server followed, run here. |
| `refused_places` | list of [RefusedPlace](#refusedplace) |  | The places reached here the server refused: they stay here, and are tried again when a pass is asked for. |
| `sign_in` | boolean |  | The server followed wants the user signed in again: nothing goes or comes until they are, and what's here stays. |
| `uncounted` | boolean |  | There are more changes than were looked at: some may wait that aren't counted. |

## SyncWrite

A document pushed to `PUT /api/v1/sync/docs/{plugin}/{collection}/{key}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `body` | string | required | The document as stored, kept as it came. |
| `written_at` | string (date-time) | required | When it was written where it was. |

## SyncedSettings

The signed-in user's settings with when each top-level key was last
written or removed (`POST /api/v1/sync/settings`): a server following
this one, a device's, sends its copy; the server keeps, per key, the
one written last (a tie, the greater as JSON text), and answers the
settings then, for the device to take the same way. Nothing below a
top-level key is read.

| Field | Type | Required | Description |
|---|---|---|---|
| `settings` | object |  |  |
| `written_at` | map of string (date-time) |  | By top-level key: when it was last written, or removed (a key here but not in `settings`). |

## TableColumn

A column, by the heading the other program reads.

| Field | Type | Required | Description |
|---|---|---|---|
| `from` | [CellFrom](#cellfrom) | required |  |
| `heading` | string | required |  |

## TableRows

Which titles a table has.

| Value | Description |
|---|---|
| `"started"` | Those started, finished or not. |
| `"finished"` | Those finished: for a program that takes each row for one. |
| `"unknown"` | One a newer SDK names: the table isn't written. |

## TaggedItem

The item a tag is put on or taken off (`PUT` and `DELETE
/api/v1/tags/{tag}`): of `media_type`, by its `external_ids` as a library
row has them. It's on every copy sharing one of them; one without any
can't be tagged.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string | required |  |
| `media_type` | string | required |  |

## TakenPlugin

One of them.

| Field | Type | Required | Description |
|---|---|---|---|
| `files_hidden` | boolean |  | It's for files other programs keep, which this device hides from the app: it does nothing for them here. |
| `name` | string | required |  |
| `offered` | boolean |  | The server has it, or another version than the one here, for them to ask for. |
| `on_request` | boolean |  | The device's user installs, updates and removes it: it's never taken by itself (`POST /api/v1/sync/plugins/{plugin}`). |
| `plugin` | string | required |  |
| `progress` | [KeepProgress](#keepprogress) (or null) |  | How taking it, or its new version, goes; none once it's done. |
| `running` | boolean | required | Whether it runs here: while a new one is fetched, the one before. |
| `version` | string | required |  |

## TakenPlugins

The plugins a device takes from the server it follows and runs itself
(`SyncStatus::plugins`), so their screens work with it out of reach.

| Field | Type | Required | Description |
|---|---|---|---|
| `asked` | boolean | required | Whether the server said which it has, since this one started. |
| `items` | list of [TakenPlugin](#takenplugin) | required | Those running, under way or that failed, by id. |
| `problem` | string (or null) |  | Why none, or not all, can be taken. |

## Ui

A view's or fill's UI: a web component the plugin serves.

| Field | Type | Required | Description |
|---|---|---|---|
| `element` | string | required | The custom element the module defines, e.g. `palantarr-calendar`: lower case, starting with a letter, with a hyphen. |
| `module` | string | required | The ES module that defines the element, as a path under the plugin's `/v1/ui/`, e.g. `calendar.js`. Relative, with no `..`. |

## UserTable

A table of the titles of a media type its user started or finished, a
row each. Of several plugins' of the same `file`, the first's (by id).

| Field | Type | Required | Description |
|---|---|---|---|
| `columns` | list of [TableColumn](#tablecolumn) | required |  |
| `file` | string | required | What it's called, without its ending: `Movies (watch log)`. |
| `rows` | [TableRows](#tablerows) |  |  |

## UserTags

The signed-in user's own tags, each once, ignoring case, in order
(`GET /api/v1/tags`): what to offer as they type one.

| Field | Type | Required | Description |
|---|---|---|---|
| `tags` | list of string | required |  |

## Variant

A named variant a `MediaType` supports (e.g. `4k`, `hd`, `ebook`, `audiobook`).

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `label` | string | required |  |

## ViewFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `by_media_type` | boolean |  | It takes a media type: the sidebar lists under it each media type whose services include one it `reads` (every type, if it names none), each opening it with `type=<id>` in its route. Under a type its plugin has browsed by a field (`browse_by`), its values open it with `filter.<field>=<value>` too, or `group=<field>`. |
| `icon` | string (or null) |  | Like a media type's: a `data:` image URL. The app has a generic one. |
| `id` | string | required | Unique within the plugin; with the plugin's id, the view's address. |
| `label` | string | required | The sidebar entry's text. |
| `needs` | string (or null) |  | A permission the user must have to see it (e.g. `request`): see `USER_PERMISSIONS_HEADER`. |
| `order` | integer (int32) |  | Where in its section: lower comes first; ties go by label. |
| `plugin` | string | required |  |
| `plugins_page` | boolean |  | It's the app's Plugins page: the sidebar's Plugins entry opens it. With no live view declaring it, the app shows its own plugin table. Opened with a `capability` in its route's parameters, it shows what offers that. |
| `reads` | list of string |  | The server's merged endpoints its screen reads (`library`, `calendar`, `datasets`): a frontend showing it may reach them. |
| `search_results` | boolean |  | It shows search results for `q` (and `type`) in its route: the app's search box opens it for "View all results". |
| `section` | [Section](#section) |  | Which part of the sidebar it goes in. |
| `ui` | [Ui](#ui) | required |  |
| `unlisted` | boolean |  | No sidebar entry: it's reached by its route, or from elsewhere in the app. |

## ViewerFit

How well a viewer opens a type.

| Field | Type | Required | Description |
|---|---|---|---|
| `is` | [Fit](#fit) |  |  |
| `why` | string |  | What the user should know, in a few words, shown where they choose: for `partly`, what's missing. |

## ViewerInput

Whose the keys and gamepad are while a `Viewer` is open full.

| Value | Description |
|---|---|
| `"shared"` | The app's too: they move around it, and Esc closes the viewer. |
| `"captured"` | The viewer's alone (a game): the app's navigation stands aside, and the viewer is closed by holding Esc, or a pad's Select and Start together. |
| `"unknown"` | From a newer SDK: shared. |

## ViewerOpen

How a `Viewer` opens an item: an in-app/framed web component, an
external URL answered by `GET /v1/open/{viewer}?item=…`, or a session
the plugin runs.

| Value | Description |
|---|---|
| { `element`: string, `kind`: `"component"`, `module`: string } | A web component served from `GET /v1/ui/{module}`. |
| { `kind`: `"link"` } | A URL resolved on demand by `GET /v1/open/{viewer}?item=…`. |
| { `kind`: `"session"` } | A session: a program the plugin runs, shown in the app's own player, which sends its input back (see `crate::SessionRequest`). |
| { `kind`: `"unknown"` } | A way of opening from a newer SDK: offered by no server that reads it. |

## ViewerVerb

The action verb shown on an item's primary viewer button.

| Value | Description |
|---|---|
| `"read"`, `"play"`, `"launch"` |  |
| `"unknown"` | A verb from a newer SDK. |

## WaitingFor

A title, or a plugin's data, that has no place here yet.

| Field | Type | Required | Description |
|---|---|---|---|
| `media_type` | string |  |  |
| `things` | integer (uint) | required | How many things of theirs are. |
| `title` | string | required |  |
| `why` | string | required |  |

## WidgetParam

A configurable parameter for a `home.widget` fill, so one widget can be
placed several times with different settings.

| Field | Type | Required | Description |
|---|---|---|---|
| `default` | any |  |  |
| `description` | string (or null) |  |  |
| `id` | string | required | Parameter key (sent as `param.<id>` on fill queries and in `host.params`). |
| `kind` | [ParamKind](#paramkind) | required |  |
| `label` | string | required |  |
| `options` | list of [ParamOption](#paramoption) |  |  |
| `options_from` | string (or null) |  | Where its choices come from, when the plugin learns them as it runs: a path in its own app (`GET`), answering `[ParamOption]`. |
| `required` | boolean |  | The widget shows nothing until it's set: it isn't placed on a Home made for someone automatically. |

## WidgetSize

Preferred grid dimensions for a `home.widget` fill, on a 12-column grid.

| Field | Type | Required | Description |
|---|---|---|---|
| `h` | integer (uint8) | required | Default height in grid rows (`>= 1`). |
| `max_h` | integer (uint8) (or null) |  |  |
| `max_w` | integer (uint8) (or null) |  |  |
| `min_h` | integer (uint8) (or null) |  |  |
| `min_w` | integer (uint8) (or null) |  |  |
| `w` | integer (uint8) | required | Default width in columns (`1..=12`). |
