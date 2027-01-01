# Library plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

A [default plugin](../../../docs/administering/plugins.md#default-plugins),
installed on first start; source: `plugins/library`.

Shows everything held by library-capable plugins, as covers, a list or a table.

| Contribution | Who sees it |
|---|---|
| **Library** (view, with every media type listed under it in the sidebar): combined library or one media type, with upcoming entries per type | `browse` |
| **Library sizes** (Home): one tile per library-capable media type, linking to its page | `browse` |
| **Continue** (Home): what the user is partway through, opened where they were | `browse` |
| **TV** (premade custom frontend) | `browse` |

The Library root shows every media type together (grouped by media type by
default), with type chips and a plugin picker to narrow the view. Each media
type's page shows that type alone, plus its upcoming calendar entries.

The toolbar works over plugin-declared fields (at the root, fields present in
at least two shown media types, or all fields when narrowed to one type):

| Control | Behaviour |
|---|---|
| **Filter** | By title/subtitle and `<field>:<value>` terms (any filterable field's id, `tag` for the user's own tags; shown as chips, completed from the counts and the user's tags), in-library vs. wanted, and each `enum`, `tags`, or low-cardinality `text` field (with item counts) |
| **Shelf** | What the user is partway through, has finished, or what came in lately; the latest first until sorted |
| **Save as shelf** | The filters set, under a name: a row above the library, and a link in the sidebar for a media type's |
| **Sort** | By title, any sortable field, media type (at the root), or availability, ascending or descending |
| **Show as** | Covers, a list or a table; upcoming entries too |
| **Cover size** | The covers' (and the list's art's) size, in steps |
| **View** | Titles under covers or not; which fields the list and the table show; which shelves are above the library, and the user's own renamed, moved and removed |
| **Group** | By media type or plugin (at the root), any groupable field (multi-tag items appear in each tag), or availability |

On a phone-width screen the type chips, the filter box and a **Filters** button
show; the button, counting the filters set, shows the plugin picker, the other
filters, sorting, grouping and the view, with **Clear** when anything is set.

A shelf is the library page with its filters (`shelf=in_progress`,
`finished` or `added` for those every library has), so it shows what the
library would, on a device offline too. Where the user got to is what's saved
in palantarr and what the plugins offering `progress` say, the latest for
each title: a plugin only for the user whose account it's set up with. An item
is recently added when its plugin says when it came in (`added_at`) or when
its files were imported. The user's own shelves are in their settings, per
media type and for the root.

Items load one page at a time (`/api/v1/library/page`) with **Show more**.
Filter, sort, group and view choices, the size and options too, are remembered per media type (and
for the root), for the user in that browser or app. Clicking an item opens the inspector, where
each value of a `tags` field links to the root filtered by it. Its route
accepts `type` (a media type), `shelf` (one every library has, or the id of the user's own), `open` (`<plugin>:<media type>:<item id>`),
`q` (a query, kept as the root's or the type's own), and `filter.<field>` (a
value) and `group` (a field), which narrow that visit only: what the user
had chosen for the type is kept.

If a plugin fails to answer for a type, the Home tile reads *"not every
plugin answered"*.

## The TV frontend

A premade custom frontend (Settings → Custom frontends, slug `tv`): the
Library and search in large type, with no sidebar, for a screen across the
room and a remote or a pad. Any frontend can have large type (**Large
type** when adding one, `large` in the API).

## Running separately

`palantarr-plugin-library` serves it as a standalone service; it also ships as a
WebAssembly component (`palantarr-plugin-library-wasm`).
