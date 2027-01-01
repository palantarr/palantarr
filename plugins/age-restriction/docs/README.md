# Age restriction plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

Installed from the store ([Managing plugins](../../../docs/administering/plugins.md));
source: `plugins/age-restriction`. It asks to act with `manage_users`
(`acts-with.manage_users`), which an admin approves at install or in its
details.

Limits what each user sees by age. As a
[policy](../../../docs/developing/plugins/plugin-api-and-policies.md#policies), the server filters out
restricted items from every merged answer (library, search, calendar, Home
widgets, counts) and from what plugins acting for that user receive.

| Contribution | Who sees it |
|---|---|
| **Age limits** (view, beside Plugins): per-group defaults and per-user overrides | `manage_users` |

A limit sets:

- **Maximum age**: items whose `min_age` exceeds the limit are hidden.
- **Unrated items**: whether items without a `min_age` are allowed or hidden.
- **Hidden media types**: whole media types hidden outright.

A user's own limit overrides their group's limit; with neither set, nothing
is hidden. Items are rated by their plugins (a plugin that sets no rating
leaves items unrated).

A user cannot request items their limit hides: the server looks up the item's
rating from its plugin (counting items that cannot be looked up as unrated)
and refuses hidden items.

Policies fail closed: if the plugin cannot read its limits, it does not
answer and the server shows that user nothing rather than unfiltered results.

## Running separately

`palantarr-plugin-age-restriction` serves it as a standalone service; it also ships
as a WebAssembly component (`palantarr-plugin-age-restriction-wasm`).
