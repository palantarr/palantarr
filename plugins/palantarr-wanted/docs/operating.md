# Using Palantarr Wanted

Part of [Plugins](../../../docs/operating/plugins.md).

**Wanted** lets you ask for anything by name, for media types that have no
manager of their own, and fetches it when a release appears.

## Wanting something

In **Search**, each media type kept here offers what you typed as a title to
want ("Want it: grabbed when an indexer has it"), plus any titles a catalogue
knows of. Request it. It stays **Wanted** until a release whose name holds
every word of the title shows up, then it is sent to the download client
(**Downloading**) and becomes **Done** when the download finishes. A wish is
grabbed once; if its download fails, it's **Wanted** again and another
release is looked for.

A finished download goes to whatever keeps that media type (films to Movies,
for instance), and the wish says so: "imported by …". Where nothing does, it
says "nothing imports …: the file stays in the download folder".

## Subscriptions

Subscriptions set up by your administrator take every new release they match,
not just one. They appear as **Following**, with the number grabbed so far.

## Seeing it

Wishes and subscriptions are listed in **Library** under their media type.
**Calendar** marks each grab on the day it was made, labelled **Grabbed**.
**Activity** shows the downloads.
