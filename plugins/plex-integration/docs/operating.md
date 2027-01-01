# Using Plex

Part of [Plugins](../../../docs/operating/plugins.md).

**Plex** brings the movies and series on your Plex server into palantarr.

## What you see

- **Library** lists them under **Movies** and **Series**. Their inspector
  links straight to the title in Plex to watch it.
- **Play** on a title plays it here. A file your browser can't play is
  converted by Plex as it plays, up to 1080p; subtitles inside the file
  aren't shown then.
- **Search** includes Plex titles.
- **Calendar** shows what was recently added to Plex.
- **Recently added (Plex)** on **Home** lists the newest titles; click one to
  open it.
- **Discover** lists Plex's recently added and recommended titles.
- **Reports** includes *Plex items by library section*.

When a title arrives in your library, Plex is told to refresh so it appears
there without a manual scan.

## How far you got

What the Plex account in this plugin's settings started and finished shows in
palantarr (a title's place, **In progress**, **Finished**, **Continue**) only
for the user an admin says it is, under **Whose account it is** there: until
then, for nobody. What Plex recommends that account is theirs too. Other Plex
accounts can't be linked; their users' places are the ones palantarr keeps for
them.
