# Settings, checks and storage

Part of the [documentation](../../README.md).

## Settings

A plugin declares what it needs set in its manifest's `settings`: `id`,
`label`, `kind` (`text`, `url`, `number`, `bool`, `secret`, `list`,
`directory`, `media_type`),
`required`, `required_group`, `default` (never for a secret),
`description`, `example` (never for a secret: the form's placeholder, and
the deployment files' example). A `list`'s
entries have the `fields` it declares; written as text (from the
environment, say), it's a JSON array, or one entry per comma- or
line-separated item, each its first field's value. An empty list is no
value. A `testable` list gets a Test action beside each entry: the server
sends the entry being edited (its unchanged secrets filled in from the
stored one) to `POST /v1/settings/test/{id}` and shows the `CheckOutcome`
(in Rust: `Plugin::test_setting`).

Settings sharing a `required_group` are required together: the plugin is
set up once any one of them has a value (a plugin that reads either a feed
list or a folder: `Setting::new("feeds", ..).required_group("source")` and
`Setting::new("folder", ..).required_group("source")`).

A `directory` is a folder on the machine the plugin runs on. Hosted in
palantarr as Wasm, a plugin can open only the directories an admin set in
its `directory` settings (never its defaults), under each one's WASI name:
open a setting's path, or a path another plugin reported, by
`palantarr_sdk::local_path`.

A `text` setting, or a list's field, whose values are fixed declares them
as `options`, each a `value` and the `label` it's picked by:

```rust unchecked: Rust, an excerpt
Setting::new("cover", "Cover", SettingKind::Text)
    .options([("hard", "Hardback"), ("soft", "Paperback")])
    .default_value("hard")
```

The form offers them by label, and a value that isn't one is refused with
the options named, or is invalid when the environment sets it. With
`several`, any number of them: text with commas between
(`"hard,soft"`). Case and spaces around a value don't matter: the
plugin reads it as the option is written. A `default` or an `example` is
among them. Leave them out of the `description`.

Text that names what the plugin has a list of, but `options` can't hold (a
template's placeholders, IDs with commas between), is never left out in
silence: the plugin declares a check of the id `settings`
(`PluginCheck::settings()`) and answers it with `CheckOutcome::known`, each
unknown one after its setting's label: `Layout: {x} isn't one of its
placeholders: {title}, {year}`. A `testable` list's test says the same of its
entry. A shipped plugin's text setting that's neither is listed, with why, in
its test group's `open-settings.txt`; CI types a mistake in every other.

A `media_type` is one's id, picked by name from those the server has, a
followed server's included.

Each resolves the same way — first match wins:

| Source | Details |
|---|---|
| The plugin's environment | `PALANTARR_<PLUGIN>_<SETTING>` in `SCREAMING_SNAKE_CASE`: setting `apiKey` of plugin `films-integration` is `PALANTARR_FILMS_INTEGRATION_API_KEY`; a `palantarr-` id says it once (`palantarr-movies`'s `libraryRoot` is `PALANTARR_MOVIES_LIBRARY_ROOT`). Locked in the app. |
| Stored in palantarr | Set by an admin in the plugin's Settings (secrets sealed at rest; see [Security](../../administering/security.md#secrets)). |
| The declared default | Used when neither environment nor stored config provides a value. |

A plugin reports where each setting comes from when it registers. The
registration answer carries `settings_version`; when it changes, the plugin
fetches its stored settings (`GET /api/v1/settings/plugin`, authenticated with
its plugin key; secrets decrypted). A plugin missing a required setting, or
any value in a required group, stays
registered, is left out of merged views (named beside them, with what to set),
and is flagged by the Doctor.

Compose's service, `.env.example`'s lines and the values file's `env`
example for each plugin are generated from its settings (its binary's
`--manifest` and `--env`): `node .github/scripts/plugin-files.mjs`.

In Rust, the runtime handles this automatically: `runtime::settings()` returns
the resolved values (`str`, `number`, `bool`).

## Checks

The Doctor tracks every plugin that has registered: one that stops answering
fails its checks ("not heard from since") until it returns or an admin clicks
**Forget**. Each plugin gets:

| Check | Meaning |
|---|---|
| `plugin:<id>` | Answers its manifest in this contract version |
| `plugin-config:<id>` | All required settings, and one in each required group, have valid values (when it declares settings) |
| `plugin-check:<id>:<check>` | Each check the plugin declares |

A plugin declares its own checks in the manifest's `checks` (`id`, `label`)
and answers `GET /v1/checks/{id}` with `{"ok": bool, "message": "..."}`, e.g.
verifying that the upstream service responds with the configured API key. A
failing plugin check is always a warning (amber, never red). Its answer is
kept a minute, until the plugin's settings change or it sends an event, or
someone opens the Doctor. In Rust: `Plugin::check`.

## Storage

A plugin keeps JSON documents in the server's store via the plugin port
(`8081`):

| Path | Scope | Needs |
|---|---|---|
| `/api/v1/store/plugin/{collection}[/{key}]` | The plugin's own data | Plugin key |
| `/api/v1/store/user/{collection}[/{key}]` | Per-user data for the calling user | Plugin key and user grant |
| `/api/v1/store/users/{user}/{collection}[/{key}]` | Per-user data for the user named (their id) | Plugin key; to write, something kept for them already |

| Method | Target | Behaviour |
|---|---|---|
| `GET` | Collection | A page in key order: `{"items": [...], "next"}`; `?after=` last key, `?limit=` (default 100, max 500), `?prefix=`; fewer when they come to more than 8 MiB |
| `POST` | Collection | A query (below): `{"items": [...], "total"}` |
| `GET` | Key | `{"key", "value", "version", "updated_at"}` (with `ETag: "<version>"`) |
| `PUT` | Key | Writes the JSON body (max 1 MiB): `{"key", "version"}` |
| `DELETE` | Key | Removes the document (`204 No Content`) |

Writes and deletes may send `If-Match: "<version>"` (succeeds only at that
version) or `If-None-Match: *` (succeeds only if absent); a mismatch returns
`409 Conflict` with `{"error", "current"}`. Collection names are lower-case
letters, digits and hyphens (max 64 chars). A plugin can reach only its own
documents.

Per-user data is keyed by the user's id. `user` reaches the caller's while
answering a call for them; `users/{user}` reaches the same documents from a
job, an event or a call for someone else. It writes there only for a user it
already keeps something for (in any collection), `403` otherwise: a plugin
starts keeping something for a user only in a call for them.
`GET /api/v1/store/users?collection=` answers `{"users": [...]}`, the ids it
keeps something for there.

**A user's document never carries a right.** They may write any of theirs
that follows them as they like, from a device (`PUT /api/v1/sync/docs/…`)
or an archive, without the plugin being asked. So:

- Who they are, their group, what they may do, an approval or a limit isn't
  read from one. Ask the server when acting: the call's own user, or in a
  job `GET /api/v1/me?for_user=` (`host.me_of(user)`).
- Check what one says when it's used, not only when the plugin writes it: an
  address to fetch, a path, a size.
- What only the plugin may write (a count, a decision, a queue it works
  through on its own account) goes in its own data, or in a `device_only`
  collection ([below](#following-the-user)), which neither a device nor an
  archive writes.

In Rust: `host.store()`, `host.user_store()` and `host.store_of(user)`, with
`get`, `put`
(`Expect::Any`, `Absent` or `Version(n)`), `delete`, `list` and
`list_prefixed` (a page), `list_all` (every page), `query`,
`query_all` and `count`; `host.store_users(collection)`.

### Queries

A query picks documents by their fields, so a plugin needn't read a
collection to find a few:

```json
{
  "all": [{ "field": "monitored", "op": "eq", "value": true }],
  "any": [{ "field": "status", "op": "eq", "value": "wanted" },
          { "field": "grabs.grabbed", "op": "has", "value": "A.Release" }],
  "sort": [{ "field": "title" }, { "field": "year", "desc": true }],
  "fields": ["id", "title"],
  "offset": 0,
  "limit": 100
}
```

Every `all` filter holds, and one `any` filter if there are any. A
field is a dotted path. `op` is `eq`, `ne`, `lt`, `lte`, `gt`,
`gte`, `in` (one of an array), `has` (an element of an array, a value of
an object, or the field itself) or `contains` (text containing the value,
ignoring ASCII case, in the field or its elements). Numbers compare with
numbers (`true` is 1), text with text, every number before every text; a
missing field is `null`. Sorting puts text in ASCII case-insensitive
order, then by key. `fields` keeps only those; `limit` 0 only counts.
Fewer come when they'd be more than 8 MiB: go on from as many as did (as
`query_all` does) while there are fewer than `total`.

An index makes a filter on a field read the index, not the collection: a
plugin names them in its manifest's `store_indexes`
(`[{"collection": "series", "fields": ["monitored"]}]`), and the server
makes them when it registers.

### A collection with a bound

What a plugin can fetch or make again (an upstream's answers) goes in a
collection named in its manifest's `store_bounds`
(`[{"collection": "cache", "most_mb": 64}]`). Past that size the server lets
go what was used longest ago; a use is a read or a write, to the day. Never put
there what only the plugin has. What it keeps per user has no such bound,
whatever the collection's name.

### The data's version

A manifest's `data_version` is a whole number, 0 unsaid. Raise it when the
version of the plugin before couldn't read what this one writes. The server
keeps the newest that has registered, then:

- An older version of the plugin is refused (`422`, before it has a key, so it
  reaches none of the data), as is installing one. The Doctor says so
  (`plugin-refused:<id>`). Going back means the newer version again, or
  forgetting the plugin, which deletes what it keeps.
- A newer one is asked to bring what's there forward:
  `POST /v1/data/bring-forward` with `{"from": 1}`, the oldest version some of
  it may be of (0 for data from before it was numbered). It isn't asked again
  once it has answered. An error is said in the Doctor (`plugin-data:<id>`),
  and it's asked again at most every 10 minutes; one that stopped before it
  answered, as soon as it's back, three times in a row at most. A plugin with
  nothing stored isn't asked.

It's asked after it registers, so other calls may come meanwhile, and it may
be asked again after stopping halfway: go by each document, not by `from`
alone. In Rust: `Plugin::bring_data_forward(from)`.

A user's document may still be of an older version later: from a device whose
plugin is older, or an archive they bring back. Read those as they come.

### Taking over from another plugin

A plugin that does another's job can have what that one kept. Name it in the
manifest's `replaces` (`["old-id"]`), read its collections as your own, and
number `data_version` on from its. The plugin's details then offer the admin
**Take over from** it, while it keeps anything:

- The one replaced is stopped first (`409` until it's quiet for 65 seconds).
- All its documents, its own and its users', their files and its data's
  version move, or none do. None do when both keep a document of one
  collection and key, or when the data is of a newer version than yours
  (`409`, saying which).
- You're then asked to bring it forward, whatever version it's of: read
  the store afresh there.
- Its settings, secrets, approvals and accounts stay its own. Run again, it
  starts with no documents; **Forget** clears the rest.
- On a device following a server, that server's admin does it, and the device
  gets the documents under the new id.

The app asks `GET /api/v1/plugins/{id}/replaces`, and
`POST /api/v1/plugins/{id}/replaces/{plugin}` moves it (who manages plugins).

### Files of the user's

What's too large for a document is kept as bytes, named by their SHA-256,
beside the store, and named by a document of a collection declared with
`files`: its top-level `file` is `{"sha256", "size"}`. A document naming a
file that isn't held whole is refused (`422`), so send the bytes first.

| Path (`user/`, or `users/{user}/` as for documents) | Behaviour |
|---|---|
| `GET /api/v1/files/user/{sha256}/state?size=` | `{"held", "got"}`: whether it's held whole, else how far it's got |
| `PUT /api/v1/files/user/{sha256}?size=&at=` | The bytes from `at` on (`application/octet-stream`, at most 8 MiB): the state after. Sending goes on from `got`, after a restart too |
| `GET /api/v1/files/user/{sha256}?from=&len=` | A part of one (at most 8 MiB) |

The whole must have the digest it's named by (`422`). A file is 64 MiB at
most (`413`). All a user has, every plugin's files and documents, is 5 GiB at
most; past it, or when the server's disk is nearly full, a file or document
of theirs is refused (`507`), and the answer says which. One no document has
named for 30 days is removed, sooner when its room is needed. A backup
holds those that are named. On a device following a server, a document of
such a collection goes there as it's written, not on the next turn; the
page can say whether it has ([`following()`](ui-and-contributions.md)).

In Rust: `UserCollection::new("saves").with_files()`, and the store's
`file_state`, `put_file_part` and `file_part`.

### Following the user

A device's server that follows another (the app in client mode; see
[Following a server](../../administering/configuration.md#following-a-server))
keeps each user's documents in step with it, both ways, as stored text the
servers never read. A plugin says in its manifest's `user_collections`
how each per-user collection travels; one it doesn't name follows the user
and keeps both copies on a conflict:

```json
"user_collections": [
  { "collection": "paths", "kept": "device_only" },
  { "collection": "progress", "on_conflict": "newest_wins" },
  { "collection": "saves", "on_conflict": "ask_plugin" }
]
```

`kept` is `follows_user` (the default) or `device_only` (never leaves the
device it's written on). A conflict is a document changed on both sides
since they were last in step; `on_conflict` settles it:

| Rule | What's kept |
|---|---|
| `keep_both` (default) | The server's copy keeps the key; the device's is written beside it, on both sides, at `<key>#conflict-<YYYYMMDDTHHMMSS.mmmZ>` (its write time, UTC): list the prefix `<key>#conflict-` to find them and let the user pick (`palantarr_sdk::conflict_key`) |
| `newest_wins` | The copy written last; the other is dropped |
| `ask_plugin` | The plugin's answer to `POST /v1/collections/{collection}/merge`, given both copies (`MergeRequest`); kept on both sides (in Rust: `Plugin::merge`) |

A file goes before the document that names it, both ways: one that can't be
sent or fetched holds back its document, said in the sync's status, and
nothing else.

A deletion is a change like any other. A plugin's own data (`plugin`
scope) never moves.

