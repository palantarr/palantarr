# Using Palantarr TV

Part of [Plugins](../../../docs/operating/plugins.md).

**TV** keeps your series collection, tracks which episodes you have, and
fetches the ones you're missing.

## Browsing

Your series appear in **Library** under **TV series**. Filter, sort or group by
**Status** (`Continuing`, `Ended`, `Upcoming`, `Wanted`, `Downloading`),
network, year, genres, quality profile and monitored; each series shows its
episode progress. Upcoming air dates show in **Calendar**.

## Wanting a series

Request a series that isn't in your library from **Search**. It is monitored,
and palantarr looks for releases of its missing episodes, preferring a season
pack when several episodes are missing. Releases found are sent to the
download client (**Downloading**); otherwise searching continues in the
background, and new releases are picked up as they appear. Finished downloads
are filed by season and episode; a library scan names each download it
passes over (no series of yours, or no video in it). A request for something you already have in
full reports it as available.

An episode below its quality profile's goal is searched again for a better
release only, until the goal is met.

An episode whose file was deleted from the library counts as missing and isn't
fetched again until you ask for it, its season or its series.

## Following progress

**Activity** shows TV downloads and the queue; **History** lists what was
grabbed, imported or failed. A season whose search or hand-off fails is
recorded there rather than silently ignored.

## Picking a release yourself

If you can manage plugins, the series' inspector has a **Releases** button.
Give it a season, and an episode if you want just one: it lists every release
with its quality, size, score and verdict (why it would or wouldn't be taken).
**Grab** sends any of them to the download client.

## Home and Reports

**TV library** on **Home** shows how many series you track, with episodes on
disk and how many are missing; click it to open the collection. **Reports**
adds *Missing episodes by series*, *Series by monitored status* and *TV series
by status*.
