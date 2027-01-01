# Using Palantarr Games

Part of [Plugins](../../../docs/operating/plugins.md).

**Games** keeps your game collection by platform and fetches the ones you want.

## Browsing

Your games appear in **Library** under **Games**. Filter, sort or group by
**Platform** and **Status** (`Owned`, `Wanted`, `Downloading`, `Cutoff unmet`,
`Missing`), and filter by
year or genres. An owned game's inspector shows its file path, size and
checksums. Release dates show in **Calendar**.

A game on the wrong platform is put right with **File types** on its page;
the library shows it within a minute.

Games are found in a folder for each platform, by its usual names (`ps1` or
`psx`). The library scan's result names the folders it knew no platform for: rename
one, or add its platform in Games' settings.

## Wanting a game

Request a game that isn't in your library from **Search**. It becomes
**Wanted** and monitored, and palantarr looks for a release of that game in the
regions you prefer, skipping unwanted releases such as betas and demos. If one
is found it is sent to the download client (**Downloading**); otherwise
searching continues in the background. When the download finishes the game is
filed under its platform and shows as **Owned**, or **Cutoff unmet** when its
profile's quality goal is higher: then a better release is still looked for.
New releases are also picked up from the indexers' feed as they appear.

A game's region isn't part of its name: one you added as "Kestrel (USA)" is
the "Kestrel" you request, or that a release from Europe is. One whose file
was deleted shows as **Missing** and isn't fetched again until you ask for it.

## Opening another copy

If you can manage plugins, a game with more than one copy has a **Copies**
button. It lists the others, and **Use this one** makes one the copy that's
opened. No file is moved, and scans leave your choice.

## Following progress

**Activity** shows Games' downloads and queue; **History** lists what was
grabbed, imported or failed.

## Picking a release yourself

If you can manage plugins, the game's inspector has a **Releases** button. It
searches and lists every release with its quality, size, score and verdict
(why it would or wouldn't be taken). **Grab** sends any of them to the
download client.

## Home and Reports

**Games library** on **Home** shows how many games you own, how many are wanted and how many platforms they span; click it to open the collection. **Reports** adds
*Games by platform*.
