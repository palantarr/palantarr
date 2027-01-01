# Using Activity & Discovery

Part of [Plugins](../../../docs/operating/plugins.md).

**Activity & Discovery** adds three screens to the sidebar that combine what
your other plugins report, and two **Home** widgets.

## Activity

Shows everything downloading right now, across all your download tools, with a
progress bar, status, size, time remaining and the plugin it comes from. It
updates as downloads change; **Refresh** reloads it by hand. If a source can't
be reached, a notice lists it beside the items that did load. A download several
plugins list (a manager and its download client, say) is one row where they
say it's the same one: titled as the manager has it, with the client's progress
and **Remove**. Where nothing they say settles it, each has its own. The line above
the list counts what's there by status. A failed download says why, or that
its plugin gives no reason. One that finished with something left out says what.

People with permission to manage plugins or approve requests also get a
**Remove** button on a download client's own rows, which takes the download
off that client. A manager's or another tool's row for a title has none.

## History

A newest-first timeline of what was grabbed, imported, failed or deleted. Use
the **All**, **Grabbed**, **Imported**, **Failed** and **Deleted** buttons to
filter by event, and the plugin picker to look at one source.

## Discover

Tabs for **Trending**, **Popular**, **Upcoming**, **Recommended** and
**Recently added** (plus any other lists your plugins provide), shown as
cover cards. What a media server suggests from what its account watched or
read is there only for the user that account is.
A title already in your library is marked **In library**; otherwise
**Request / Find** opens Search for it. **Open** goes to the title's own page
when its source gives one.

Administrators also see a **Retention rules** tab for rules that flag watched
media for cleanup, with **Preview matches** to see what a rule would catch
before saving. Rules start as dry runs, which only report. When the saved
rules can't be read the tab says so, with **Retry**, and offers nothing to
save over them.

## Home widgets

- **Active downloads** lists current downloads and links to Activity.
- **Discover** shows one list; choose which in the widget's options.
