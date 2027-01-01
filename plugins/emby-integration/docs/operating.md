# Using Emby

Part of [Plugins](../../../docs/operating/plugins.md).

Emby adds the movies and series on your Emby server to palantarr.

## In Library

Emby's titles appear in **Library** under **Movies** and **Series**, with
artwork. Open one in the inspector to see its details and a **Watch** link
that opens it in Emby. **Play** plays it here: a file your browser can't
play is converted by Emby as it plays, up to 1080p; subtitles inside the
file aren't shown then. Converting on graphics hardware needs Emby Premiere;
nothing else here does.

## Search and Calendar

- **Search** (`Ctrl K` / `⌘K`) includes titles on your Emby server.
- **Calendar** shows recently added Emby entries.

## Home widget

**Recently added (Emby)** lists what was added lately. Add it in **Home**
edit mode with **+ Add widget**; click an entry to open it.

## Elsewhere

- **Activity** can list Emby's recently added titles and the films it
  recommends, and show what has been watched.
- **Reports** includes **Emby library counts**, a chart of items by kind.
- Downloads of a title's file, subtitles, poster and metadata are offered
  where your instance and your account allow downloads.

## How far you got

What the Emby account in this plugin's settings started and finished shows
in palantarr (a title's place, **In progress**, **Finished**, **Continue**)
only for the user an admin says it is, under **Whose account it is** there:
until then, for nobody. What Emby recommends that account is theirs too.
Other Emby accounts can't be linked; their users' places are the ones
palantarr keeps for them.