### What a user takes with them

A user can download all that's theirs, and bring it back here or on another
server ([Your data](../../operating/my-data.md)). Every per-user document of
every plugin is in it as stored, with nothing to declare but a secret: a
collection's `secret` names the top-level fields left out. Its `label`, and
that of one in `names_users`, is what the user calls it (`Saves`): they may
leave it out. Unsaid, it's the collection's name in words.

```json
"user_collections": [{ "collection": "prefs", "label": "How you're told", "secret": ["address"] }],
"user_data": true,
"names_users": [
  { "collection": "asked" },
  { "collection": "limits", "not_theirs": "what each may see is the admin's to say" }
]
```

A plugin that names users in its own store (`plugin` scope) lists each such
collection in `names_users`: given to the user, or `not_theirs` and why, as
they're told. The SDK's `FakeServer` fails a test whose plugin writes a test
user's id (`…@example.com`) in one it doesn't list.

With `user_data`, the server asks the plugin, for the user calling:

| Path | Body | Answer |
|---|---|---|
| `POST /v1/user-data/take` | | `UserData`. `docs`: for a per-user document, its `title`, the `item` it's of, and `plain`, which of it is a file another program reads and by what name. `records`: what the plugin's own store holds of them, with no other user's name in it |
| `POST /v1/user-data/bring-doc` | `BringDoc`: a document from an archive, the item it was of (`from`) and that item here (`to`) | `BroughtDoc`: the `key` and `value` to keep, which the server writes |
| `POST /v1/user-data/bring` | `BringRecords`, the records with their items as named here | `RecordsBrought`, for each in order: `added`, `there` (already), or `refused` and why |

