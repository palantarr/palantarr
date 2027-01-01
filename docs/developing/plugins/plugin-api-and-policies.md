# Plugin API and policies

Part of [The plugin contract](contract.md) and the [documentation](../../README.md).

## Building on other plugins

A plugin can use what other plugins provide (a calendar plugin showing every
provider's dates, say) without calling them itself. The server's plugin
port (`8081`) serves these endpoints for a plugin acting for a user:

| Endpoint | Description |
|---|---|
| `GET /api/v1/calendar`, `/library/page`, `/library/summary`, `/search`, `/media-types` | The merged views, filtered by policies, with failures beside results. `?media_types=a,b` (comma-separated; none: all) scopes calendar, page and search: only the plugins offering one of them are asked, so another type's failure is never the view's |
| `GET /api/v1/me`, `/plugins` | Who the plugin acts for ([Me](reference.md#me): their name, group and permissions now) and the live plugins' manifests. On its own account (no grant), `/me?for_user=` names the user, one it keeps something for who signed in (`403` otherwise), with their permissions as far as the plugin may use them (`host.me`, `host.me_of`) |
| `POST /api/v1/plugins/stopped` | The plugin, with its key, says it stopped: its next instance registers at once (see [Registering](overview.md#registering)) |
| `GET /api/v1/doctor` | The Doctor's checks as NDJSON (`application/x-ndjson`): a line per check as it finishes, then `{"health", "checked_at"}` ([DoctorLine](reference.md#doctorline)); `.doctor()` in the SDK collects them |
| `GET /api/v1/users` | Users and groups (requires `manage_users`) |
| `POST /api/v1/plugins/{plugin}/requests`, `/plugins/{plugin}/requests/status`, `/plugins/{plugin}/requests/allowed` | Request fulfilment, status, and policy pre-checks on another plugin, one set up and switched on for requests of each item's media type (`409` if not set up, `422` if it takes none of that type). A plugin asking `status` for itself (no user) needs `request.status` approved for each media type it asks about; an empty list is answered `[]`, nobody asked. On its own account (no grant), a request or pre-check names its user ([RequestFor](reference.md#requestfor) `for_user`): it needs `request` approved for the item's media type, and the user must be one it keeps something for (any, acting with `manage_users`) who signed in and may request; their policies hold, and the plugin taking it is asked by the server, with no one's grant (`host.request_for`, `host.request_allowed_for`) |
| `POST /api/v1/broker/call` | Broker a generic capability declared in `manifest.needs` across matching offering plugins, as the need's `mode` says (`merge`, `one` or `all`); works with or without a user grant. In `merge` and `all`, the answers together are held to what one answer may be (64 MiB): one read past it is a failure. A refusal's own message is passed on up to 8 KiB, else only its status |
| `GET /api/v1/broker/providers` | `?capability=&media_types=a,b`: the plugins such a call would go to (offering it for any of the media types, set up and switched on), in order, none of them called; refused as the call would be |
| `GET /api/v1/plugin-images/{plugin}/{*path}` | `?capability=&media_type=&size=`: an image a plugin serving `capability` (`artwork` for none) serves (its `GET /v1/images/{ref}` for the path, at `size`, full for none), for a plugin whose need of that capability for that media type is approved, of a plugin serving it as the broker would pick it (`403` otherwise; `404` for an image it hasn't). A raster type, at most 16 MiB, with its `Cache-Control` and `ETag`; nothing kept (`host.plugin_image`, `host.relayed_image`, `relay`) |
| `GET /api/v1/kept`, `/kept/{plugin}/{media_type}/{item_id}/file/{*asset_id}` | What a device's server keeps offline ([KeptOffline](reference.md#keptoffline); `?media_type=`: one type's), each item with its files, their sizes and versions; and one of those files, or the part of it `Range: bytes=` asks for. For a plugin whose need of `kept.files` is approved, with a grant or naming its user (`?for_user=`, one it keeps something for), and only for a user who may `download_media`, here and on the server followed (`403` naming what's missing). A server keeping nothing answers `keeping: false`. An item that's not `ready` is still kept, but its files can't be read now (`host.kept_offline`, `host.kept_file`) |
| `GET /api/v1/downloads/{plugin}/{media_type}/{item_id}/assets`, `/downloads/{plugin}/{media_type}/{item_id}/file/{*asset_id}` | An item's files, whichever plugin has it, and one of them, or the part of it `Range: bytes=` asks for (`host.item_files`, `host.item_file`). See [Reading an item's files](#reading-an-items-files) |
| `POST /api/v1/events` | Emit a change event onto the server event stream (invalidates caches, fans out to subscribed plugins, and pushes live updates to browsers over SSE: to the event's `users` if it names them, and only to those whose policies let them see its item, as the plugin's `lookup` describes it for no one); requires only the plugin key; `403` for a kind the SDK keeps to another capability's providers (`events::sent_only_offering`: a download's end to `download.submit`, offered for the event's media type); `422` for a `media.available` naming no media type; `429` past the server's rate |
| `POST /api/v1/events/{id}/hearers` | Which of the user ids in the body would hear the event live (as the event stream decides for each: it's for them, from a plugin they may see, about nothing their policies hide); a user never signed in, or who may not browse, hears nothing, nor, for a plugin not acting with `manage_users`, a user it keeps nothing for. For a plugin that hears the event (`403` otherwise), while the server still holds it (`404` after), at most 1,000 users at once (`413`) (`host.hearers`) |
| `POST /api/v1/policy/check` | Run all active policies over a list of items for the user |
| `GET /api/v1/settings/plugin` | The plugin's own stored settings, secrets included (see [Settings, checks and storage](settings-and-storage.md)) |
| `GET /api/v1/providers/{service}` | A service's live providers, in order |
| `GET /api/v1/datasets`, `/datasets/{plugin}/{id}` | The datasets the user may see, and one's rows |
| `GET /api/v1/reports/templates` | The report templates plugins offer |
| `GET`/`PUT`/`DELETE /api/v1/store/...` | Plugin-scoped and user-scoped document storage, a user's by the caller's grant or by their id (see [Settings, checks and storage](settings-and-storage.md#storage)) |
| `POST /api/v1/launches` | Run one of the plugin's `programs` as one of its templates, with a value for each slot ([LaunchRequest](reference.md#launchrequest)); `201` [Launch](reference.md#launch). See [Programs](#programs). `501` where the server runs no programs, `403` (naming `runs.<program>`) until an admin approves it, `422` for a value its slot refuses, `429` past 16 running |
| `GET /api/v1/launches/{id}` | `?after=n`: how a launch is going, and its output lines after the `n`th; only the plugin that launched it (`404` otherwise) |
| `POST /api/v1/launches/{id}/stop` | Stops a launch: killed, and `stopped` once it ended |
| `GET /api/v1/file-sets/{set}/state/{path}` | How much there is of a file of one of the plugin's `file_sets` ([SetFileState](reference.md#setfilestate)); `POST`, fetches it too, unless it's there or being fetched (`host.set_file_state`, `host.fetch_set_file`). See [File sets](#file-sets). `404` for one it doesn't declare, `403` (naming `fetches.<set>`) until an admin approves the set |
| `GET /api/v1/file-sets/{set}/files/{path}` | That file, or the part a `Range` asks for; `404` until it's fetched (`host.set_file`) |
| `GET /api/v1/host/index` | The registry index the server's build carries, a release's naming the release's own plugins, and that build's version ([CarriedIndex](reference.md#carriedindex)); requires only the plugin key; `404` where it carries none, or is too old to say (`host.carried_index`). For a plugin hosted as a component, which has no files |
| `GET /api/v1/host`, `POST /api/v1/host/install`, `DELETE /api/v1/host/plugins/{id}` | In-process WebAssembly plugin host status and UI-managed install/uninstall (requires `manage_plugins` for writes; `501` on lean builds; `502` when the Kubernetes API doesn't list its pods) |

Every call the server makes to a plugin shows the plugin's key in
`X-Palantarr-Key`; a plugin acts only on calls that do (the SDK refuses the
rest, except `/v1/manifest`, `/healthz` and `/v1/registration`). A plugin written without the
SDK should do the same: another plugin can reach it and send any headers.

A plugin acts **for a user** only when the server called it for that user:
every such call carries `X-Palantarr-User` (their id), `X-Palantarr-User-Name`,
`X-Palantarr-User-Permissions`, and `X-Palantarr-Grant`. The plugin sends its
key (`Authorization: Bearer <key>`) and that grant back. The server leaves the
asking plugin out of what it merges, so it never calls itself. A capability
call also carries `X-Palantarr-Chain`, the plugins answering further up; the
SDK sends it back on broker calls made while answering, and the broker skips
them. See
[Security](../../administering/security.md) for what grants allow.

A need says how it's called (`mode`: `one` answer, or every provider's)
and whether the plugin can work without it (`required`): the Doctor warns
while nothing offers a required need.

## Reading an item's files

A plugin that opens another's item (a program it runs, a reader) finds the
file on a volume they share, or, without one, reads it through the server:

- It needs `assets`, for the media types it reads, approved by an admin.
- It reads for the user it's called for, with their grant (a session's
  too), or, on its own account, for one it keeps something for
  (`?for_user=`). They must be one who may play it: `download_media` or
  `keep_offline`. `403` says which is missing.
- The item's policies are asked as for a download, and a file its plugin
  only converts as it plays isn't listed. On a device, what's kept there is
  what's read.
- The audit log says `media.read` once for each reading, not for each part.

`host.item_file(user, item, asset_id, from, len)` answers those bytes and
the file's size: fewer only at the file's end. It works the same in a hosted
(WebAssembly) plugin, whose memory is small: ask for a few MiB at once.

- **A slow source**: a part has 30 seconds to come in the SDK, and the
  server gives up on a source silent for 60. Ask for less at once.
- **A source that stops** is an error, never a short answer. Ask for the
  same part again, a little later each time.
- **A source that serves no ranges** is read from the start up to 16 MiB;
  a larger file of its can't be read in parts, and says so (`502`).

**For a program that opens a path or an address**, not the server:

| It opens | |
|---|---|
| an `http` address, and seeks in it | `runtime::FileAddress` serves the one file on `127.0.0.1`, at an address no one could guess, until it's dropped. A part that doesn't come is asked for again a few times, then the connection is cut short of its length: a program sees a failed read. Tried with [Demo sessions](../../../plugins/demo-sessions/docs/README.md) |
| nothing, and can ask its plugin for bytes | `runtime::FileReader` reads the one file a part at a time, with the same retries, for one with no network that asks over its own pipe |
| a path only, a small file | read it whole into the plugin's `writable` folder first, saying how far it is |
| a path only, a large file | the volume it's on, mounted. A FUSE mount over `host.item_file` needs `/dev/fuse` and the right to mount, which the plugin chart's pods don't have |

A grant lasts minutes. For work that goes on after its call, keep
`runtime::Acting::now()` and `renew()` it at each later call (a session's
`session_alive`); `acting.run(...)` makes host calls as that user.

## Views over services

A merged view of a service is a plugin's own view whose plugin needs
the service in `merge` mode (Activity's queue and history): no core
change.

With a grant, a plugin has the user's everyday permissions, those of
`browse`, `request`, `own_settings`, `download_media` and `keep_offline`
their group has. `X-Palantarr-User-Permissions` names what they may do now:
go by it, not by `X-Palantarr-User-Group`, which may be a group an admin
made (its id, which never changes). To use an
admin's on the plugin API (`manage_plugins` for installs, `manage_users`
for `/users`), it declares them in its manifest's `acts_with`, and an
admin approves each.

In Rust, the SDK handles this: `runtime::caller()` says who the current call
is for, and `runtime::host()` calls the server (`host.calendar(q, types)`,
`.library_page(types, q, offset, limit)`, `.whole_library(types)` (every
item, a page at a time), `.library_summary()`, `.search(q, types)`, `.media_types()`,
`.plugins()`, `.me()` (the user, with their group), `.doctor()`, `.users()`, `.request(plugin, item)`,
`.request_status(plugin, items)`, `.request_allowed(plugin, item)`,
`.request_for(user, plugin, item)`, `.request_allowed_for(user, plugin, item)`,
`.policy_check(items)`, `.call_capability(&req)`, `.emit_event(&ev)`) with the
right key and grant, registering again if the server restarted. A merged
view's `types` are the media types it's asked for (`&[]`: all): a plugin
asks for the ones it needs rather than filtering afterwards.
`call_capability` and `emit_event` also work outside a user request (such as
from a scheduled job or event handler).
`announce::emit` sends an event if there's a host to hear it, and
`announce::removed` answers a `media.remove` and emits `media.removed`.
A downloader keeps its jobs in a `downloads::JobQueue`: recorded in its
store, run up to so many at once by `pump` (a job a restart interrupted runs
again), a free place going to each category in turn, oldest first within
one, so one category's backlog holds no other back; announced as
`download.completed` or `download.failed`, and answered as `queue` and
`download.remove`; the plugin gives only how one job runs.
A catalogue keeps titles from its upstream in a
`catalogue_cache::CatalogueCache`: fresh for `cacheTtlHours`
(`catalogue_cache::ttl_setting`), then fetched again, and served stale,
noted in its upstream check, while the upstream is down. Memory holds a few
MiB of them; the store keeps those asked for by id, within the bound its
manifest declares (`catalogue_cache::store_bound`, which
`palantarr_catalogue::manifest` declares for it). What a search or a calendar
only found is `found`: held in memory, and stored once it's asked for.
Other answers kept for a while go in a `TtlCache`, which takes how long and how
many: a plugin that keeps something for every title it's asked for, with no
bound, is ended for its memory in a large library.
An image is held whole, so what a plugin asks for while it answers one is read
to 16 MiB and refused past it, and so is an image it makes.

## Programs

A plugin that runs a program outside palantarr (a downloader, a
converter) declares it in its manifest's `programs`: its `name`, its
`purpose`, and each way it runs it (`runs`), an argument list of parts:

- `literal`: passed as it is;
- `slot`: a value the plugin gives at launch, by name, of a kind (`takes`):
  an `id` (letters, digits, `.`, `_`, `:`, `-`), a `path` under one of its
  `directory` settings as an admin set it (where it leads, links followed,
  is checked), one of a `choice`'s values, or an `http`/`https` `url`
  (not `localhost` or written as a local address);
- `program`: another of its programs' approved path, which the server
  fills in (for one program running another);
- `proxy`: the launch's proxy (`http://127.0.0.1:<port>`), which the
  server fills in, after a `prefix` such as `--proxy=`.

Whatever its kind, a value that's empty, starts with `-`, or holds a NUL or
a line break is refused: no value becomes an option. There's no shell: the
arguments are the program's, as built. `get` may say where it's
downloaded for each platform: an `https` URL, its SHA-256 and optionally
its `size`, of the program's own file or, with a `member` (its
`/`-separated path inside), of a `.zip`, `.tar.xz` or `.tar.gz` holding
it. Where an admin approves the program without a path, the server
fetches the one for its machine, refuses any other size or SHA-256,
unpacks the member alone where there is one (refused if it's missing, a
link or a folder), and keeps it.

Only a server on the user's own machine runs programs (the desktop and
Android apps', whether the server or a copy kept of one); any other
answers `501`, "no launcher here". There, an admin approves each
program (`runs.<program>`) with its path on that machine; the approval
holds the file's SHA-256 and the templates as they were declared, so a
changed file or template is refused until approved again. Each launch is
logged with the plugin, program and arguments. The program starts with no
input, a temporary working folder, and only the environment a program
needs to run (`PATH`, the home and temporary folders, the locale), and its
output is kept a line at a time (the last 1,000, each cut at 8 KiB). Each
launch has an egress proxy of its own (`outbound::Egress`, the one a
native plugin runs its programs through), held to public addresses with
every name resolved and vetted by it: it's the program's `HTTP_PROXY`,
`HTTPS_PROXY` and `ALL_PROXY` (lower case too, `NO_PROXY` empty) and its
`proxy` part, and it stops when the program ends.

In Rust: `host.launch(&LaunchRequest::new(program, template).value(slot, v))`,
then `host.launch_status(id, after)` until it's no longer `running`, or
`host.stop_launch(id)`. `ArgTemplate::render` builds the same arguments
for a plugin running the program itself. A hosted plugin's call ends
before a long-running program does: keep the launch's id in the plugin's
store and ask after it from a scheduled job.
`runtime::sleep` waits between asking, in either runtime.

On Android a program is an app, never a file: a program declares it in
`android` (`AndroidApp`), its `package` and its `intents`
(`IntentTemplate`), each with an `id` a launch names as it names a
template, an `action` (`android.intent.action.MAIN` if none), an
`activity` (its whole class name; none, the system's pick), `data` (a
`literal` or a `slot` part, its `prefix` the URI's scheme), a `mime` type
and string `extras`, each a declared `key` with a `literal` or `slot`
value. The keys are the manifest's: a launch's values fill slots only,
checked as a template's are, and a value naming no slot is refused. An
admin approves the app as installed: the grant pins its package and the
SHA-256 of its signing certificates, and a launch is refused once either
changed. A launch answers `201` with the launch already `exited` (handed
to the app; no output, no exit code); one with no such intent is `404`. A
program with no `android` isn't approved there. `IntentTemplate::render`
builds the intent.

### File sets

Files the plugin needs and doesn't ship (what its container runs, or its
viewer loads) it declares in `file_sets`, each set with a `name`, its
`purpose` and its `files`. A file has a `path` of
the plugin's choosing (`linux/x86_64/player`, say, where one differs by
machine), an `https` `url`, its `sha256` and its `size` (at most 512 MiB).
The server only fetches and keeps them, so it needs no launcher and any
server can.

An admin approves the set once (`fetches.<set>`), shown its files' number, size and hosts.
A file is fetched when the plugin first asks (`host.fetch_set_file`),
checked, and then read (`host.set_file`). Until it's there
`host.set_file_state` says how much has come, or why it failed: show
that, with a way to ask again, which retries. A set declared otherwise is
refused until approved again; the files it no longer names are removed.

On a device keeping a copy of a server, a file is fetched from that server,
as approved there, and checked the same. So that an item kept offline opens
offline, the device asks each viewer here that opens it which files it needs
(`Plugin::viewer_needs`, given the item's types and files) and keeps those too.
Name every file the viewer may load for it: it can't fetch another away from
the server.

## Policies

A plugin with the `policy` capability decides which items a user may see.
Before any merged answer goes to a user, or to a plugin acting for one,
the server asks each policy not switched off about the items of the media
types its `policy` offer covers (an offer naming none covers the plugin's
own; a plugin with none, every type): the user's id and group, and each
item's plugin, media type, id, `content_rating` and fields. It drops each
item any policy refuses. A policy covering none of the items isn't asked.
One view may be several calls, of 1,000 items at most, and a policy has four
calls at once, whoever they're for. A verdict depends on its item alone,
never on what else is in the call.
Several plugins' copies of one item (linked by `external_ids`) are asked
about copy by copy, and if any is refused all are dropped: the library
merges them into one item, search and the calendar show each copy.

A widget's list is held to them too: each line about a title the plugin has
names it (`ListItem.item`), and one refused is left out.

Policies **fail closed**: if one doesn't answer, answers the wrong number
of verdicts, or isn't set up, every item it covers is refused, with the
failure beside the rest.

The library's verdicts are kept per user and group, so paging through it
asks the policies once: until a library changes, a policy changes (its
version, its settings, an event it sends, or a write to its stored data),
or the shortest of the policies' lifetimes (`cache_secs`) passes. A
failure is never kept.

An item's `content_rating` says who it suits, whatever its media type:
`min_age`, the youngest age in whole years (the plugin's mapping of its
source's rating, documented on its page), and `label`, the rating to show
as the source gives it. Without a `min_age` the item is unrated. The
server passes it on and never compares one.

A request or a download is checked too, before it reaches the plugin
taking it: the item's rating comes from that plugin (`lookup`), and is
unrated if it can't say: so a plugin offering `request` offers `lookup`, of
what its search shows too. A plugin that keeps requests before sending them on (the
requests plugin) asks first, for the user making the request:
`POST /api/v1/plugins/{plugin}/requests/allowed` (`host.request_allowed`),
or, from a job, for the user it names (`host.request_allowed_for`).
What the user couldn't see answers as if it weren't there. A download
allowed, with its file list, is kept for the user for `DOWNLOADABLE_FOR`
(while the plugin and the policies are unchanged), so a player's ranges
of one file aren't each checked again; a refusal is never kept.

A plugin whose own screens show items it didn't get through the merged
views must ask the policies about them for the user it's showing them to:
`POST /api/v1/policy/check` on the plugin port, with the items, answers a
verdict each (`host.policy_check` in Rust). Showing them unchecked is a
bug.
