# Calendar plugin

Part of [Managing plugins](../../../docs/administering/plugins.md).

A [default plugin](../../../docs/administering/plugins.md#default-plugins),
installed on first start; source: `plugins/calendar`.

Shows upcoming releases and air dates merged from every plugin with the
`calendar` capability.

| Contribution | Who sees it |
|---|---|
| **Calendar** (view): month grid or list; clicking an entry opens the inspector | `browse` |
| **Coming up** (Home): the next seven days' entries (its Window), up to 12 (its Max items), each opening in the Calendar | `browse` |

The view uses vendored EventCalendar (MIT, `plugins/calendar/vendor/event-calendar`)
and remembers month vs. list per browser. Its route accepts `date` (day to
show) and `open` (`<plugin>:<entry id>`).

## Running separately

`palantarr-plugin-calendar` serves it as a standalone service; it also ships as a
WebAssembly component (`palantarr-plugin-calendar-wasm`).
