# Reports plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Installed from the store ([Managing plugins](../../../docs/administering/plugins.md));
source: `plugins/reports`. It asks for the `llm` capability, and to act
with `manage_plugins` (`acts-with.manage_plugins`) to show an admin the
datasets and reports gated to admins; an admin approves both at install or in
its details. Unapproved, those are left out.

Lets users build and save custom reports over the merged library, calendar,
and any live datasets contributed by installed plugins. It adds a **Reports**
view with built-in templates, plugin-contributed canned reports, and saved
reports on the left, and an editor with live preview and CSV export on the
right.

## Report definition

| Option | Details |
|---|---|
| **Series** | One or more series, each with a source, measure, grouping and filters |
| **Source** | `library` (merged library), `calendar` (merged calendar over the window), or `dataset:<plugin>:<id>` (a live plugin dataset) |
| **Measure** | Count, or sum / average of a numeric field |
| **Group by** | Any field, or `week` / `month` (for calendar or dated dataset entries); multi-tag rows count in each tag |
| **Filters** | `field op value`: `=`, `≠`, `in` (comma-separated), `contains`, `>`, `<` |
| **Media type** | One media type, or all types (for library/calendar series) |
| **Calendar window** | Next or last N days |
| **Render** | Stat, bar, pie, line, table, or plain text |

Every library row exposes `title`, `media_type`, `plugin`, and `available`
(`yes` / `no`) alongside plugin-declared fields; calendar rows add `label`
and `at`; dataset rows expose the fields declared by their contributing plugin.

## Permissions

| Action | Requires |
|---|---|
| View and run reports | `browse` |
| Save personal reports (in per-user plugin storage) | `own_settings` |

Built-in reports are templates: saving one creates an editable copy under a
new name. Its route accepts `report` (a report name to open). Datasets or
plugin reports the server doesn't list are named beside the list, and a
name isn't saved while the plugin reports' names can't be read.

## Running separately

`palantarr-plugin-reports` serves it as a standalone service; it also ships as a
WebAssembly component (`palantarr-plugin-reports-wasm`).
