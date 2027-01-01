# Using palantarr

Part of the [documentation](../README.md).

palantarr is one home for all your media. What appears in the sidebar
depends on which [plugins](plugins.md) your administrator has enabled and what
your account allows: your media first, then **Activity** (dashboards, reports
and history), folded or open as you leave it.

## Home

**Home** is your personal dashboard. It arranges live widgets contributed by the
plugins installed on your instance — collection sizes, upcoming releases,
request status, and pinned reports — on a resizable grid:

![palantarr Home](../assets/screenshots/home.png)

- **Time range & auto-refresh:** Use the toolbar at the top right to choose a
  shared time window (for time-aware widgets like Calendar and Reports) or turn
  on periodic auto-refresh. Both are kept as yours apart from the layout: until
  you save a layout of your own, you see the default one as it changes.
- **Edit your layout:** Click **Edit** to drag widgets into place, resize them,
  click **+ Add widget** to add more (including multiple copies of the same
  widget with different settings), click **⚙** on any widget to change its
  title or parameters, or click **✕** to remove it. Click **Save** to keep your
  layout in your settings (backed up with Settings Export/Import), or **Reset to
  default** to restore the default layout.
- **Pin reports:** In **Reports**, click **Pin to Home** on any built-in or
  saved report to add it as a live widget on your Home grid.
- **Offline plugins:** If a plugin is stopped or uninstalled, its widgets stay
  in place as an unavailable placeholder until it returns or you remove them in
  Edit mode.
- **Instance default (admins):** Admins see **Set as default** in Edit mode to
  save the current layout as the starting Home for new users and resets.

Click any widget tile or entry to jump straight to that screen.

## Getting around

- **Sidebar:** Switch between Home and any screens provided by your instance's
  plugins. In a narrow window it is a rail of icons. On a phone it is a
  drawer: the button in the top left corner opens it, and going to a
  screen, tapping beside it or `Esc` closes it.
- **Quick jump (`Ctrl K` / `⌘K`):** Click the search box in the sidebar (or
  press `Ctrl K` on Windows/Linux, `⌘K` on macOS) to jump quickly to any page
  or search across your media.
- **Keyboard, remote or gamepad:** The arrow keys move to the nearest
  control in that direction, past a closed list without changing it;
  `Enter` opens it. `Esc` closes what's open, or with nothing open goes
  back (not from inside a plugin's screen, whose own popups it may
  close), as do `Backspace` (outside a text field) and a remote's Back.
  A gamepad's d-pad, A and B are the arrows, `Enter` and `Esc`. A game
  open full takes them all: hold `Esc`, or press Select and Start
  together, to close it. For a
  TV, an admin can add Library's
  [TV frontend](../../plugins/library/docs/README.md#the-tv-frontend), in
  large type.

## Clicking an item

Clicking any item in a list, grid, calendar, or search result opens the
**inspector** panel on the right: its artwork and title, then what you can do
with it (**Play**, **Read** or **Launch** where a viewer handles it, requesting
it, opening it elsewhere), then its fields. The rest is under **Details**.

A viewer opens full screen. **Miniplayer** floats it in a corner while you
browse, and **Dock** keeps it in the bottom bar; **Expand** brings it back.

Where several ways can open an item (in the browser, a program on this
device, streamed from a host), the button tries them in your order for
that media type. One that says it can't right now (a program not
installed, a host down) is skipped for the next, and you're told what it
said; if none can, you're told what each said. The picker beside the
button puts one first, for that kind of item where viewers tell kinds
apart (one platform's games, one kind of book), and says how well each
opens it, where its plugin does; until you choose, the best is first. A title several plugins hold is listed once for each
copy ("Player, from Movies"), and your place in it is the same in all of them;
one kept on this device always plays from here. **Your settings → Ways to open** lists each media
type's order to move up and down, or reset, and each kind's you chose for. The order is yours and this
device's: another browser or the desktop app keeps its own, and a
desktop app keeping a copy of the server keeps each device's with your
settings there.

## Settings vs. Your settings

Settings are split by scope:

- **Your settings** (click your name at the bottom of the sidebar): your
  personal profile picture, your own icon for any media type (over its
  plugin's), what's listed under each library in the sidebar, start page, the order items are opened in (Ways to open), export/import of your personal settings
  as a JSON file, [all your data](my-data.md) to download or bring back, and sign out. Guests keep settings for the current browser
  tab only. A desktop app keeping a copy of its server keeps them in step
  with the server's, the one changed last winning. What a browser remembers between visits (the last page, a
  table's or the library's filters, the calendar's view) it keeps for
  each user apart.
- **Settings** (bottom of the sidebar): settings for this browser window or
  desktop app — which palantarr server it talks to and version details.

A change that the server doesn't keep says **Not saved**, with why; what the
app couldn't load from the server is named in a notice.

## Per-screen guides

For step-by-step guides on each screen available on your instance, see
[Plugins](plugins.md) and the guides listed under it in the sidebar.
