# The plugin contract

Part of the [documentation](../../README.md).

Versioned in its paths (`/v1`). Every JSON type, field by field, is in the
[Contract reference](reference.md), and as JSON Schema in
[contract.schema.json](contract.schema.json), both generated from `crates/sdk`. For UI
contributions, plugin-to-plugin APIs, and lifecycle endpoints, see the child
pages: [Views, screens and docs](ui-and-contributions.md),
[Plugin API and policies](plugin-api-and-policies.md), and
[Settings, checks and storage](settings-and-storage.md).

## Endpoints

A plugin answers the services it offers (`offers`) at
`POST /v1/capabilities/{service}`: the core's with the payloads below,
any other with whatever its callers agree. An offer of no media types is
for the plugin's own.

| Service | Takes | Returns |
|---|---|---|
| `calendar` | `{start, end}` (`YYYY-MM-DD`) | dated entries: title, subtitle, label, date, image, link, available, age rating |
| `library` | `{media_type?}` | items |
| `search` | `{q, media_type?}` | items, each with `in_library` |
| `request` | `{media_type, item_id}` | `{status, message}` |
| `request.status` | `[{media_type, item_id}, …]` | `[{media_type, item_id, status}, …]` |
| `request.parts` | `{media_type, item_id}` | `{parts: [ItemPart, …]}`: what it can be asked for in parts |
| `requested` | `{}` | what the calling user asked for, not declined: `[{plugin, media_type, item_id}, …]`, by the plugin that has each |
| `lookup` | `{media_type, item_id}` | the item, or `null` if unknown |
| `policy` | `{user, items}` | `{allowed: [bool, …]}`, one per item |
| `artwork` | `{items: [{media_type, external_ids, roles}, …]}` | `[{roles: {…}}, …]`, one per item |

