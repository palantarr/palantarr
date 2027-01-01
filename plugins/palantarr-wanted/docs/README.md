# Palantarr Wanted (`palantarr-wanted`)

What's wanted, for any media type: wishes, grabbed once, and
subscriptions, which take every new release they match. Both are matched
against the indexers' latest releases and handed to the download client
for each release's protocol (`http`, `https`, `magnet`, `torrent`,
`nzb`), and what finishes to whatever imports its media type.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `mediaTypes` | `PALANTARR_WANTED_MEDIA_TYPES` |  | What's kept here, by media type id and label; files when none are set. |
| `subscriptions` | `PALANTARR_WANTED_SUBSCRIPTIONS` |  | Match rules that stay open: every new release whose name holds the words is grabbed. |
| `seedRatio` | `PALANTARR_WANTED_SEED_RATIO` |  | Share ratio a torrent is seeded to before its client may stop it, unless its indexer says; blank, the client's own. |
| `seedMinutes` | `PALANTARR_WANTED_SEED_MINUTES` |  | Minutes a torrent is seeded before its client may stop it, unless its indexer says; blank, the client's own. |

## Wishes

Search offers what you typed for each media type kept here, and a
catalogue's titles where one offers the type; requesting one makes it
wanted. A release is taken when its name holds every word of the
title, or of a subscription's `terms`. A wish is grabbed once and is
available when its download finishes; one whose download fails or stalls
is wanted again, searched for by its words on the next sync (the feed
gives only what's new), and that release isn't taken again, unless it
failed because its source was away (a subscription's too). A wish goes when
removed (`media.remove`); a subscription, when its setting does.

## Imports

A download Wanted started (its client names the wish or subscription)
that finishes is handed, once, to the plugin offering `download.import`
for its media type (Movies, TV, Games), which files it in its library;
managers leave a download naming a title they don't keep to whoever
started it, so it's imported once. Its item says what came of it:
`imported by <plugin> as <title>`, `not imported: <why>`, or, with
nothing offering it, `nothing imports <type>: the file stays in the
download folder`. The Doctor's **Something imports what it grabs** check
warns of each media type kept here that nothing imports.

## Capabilities

- `library`, `search`, `request`, `calendar` (each grab, the day it was made),
  `media.remove` (a wish)
- Needs `indexer.search` and `download.submit` for each media type;
  `catalogue.search`, `catalogue.lookup` and `download.import` when there
  is one.
- The `rss-sync` job reads each media type's feed back to the last
  release it gave, and searches for wishes wanted again.