An archive is a file anyone may have written. Take what's in one as the
caller's own: whose it is, their group and what they may do come from the
call, never from the archive, and a decision someone else made isn't brought
back. Without `user_data` a plugin's documents are brought back as
they were.

In Rust: `Plugin::take_user_data`, `bring_user_doc` and `bring_user_data`.

### As another program reads it

The archive has the same data as tables too (`tables/*.csv`), written by the
server with nothing to declare: one a media type, of the user's places and
tags, and one a collection, of the documents and records whose `title` or
`item` the plugin says in `take`, a column for each plain field.

Where other programs import a layout of their own (a film diary, a reading
site), the media type says it in `tables`, and that's written as well:

```json
"tables": [{
  "file": "Movies (watch log)",
  "rows": "finished",
  "columns": [
    { "heading": "Title", "from": { "kind": "title" } },
    { "heading": "imdbID", "from": { "kind": "id", "scheme": "imdb" } },
    { "heading": "WatchedDate", "from": { "kind": "finished_at" } }
  ]
}]
```

`rows` is `started` (the default: finished or not) or `finished`. A column is
`from` its `title`, an `id` of a `scheme` (of one `length`, where a scheme has
two), a `field` of the item, the day `finished_at` (`slashes` for
`2026/03/01`), its `state` as two words (`finished`, `started`), or the user's
`tags`. Of several plugins' tables of one name, the first's (by id) is
written.