| Endpoint | Takes | Returns | When |
|---|---|---|---|
| `GET /v1/manifest` | | the plugin's `Manifest` ([reference](reference.md#manifest)) | always |
| `POST /v1/registration` | | `202`, then registers at once (at most once a second) | optional: without it, a plugin is back at its next heartbeat |
| `GET /v1/key` | `X-Palantarr-Key` | `204` past the key check (`401` before it): it holds the key shown | always: the server asks before replacing a key it may never have got ([Registering](overview.md#registering)) |
| `GET /v1/images/{ref}` | `?size=thumb\|card\|full` | raster image bytes (`ETag` and `Cache-Control` passed through, `Cache-Control` kept `private`) | `artwork` or `plugin-image:` refs |
| `GET /v1/ui/{path}`, `GET /v1/docs/{path}` | `If-None-Match` | the file with its `ETag`, or `304` for the one kept; the server passes both on, `Cache-Control: no-cache` | a UI module or a doc in the manifest |
| `GET /v1/module` (and `HEAD`) | | the plugin's own WebAssembly module, `ETag: "sha256:<hex>"` its digest, `Content-Length` its size; `404` when it carries none | `on_devices` in the manifest ([Plugins for devices](#plugins-for-devices)) |
| `GET /v1/assets/{media_type}/{id}` | | an item's downloadable files (`AssetsResponse`) | `assets` in `offers` |
| `GET /v1/asset/{id}` | `Range` | the file's bytes, streamed, `206` with `Content-Range` for a range, or for a file too big to answer at once: its first part, and the server asks for the rest (an `ETag` tells it the file changed meanwhile) | `assets` in `offers` |
| `GET /v1/open/{viewer}` | `?item=` the item's id | `{url}` (`ViewerOpenResponse`), an `http:` or `https:` address to open | a `link` viewer in `viewers` ([Viewers](ui-and-contributions.md#viewers)) |
| `POST /v1/viewers/{viewer}/needs` | `ViewedItem`: the item's `types` and `files` | `ViewerNeeds`: the files of the plugin's own sets the viewer needs to open it, for a device to keep with it | `file_sets` ([File sets](plugin-api-and-policies.md#file-sets)) |
| `POST /v1/sessions`, `POST /v1/sessions/{id}/alive`, `DELETE /v1/sessions/{id}`, `GET /v1/sessions/{id}/stream` | `SessionRequest`, to start one | `SessionStart`, `SessionState`, `204`, a WebSocket | a `session` viewer in `viewers` ([Sessions](sessions.md)) |
| `POST /v1/settings/test/{id}` | one entry of the list setting `id` | `{ok, message}` (`CheckOutcome`) | a `testable` setting ([Settings](settings-and-storage.md#settings)) |
| `GET /v1/datasets/{id}` | | `{rows: [{…}, …]}` matching the declared `Dataset` schema | declared in `datasets` |
| `POST /v1/capabilities/{service}` | the service's payload | its answer | declared in `offers` |
| `POST /v1/events` | `PluginEvent` | `202 {"ok": true}` once taken, handled after; `503` while busy | declared in `subscriptions`, and approved by an admin (`hears.<pattern>`); `users` only to a plugin acting with `manage_users` |
| `POST /v1/jobs/{id}` | | `{ok, message}` (`JobOutcome`) | declared in `jobs` |
| `POST /v1/user-data/take`, `POST /v1/user-data/bring-doc`, `POST /v1/user-data/bring` | nothing; `BringDoc`; `BringRecords` | `UserData`, `BroughtDoc`, `RecordsBrought` | `user_data` in the manifest ([What a user takes with them](settings-and-storage.md#what-a-user-takes-with-them)) |
| `POST /v1/own-storage`, and under `/v1/own-storage/{id}` | `StorageLink`, to open one | `StorageOpened`; its files | `own-storage` in `offers` ([Storage of a user's own](settings-and-storage.md#storage-of-a-users-own)) |
| `POST /v1/data/bring-forward` | `BringForward`: the version to bring its stored data forward from | `null` once it has; an error is shown in the Doctor, and it's asked again | `data_version` ([The data's version](settings-and-storage.md#the-datas-version)) |
| `POST /v1/collections/{collection}/merge` | `MergeRequest`: the key, the device's copy and the server's (each its stored text, or none where deleted, and when written) | `Merged`: the copy to keep on both sides, or none to delete it | `ask_plugin` on the collection in `user_collections` ([Storage](settings-and-storage.md#following-the-user)) |

An asset converted as it plays (`converts`) can be kept by a device when it's
`keepable`: `GET /v1/asset/{id}/parts.json` lists its parts (`AssetParts`),
each asked for once, in order.

An asset's `version` is any text that's another once its bytes are (a hash
already held, or `file_version`'s size and time): a device keeping the item
offline keeps it again when it changes. None says it isn't known. One
`inside` another listed (an archive's entry or page) names it, which
promises that all the media in the archive is listed: a device keeps the
parts and not the archive, so what a viewer reads is there once. With any
of its media unlisted (too big to unpack, or of a format the lister doesn't
know), no part sets `inside`, and the archive is kept too. What comes with
media and isn't any (a readme, art, sidecar metadata) doesn't count, and
only the archive itself has it.

An error is an HTTP error status with `{"error": "…"}`.

A capability's answer carries an `ETag`: asked again with
`If-None-Match`, an unchanged answer is `304` with no body. The server
asks so of a library it keeps. An offer's `cache_secs` is how long the
server may keep an answer to a service it keeps (`library`,
`request.status`, `policy`); unset, its own lifetime. Past it, a library is shown
while it refreshes, and while its plugin fails, as its last good answer
(`STALE_FOR`), the failure marked `stale`.

A merged view (library, calendar, search, and the artwork they look
up) waits for each plugin up to
`PLUGIN_TIMEOUT`, and for all of them up to `VIEW_DEADLINE`; one a
plugin asks for (a widget built on the calendar) up to half that, so it
answers inside the call waiting on that plugin. A plugin
that didn't answer a service in time, couldn't be reached, or answered
`5xx` (a `4xx` is it answering) isn't waited on again: the views answer
at once with its failure, saying since when, and ask it again behind
them, after `RETRY_FIRST`, the wait doubling up to `RETRY_MAX`, until it
answers. A library with a last good answer is shown from it instead, and
refreshed behind as before. Its URL or version changing, its settings
changing, or its stopping ends that. Any read, of either port, that
hasn't begun its answer by `READ_LIMIT` is answered `504`, with an error.

A failure's `kind` says why in terms a view or plugin can act on:
`timed_out` (the plugin, or the server waiting on it, ran out of time),
`refused` (what it talks to refused its credentials), `limited` (it's
limiting the plugin; `retry_after`, when to ask again, if it said),
`not_set_up`, or `unanswered` (none given, and any kind a server doesn't
know). A plugin says it in its error answer (`ErrorBody`), as
`PluginError::refused`, `limited` or `timed_out`; the SDK's
`http::Response::answered` (401/403, 429 with `Retry-After`, 408/504)
and `HttpError::failed` (its timeout) give them. The server passes a
plugin's on unread, and answers from it while that plugin fails.

A capability's payload and answer are opaque to the server, but for the
merged views' items, whose envelope it reads to merge, page and police
them (`CLAUDE.md`, principle 10); the ones
plugins share are typed in `crates/sdk` and the
[reference](reference.md). `indexer.search` takes an `IndexerSearchRequest`
(no query and no IDs: the indexers' latest releases, their feed)
and answers an `IndexerSearchResponse` of `Release`s; `download.submit`
takes a `DownloadSubmitRequest`, sent to the client whose offer is
tagged with the release's protocol (`Release::protocol_tag`, one of
`protocol::ALL`: `http`, `https`, `magnet`, `torrent`, `nzb`, or
`media-page` for a page a downloader takes the media from); `queue` (a `QueueRequest`, managers and
clients alike) answers a `DownloadQueue`; `download.completed`, `download.failed` and
`download.stalled` carry a `Download`: its `media_type` and `item_id` are
the submitter's, when the client can keep them (`Download::item_tag`),
its `category` the one it was filed under, and `path` is where it landed;
another's row for a client's download (a manager's) names it by `client`,
the client's plugin, and `client_id`, its id there, and `external_ids` are
the ids a download has whoever lists it (`Download::shared_ids`): with
either, a screen shows the download once;
`seeding`, said by a client that seeds until the download is done seeding,
keeps it on its client after its import (none: it's removed then);
`note`, on one that finished, says what was left out of it or isn't as
asked, shown beside it (`error` is a failure's, or why it waits);
`source_away`, on a failure that says nothing against the release (its
source didn't answer), has it tried again later, not blocklisted.
A manager hears only its own (`Download::is_for`): its media type, or
naming none, its category; one saying neither is no manager's. `history` takes a `HistoryRequest` and
answers a `HistoryPage` of `HistoryEntry`s. `media.remove` takes a
`MediaRemoveRequest`: the title is its `item_id`; `id` is the removal
request it carries out; files are kept unless `delete_files`. It answers
`TitleRemoved`. `discover` takes a `DiscoverRequest` and answers
`Discovered` lists of `DiscoverItem`s, for whoever asks; a list drawn from
what the plugin's upstream account did ("because you watched") is answered to
`discover.personal` instead, asked and answered alike
([What's one account's](#whats-one-accounts)); `progress` takes a `ProgressQuery`
(the titles asked for, by `items`, of a `media_type`; everything if none)
and answers `Progress`, how far people got with them, partway included
(`ProgressItem::partly`): a viewer's title is asked for alone, and a shelf's
are those `taken_up` (begun or finished), so a provider reads only those it's
asked for; what it answers a shelf is kept for the `cache_secs` it declares,
or the server's usual. Both it and `progress.write` are of
the one upstream account the plugin is set up with: for a user's places the
server asks only a plugin whose account an admin said is theirs (no one said,
nobody's; with no login, the one user's), and doesn't tell the plugin whose.
A plugin asking through the broker is answered whoever's it is;
`progress.write` takes a `ProgressUpdate`, one user's place in a title,
sent by the server to every plugin offering it for the title's media type,
on that user's account, when a viewer saves (`position` 0 to 1, `cursor` the viewer's own token,
`reached_at` when they got there: before now for one reached offline, sent
on since, so date yours by it; one with `ProgressUpdate::problems` is refused).
`sidecar.write` takes a `SidecarWriteRequest`, a title's folder and what
to write there (its details, its artwork), and answers `SidecarsWritten`,
each file written. `release.score` takes a `ReleaseScoreRequest`, releases
and the profile to judge them by, and answers `ReleaseScores`, one per
release in its order, and whether what's on hand meets the cutoff.
`problem.report` takes a `ProblemReportRequest` and answers
`ProblemHandled`. `dashboard.tiles` answers `DashboardTiles`; a tile with
no `source` is credited to the plugin that gave it. `catalogue.search` (a
`CatalogueSearchRequest`) answers `CatalogueResults` and `catalogue.lookup`
(a `CatalogueLookupRequest`) a `CatalogueLookup`: `CatalogueTitle`s, each
an `Item` by `From`, its images the catalogue's own (`plugin-image:`), which
a plugin handing a title on relays ([Artwork](#artwork)).
`catalogue.tagged` (a `CatalogueTaggedRequest`: a tag's prefix and value,
as items carry them, of a media type or any, optionally since a date) answers `CatalogueResults`, the titles carrying
it, released since then or not dated yet. `library.import` takes a `LibraryImportRequest` and
answers a `LibraryImportReport`: another manager's `catalogue.export`
taken on. `download.import` takes a finished `Download` (no
`item_id`: that was the caller's; `identified`, the candidate it's to be
filed as, when the caller knows) and answers `DownloadImported`, the title
it was filed under; a manager imports on `download.completed` only what's
its own or nobody's (no `item_id`) among its downloads, so another's is handed over, never
imported twice. `download.review` takes a `DownloadReview`, a file its
importer doubts, and answers `ReviewHeld`: held, a person's pick goes
back to the importer as a `download.import`; `withdrawn`, the importer asks
no more, and the file waits no longer unless a person acted on it. `GET /api/v1/broker/providers` says who a call would go
to, calling none. `identify` (a manager's, `one` per media type) takes an
`IdentifyRequest` of items, each a name and what else is known, and
answers `Identified`: per item, `Candidate`s best first, each a media
type, a title, catalogue ids, the parts it is (by `ItemPart` id; none,
the whole title), a 0-100 confidence and its `Evidence`; none
when it isn't the manager's. It names and never places (that's an
import). An offer's tags are the file extensions the identifier reads
(lower case, no dot): a caller that doesn't know a file's type asks
those of the file's kind (`merge`): the format `file.tags` says it is, else
its extension; every one for a file neither names. An identifier's corpus is
`IdentifyCase`s, held to their claim by `IdentifyCase::check`. `identify.hints` (`all`) takes the same
`IdentifyRequest` and answers `IdentifyHints`: what an outside service
knows of each item, its catalogue ids and what said so; a manager weighs
them into its candidates. A manager asks about a few items a call (and
hashes their files as it does), stops when nobody answers, and counts a
provider's failure or unreadable answer among a scan's failures. A provider offers it only for the media types
it knows, so no other media type's files reach it. `file.tags` (`one`, of
no media type) takes a `FileTagsRequest`, files by name, with where each is
and the tags its folder gives it, and answers `FileTags`: per file, the
tags it may have, surest first, each `prefix:value` with a 0-100 confidence
and why. It says what kind of file it is, never which title. `format` is
the extension its content goes by; another prefix is a media type's field's
id (`platform`). A file goes by a prefix's surest tag when that's at least
50 and no other is as sure (`TaggedFile::sure`); from 90 (`file_tag::READ`)
the file's own bytes say so, below it its name or folder. `unread` says why
its bytes weren't read: it's asked about again. Who asks keeps the answers, by
file, until the file changes, and a person's corrections before them, by
content (`palantarr_manager::file_tags`). A tag but `format` is among an
item's `asset_types` as it is, so a viewer takes it by naming it in
`accepts`; a format is there as its content type. `llm` takes an `LlmRequest`
(a `task` its offerer routes by, a `prompt`, and optionally `system`, `json` and `max_tokens`) and answers an
`LlmAnswer`: its `text`, the `json` object when one was asked for, and the
`connection` and `model` that answered.

## What's one account's

A plugin signs in to its upstream with one account. What it draws from what
that account did (its suggestions, how often it played a title) is one
user's, and the plugin says which that is, with `personal: true` on:

| On | What the server does |
| --- | --- |
| An offer | Asks it only for the user whose account an admin said that is; never for a plugin asking as itself. `discover.personal` is always offered so |
| A media type's or a dataset's field | Leaves the field and its values out for everyone else, in the library, search and the dataset's rows |
| A report | Shows it to nobody else |

The server doesn't guess: what isn't marked goes to everyone. Mark a whole
offer, not a payload, which it doesn't read, so a plugin asking for `library`
or `search` through the broker gets personal fields too: keep those to the
caller. Leave personal values out of anything that can't be marked (a
subtitle, a Home list). `progress` and `progress.write` are kept to the
account's user unmarked. With no login the one user is shown everything.

The other way round, an offer whose answers are the same whoever asks says
`everyones: true`: the server then asks for its `library` once for every
user. Unset, each user's is asked for, and none is taken for another's;
titles answered alike are still kept once. Set it only where who asks is
never read and the upstream account isn't one user's: [the conformance
check](rust.md) asks as two users and holds the answers to be alike.

## Items and fields

An **item** is one thing (a film, a book, a series) in terms any media type
fills in: `id`, `media_type`, `title`, and optionally `subtitle`,
`overview`, `image` (a `plugin-image:` reference, see [Artwork](#artwork)), `link` (to it in the
upstream app), `available` (on hand, not just wanted), `added_at` (when it came in, or its
newest file did; none, its files' `imported_at`), `content_rating`
(see [Policies](plugin-api-and-policies.md#policies)), and `fields`.

`fields` is the rest of its metadata, by field id: `{"year": 1999,
"genre": ["Action"]}`. Which fields a media type has is declared in the
manifest, so the app can show, filter, sort and group by them without
knowing any of them:

```json
{ "id": "year", "label": "Year", "kind": "number" }
```

Kinds: `text`, `number`, `date` (`YYYY-MM-DD`), `enum` (one of a small
set), `tags` (a list of strings), `rating` (0 to 10), `bytes` (a size, in
bytes: `Field::size()`'s `size_bytes`). `filter`, `sort` and
`group` (all true unless set false) say what the app offers for it. Fields
with the same id are one field, across plugins and media types: name them
plainly (`year`, `genre`, `rating`) so they line up.

A `tags` field is a tag: its id the prefix, each value a tag. Prefixes
are singular (`genre`, `author`, `director`, `cast`, `studio`,
`collection`), declared with the SDK's constructors where one fits
(`Field::genre()`), each media type's by its plugin. The library is
filtered by them across media types: its page takes `<prefix>:<value>`
terms in `q` (`genre:horror author:"Ana Bell"`), each matching an item
one of whose values of that declared field is the value, whole, ignoring
case; a type that declares no such field has none. Terms are all asked;
the rest of `q` is the text search. `tag` is the server's: it declares
it for every type and adds a user's own tags (kept per user, against the
item's `external_ids`) after any a plugin gives.

An item's `id` is the plugin's own, stable, and the same in the library,
search, lookup and requests (an integration's is usually its upstream's).

`media_type` and the keys of `external_ids` (an id's scheme: the
catalogue it's from) are names plugins agree, opaque to the core: items
of one media type with an equal `external_ids` pair are one title. The
names more than one plugin uses are constants in `crates/titles`
(`media_type`, `scheme`); one only a single plugin uses is that plugin's
own constant until another needs it. Services are named in the SDK's
`service`.

`files` are the files it's in (`ItemFile`), each with the `release` it
came from where that's known (`FileRelease`: its name, and its indexer,
quality, and when it was grabbed and imported). `variants` are the named
variants it has or may be asked for, `available_variants` those on hand:
a file's `variant` says which it is.

## Artwork

An item's cover comes from the plugin holding it, its own art streamed
through `GET /v1/images/{ref}` (`image` a `plugin-image:<ref>`, from the
SDK's `image_ref`), or from the catalogue for its media type, matched by
its `external_ids`: a plugin offering `artwork` declares the schemes
(`artwork_schemes`) and roles (`artwork_roles`) it answers for, and is
asked only about items of the media types its offer covers. It answers
`plugin-image:` references it serves itself. The server asks the
`artwork` providers in an admin's order and fills only the roles an
item lacks: its own image and `artwork` go first. It keeps no copy of an
image. A part (`ItemPart`) may have an `image` too, a `plugin-image:`
reference as an item's is (a season's poster, an episode's thumb). A
plugin never links an image elsewhere, and never reaches another
plugin's upstream for one; nor does every plugin that can find art
offer it, nor one plugin for all media.

A plugin that keeps art beside its media (a native manager writing a
title's sidecars) declares a need of `artwork` for its media type, asks
the providers through the broker, and reads the image a provider
answers through the server (`GET /api/v1/plugin-images/{plugin}/{ref}`,
[Plugin API](plugin-api-and-policies.md)).

A provider may take art from a title's own file, a frame of a video say. It
declares `artwork_from_files`, and marks such an answer `from_file`: art any
other provider has goes before it, whatever their order. It's asked by a
lookup naming the title (`item`) and what its files open as (`asset_types`):
the plugin holding the title is waiting on the answer, so it can't be asked
then. The provider answers a reference at once and does the work when the
image is read, which the server allows longer than another call. Pages ask by
`external_ids` alone, so they never ask a provider that declares
`artwork_from_files` and no `artwork_schemes`: its art reaches them once the
plugin holding the title has kept it. A title with no ids is asked about in
no other way.

An indexer with a picture of what it offers names it in the release's
`external_ids`, by a scheme of its own (its plugin id), and offers
`artwork` for that scheme: a manager importing the file asks by the
release's ids after its title's.

A plugin that hands its screens what other plugins answered it (a
capability's answers, in its own app's answer or as its own items) hands
out their images as its own: a `plugin-image:` reference is the answering
plugin's, and a screen in a frame shows only its own plugin's images. The
SDK's `relay` does both halves: `Relayed::image` (in an item,
`Relayed::image_ref`) gives each `plugin-image:` reference as one of the
plugin's own (`relay/<capability>/<media type>/<plugin>/<ref>`), and
`relay::image`, from its `GET /v1/images/{ref}`, reads it from the plugin that gave it through the same
route, for a capability its need of is approved, with the source's
`Cache-Control` and `ETag`.

## Browsing a library by a field

A table in a media type's `tables` is a file's name with no path, and columns
with a heading each, no two alike
([Storage](settings-and-storage.md#as-another-program-reads-it)).

A media type's `browse_by` names one of its own `fields` (one offered to
filter and group by): the sidebar lists the field's values under the library,
each opening it filtered to that value.

- The values are those of the items the user may see, wanted ones too, with
  the labels and icons the field's `options` give them: the most common
  ones, and the rest in place once asked for.
- Name one with a short, settled set of values (`genre`, `platform`), not
  one that grows with the library (`author`, `director`): those stay
  filters. A source's own subject headings are `subject`, not `genre`.
- A field with fewer than two values lists none.
- A plugin offering a library names one for each media type of it (CI checks
  that those here do). When several offer the type, the field most of them
  name has it; of as many, the first's by plugin id. A field that is another user's (`personal`) is passed over.
- Each user can turn it off, for each media type.
- The view listing media types (`by_media_type`) gets `filter.<field>=<value>`
  or `group=<field>` in its route.

Name a field people look for things by, with few values or a clear favourite
few; leave it out otherwise.

## Icons

A media type's `icon` is a `data:image/` URL (a small SVG, usually), since the
browser can't reach a plugin. When several plugins offer a type, the first
by plugin id with an icon wins; with none, the app draws a coloured dot.

## Requests

The [Requests plugin](../../../plugins/palantarr-requests/docs/README.md) keeps each user's requests
and handles approval; a media plugin with the `request` capability acts on
approved ones. `POST /v1/requests` adds the item upstream (e.g. adding the
item and searching for it) and answers where it stands: `requested`,
`approved` (taken on, on its way), `declined` (with a `message` saying why)
or `available`. Asking again for something already asked for, or already
there, isn't an error: answer with where it stands. `POST /v1/requests/status`
answers for many items at once to keep request status current; an item left
out counts as `requested`. A plugin that takes a request's `parts` offers
`request.parts`, listing them, those it holds `available`; one that doesn't is
asked for whole titles only. Its statuses are then of the parts asked about.

## Manifest rules

The server refuses to register a plugin whose manifest has problems, and
answers with what they are (a Rust plugin also logs them when it starts):

- the plugin's id, and each view's, fill's, dataset's, report's, check's, job's
  and doc's id, is lower-case letters, digits and hyphens, starting with a
  letter;
- no media type, view, slot, fill, dataset, report, check, job, needed
  capability, or doc id is declared twice;
- each of its `requires` is a feature's name, once;
- each `offers` / `needs` capability and `subscriptions` pattern uses valid
  lower-case names (or `*` / `<prefix>.*` for subscriptions); no capability
  starts `acts-with.`, `hears.`, `runs.`, `fetches.` or `threads.` (the names of
  approvals);
- each of its `programs` is named in lower-case letters, digits and hyphens,
  once; its templates' ids are unique, their slots named once, each
  `path` slot under one of its `directory` settings, each `program` part
  another of its programs; a download source is `https`, with a SHA-256;
- each of its `file_sets` is named so too, once, says what it's for and has
  files, each at a path of its own: `https`, with a SHA-256 and a size;
  an `android` app's `package` (and an intent's `action` and `activity`)
  is a dotted name, its intents' ids unique, their parts literals and
  slots only, each extra's key its own;
- each of its `user_collections` is a collection's name, declared once;
  a `device_only` one takes no `on_conflict`;
- each scheduled `job` declares either `interval_secs` (`>= 10`) or a valid
  5-field UTC `cron` expression (not both);
- a slot's id is `<plugin id>.<name>`, and it accepts at least one kind;
- a fill in one of the shell's slots is of a kind that slot takes;
- icons are `data:image/` URLs;
- a `ui.module` is a relative `.js` path with no `..`, and a `ui.element`
  is a valid custom element name (lower case, with a hyphen);
- a `doc.path` is a relative `.md` path with no `..`;
- a declared use holds: a `downloader` offers `download.submit`, an
  `indexer` `indexer.search`, and `access` is a `policy`.

`uses` says what a plugin is for (`manager`, `downloader`, `indexer`,
`media_server`, `source`, `metadata`, `requests`, `notifications`,
`access`, `views`, `tools`), for the Plugins page; what it offers adds
more (`Manifest::uses()`). A Rust plugin's binary prints its manifest with
`--manifest`, and its answers with `--answer <capability> <payload>`,
`--fill <id> <context>` and `--app <path>` (a `GET`): the static demo's
fixtures are the demo plugins' answers (`.github/scripts/sync-fixtures.mjs`).

`upstream: local` says the outside tool it talks to usually runs on the
local network or in the cluster (self-hosted). The registry index carries
it, and the store's Helm instructions then name a
`networkPolicy.upstreams` peer to fill in: the chart's network policies
let a plugin reach only the public internet.

In Rust, start a manifest from `Manifest { id, name, version, ..,
..Default::default() }`, so a field added to the contract later doesn't
break the plugin.

Within `v1`, changes are additive only: new optional fields, new
capabilities, field kinds, statuses, sections and fill kinds (which older
servers ignore or show as the nearest they know). A breaking change is `v2`.
CI holds it to that (`.github/scripts/check-contract-additive.mjs`): it
compares `contract.schema.json` with the one last merged, and with the last
release's, and fails on a field, type or value gone, a type changed, or a
field newly required.

Until the first release a deliberate change is accepted by the line the check
prints, with why, in `.github/contract-breaks.json`. That ends by itself at the
first `v*` tag: what a release has is never accepted away, only what was
merged since it.

### Of different ages

A server drops a field of a manifest it doesn't know, without a word. For
most that's harmless; for `personal`, which keeps a value to its user, it would
show it to everyone. So a manifest's `requires` names the features the plugin
can't do without, and a server that lacks one refuses the registration
(`422`, `{"error", "lacks", "features"}`), shows nothing of the plugin, and
says so in the Doctor (`plugin-refused:<id>`). The store and an install refuse
it the same way, before it runs.

| Feature | Declared by |
| --- | --- |
| `personal` | `personal` on a field, an offer or a report |
| `session-viewers` | a viewer opening as a `session` |
| `devices` | `on_devices` |
| `programs` | `programs` |
| `file-sets` | `file_sets` |
| `data-version` | `data_version` ([The data's version](settings-and-storage.md#the-datas-version)) |
| `user-collections` | a collection in `user_collections` with more than its name and `label` |

The SDK names what a manifest declares; a plugin written without it names them
itself, and the conformance check fails one that doesn't. A plugin adds a name
by hand only for what its code relies on and its manifest doesn't show.

A plugin that can do without one leaves out what uses it where the server
hasn't got it. In Rust, `runtime::server_has("session-viewers")` in
`manifest()`: refused once, it registers again without. It says yes until the
server has said what it has.

The list is `crates/sdk/src/features.rs`. A test holds it to the schema: a new
field or value of a manifest is a feature, or is written down as one an older
server may drop (`crates/sdk/tests/features-droppable.txt`). It covers what a
manifest declares, not what a plugin answers.

## Besides answering

What `crates/sdk`'s runtime does for a Rust plugin, and a plugin in any
other language does itself:

- **Registers** with `POST /api/v1/plugins` on the plugin port every 30
  seconds; after a failure, again in a second, doubling up to 30. It keeps
  the key it's answered, and sends it when it registers again. See [Registering](overview.md#registering).
- **Answers only the server**: a call without its key in
  `X-Palantarr-Key` gets `401` with `Connection: close` (a connection
  routed to it by another plugin's stale address is made again), except
  `GET /v1/manifest`, `GET /healthz` (`200`) and `POST /v1/registration`
  (`202`).
- **Registers again** when the server answers one of its calls `401` (a
  restarted server), then retries the call once; and, at most once a
  second, when called with a key it doesn't hold (its last answer lost).
  One registration at a time.
- **Acknowledges an event, then handles it**: `POST /v1/events` is
  answered `202` once the event is read, and `on_event` runs after, so
  the server's 15-second wait covers the delivery, not the work. Handling
  32 already, it answers `503`, and the server delivers it again (a
  few times, soon after). A handler's error is logged, not retried: the
  server delivers again only what wasn't taken. Events aren't ordered.
  Stopping, it waits up to 10 seconds for handlers still running. A
  hosted (WebAssembly) plugin answers the same way and works on within
  its call's deadline.
- **Says it stopped**: on SIGTERM, `POST /api/v1/plugins/stopped` with its
  key (`204`), then registers no more. See [Registering](overview.md#registering).
- **Without a server** (no `PALANTARR_SERVER_URL`) it answers this machine
  only: nothing checks a caller's key then.
- **Resolves its settings**: environment, then stored, then default,
  fetching the stored ones when `settings_version` changes. See
  [Settings](settings-and-storage.md#settings).
- **Acts for the caller**: a call it makes while answering sends back
  `Authorization: Bearer <key>`, the call's `X-Palantarr-Grant` and
  `X-Palantarr-Chain`. See [Plugin API and policies](plugin-api-and-policies.md).

## In-process WebAssembly transport

A plugin can also compile to a WASI 0.2 (`wasm32-wasip2`) component exporting
`wasi:http/incoming-handler` and run inside `palantarr-server-wasm` using the
exact same `/v1/...` HTTP endpoints and JSON shapes. Declare any outbound
hostnames the component needs to reach in `Manifest.allowed_hosts` (exact host,
`host:port`, or `*.domain`); requests to unlisted hosts are denied by the host,
and a listed host must resolve to public addresses only. Hosts on the user's
own network come from settings the admin fills in (a URL setting).
Hosted plugins register with `install: { "kind": "wasm", "name": "ui" | "declarative" | "disk" | "followed" }`.
See [Setup](../../administering/deployment-modes.md) and
[Writing a plugin in Rust](rust.md#webassembly-component-in-process-mode).

## Plugins for devices

`Manifest.on_devices` says a device keeping a copy of its server may run the
plugin itself, so its screens work with that server out of reach. The
device takes the module from the server: a hosted plugin's is the one it
runs; one running elsewhere serves its own at `GET /v1/module`. Such a
plugin with no module isn't offered. On the device it's hosted with nothing
approved and its `allowed_hosts` shut
([what it may do](../../administering/security.md#plugins-a-device-takes-from-its-server)),
and off until switched on if it offers any service, so it suits a plugin
of screens that needs only the plugin API. The Rust SDK serves
`/usr/share/palantarr/module.wasm` by default (`Plugin::module`).

| `on_devices` | |
| --- | --- |
| `no` | Only on the server: what it is unsaid. |
| `always` | Each device takes it by itself, and each later version. |
| `on_request` | The device's user installs it, updates it and removes it: no version comes by itself. For one that's given something of the device's, its folders say. |
| `on_request_for_shared_folders` | The same, for files other programs keep on the device. One whose system hides those from the app (Android) isn't offered it, and one installed there before is said to do nothing for them. It's told by the system, not by a folder: files hidden in one that opens can't be found out. |

One a server or a device doesn't know goes to no device.

## Distributed tracing (optional)

`palantarr-server` attaches W3C Trace Context headers (`traceparent` /
`tracestate`) to every outbound `/v1/...` call. Third-party plugins are
encouraged (though not required) to extract `traceparent` on incoming requests
and forward it on callbacks to the server's plugin API (`:8081`) and upstream
media services so one user action appears as a single end-to-end trace. Rust
plugins using `palantarr-sdk`'s `runtime::serve` get this automatically.
