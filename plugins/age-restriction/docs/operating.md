# Using Age restriction

Part of [Plugins](../../../docs/operating/plugins.md).

**Age restriction** hides titles from people who shouldn't see them. It adds
nothing to browse; it changes what other screens show.

## If you are limited

Titles above your age limit, titles with no age rating (if your limit hides
those), and whole media types your limit hides are left out of Library,
Search, Calendar, Discover, Home and the counts. You can't request a title that is
hidden from you. If something you expect is missing, ask an administrator.

## Setting limits

People with permission to manage users get **Age limits** in the Admin part of
the sidebar. A limit has:

- **Maximum age**: titles rated above it are hidden; blank means no maximum.
- **Unrated**: show or hide titles with no rating.
- **Media types**: hide whole types.
- **Field rules**: one per line, as `field:deny=a, b` or `field:allow=a, b`
  (for example `genre:deny=Horror, Thriller`).

Set a limit per group, or give a user their own, which replaces their group's.
**No limit** clears a group's limit; **Group's** returns a user to their
group's. A user with no limit and no group limit sees everything.