In Rust: `MediaType::table`; `palantarr_titles::table::logged` gives films, books
and audiobooks theirs.

### Storage of a user's own

A plugin that offers `own-storage` reaches storage that's a user's: a cloud
drive, a server of theirs. The server keeps copies of what's theirs in it
([Your data](../../operating/my-data.md#copies-in-your-own-storage)): it holds
each user's link, sealed, decides what's put there and when, and is the only
caller. The plugin keeps nothing.

| Path | Body | Answer |
|---|---|---|
| `POST /v1/capabilities/own-storage` | `{}` | `StorageKinds`: each kind and the fields that link one, declared as settings are; `not_ready`, why none can be used yet |
| `POST /v1/own-storage` | `StorageLink`: a kind, and its fields filled in | `StorageOpened`: an id no one could guess. The credentials are in this call alone; what's open and unused is closed |
| `GET /v1/own-storage/{id}/files?depth=&under=` | | `StoredFiles`: those at most `depth` parts down, all without it; `under` a folder |
| `PUT /v1/own-storage/{id}/file/{path}` | the bytes, with a `Content-Length` | `204` once it's there whole; folders are made |
| `GET /v1/own-storage/{id}/file/{path}` | | the bytes |
| `DELETE /v1/own-storage/{id}/file/{path}` | | `204`: the file or folder is gone, or was |
| `DELETE /v1/own-storage/{id}` | | `StorageClosed`: fields to keep another value of, such as a sign-in the storage renewed |

A refused sign-in is an error of `kind` `refused` (`PluginError::refused`), and
an error's text is shown to the user: no credential in one, or in a log. A user
says where it connects to, so it goes through the SDK's outbound guard
(`outbound::Reach::Public`), but for what an admin allows.

In Rust: `Plugin::own_storage`, answering an `OwnStorage`; in a container, not a
component.
