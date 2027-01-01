# Using Palantarr Movies

Part of [Plugins](../../../docs/operating/plugins.md).

**Movies** keeps your film collection and fetches the ones you want.

## Browsing

Your films appear in **Library** under **Movies**. Filter, sort or group by
**Status** (`Owned`, `Wanted`, `Downloading`, `Cutoff unmet`,
`Missing`), quality,
resolution, year, genres, rating, edition, monitored, quality profile, tags and
file size. Upcoming release dates show in **Calendar**.

## Wanting a film

Request a film that isn't in your library from **Search**. It becomes
**Wanted** and monitored, and palantarr looks for the best release your quality
profile accepts. If one is found it is sent to the download client right away
(**Downloading**); otherwise searching continues in the background, and new
releases are picked up as they appear. When the download finishes the film is
filed in the library and shows as **Owned**.

A film below its profile's quality goal is marked **Cutoff unmet**, and
palantarr keeps looking for a better release to replace it. A download that
fails or stalls is not tried again, and the next best release is searched for.

A film whose file was deleted from the library shows as **Missing** and isn't
fetched again until you ask for it. A download that may be either of two films
of one name waits in the **Inbox** for you to pick.

## Following progress

**Activity** shows Movies' downloads and queue; **History** lists what was
grabbed, imported or failed. Failed searches and hand-offs are recorded there
rather than silently ignored.

## Picking a release yourself

If you can manage plugins, the film's inspector has a **Releases** button. It
searches and lists every release with its quality, size, score and verdict (why
it would or wouldn't be taken). **Grab** sends any of them to the download
client.

## Home and Reports

**Movies library** on **Home** shows how many films you own and how many are
wanted or cutoff unmet; click it to open the collection. **Reports** adds
*Movies: wanted vs owned*, *Movies by quality* and *Movies by release year*.
