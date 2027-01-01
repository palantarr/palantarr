# Media managers

Part of the [documentation](../README.md).

A manager keeps the library of one kind of media and fetches what's wanted:
[Movies](../../plugins/palantarr-movies/docs/README.md),
[TV](../../plugins/palantarr-tv/docs/README.md),
[Games](../../plugins/palantarr-games/docs/README.md) and
[Comics](../../plugins/palantarr-comics/docs/README.md). This page is what
they all do; each one's own page is its settings and where it differs. A
*title* here is a film, a series, a game or a comic. Where the files go, and
what becomes of a download or a file replaced, is
[Shared media storage](storage.md).

What a manager needs of other plugins (indexers, download clients, a
catalogue, artwork) an admin approves, as [any plugin's](plugins.md).

## Variants, and a second copy

With `variant` set, every title a manager holds is that variant (on hand once
its file is), and a request naming another is refused. Without it, a
request's variant is the quality profile it asks for (a game's, the
platform). A second copy is the plugin under its own id
(`PALANTARR_PLUGIN_ID=palantarr-movies-4k`), its settings following that id
(`PALANTARR_MOVIES_4K_LIBRARY_ROOT`, ...), with `variant` set to `4k`
([Several of one service](plugins.md#several-of-one-service)).

## The catalogue

A catalogue plugin (`catalogue.search`, `catalogue.lookup`) gives search,
dates and ids. A requested title keeps the tags its lookup gives, so the
library shows them without asking again; a later lookup's replace them,
prefix by prefix. A scanned title with the catalogue's ids is looked up by
them once, with the catalogue calls the scan has left after identifying; the
rest wait for later scans, and the scan says how many.

## Searching

- **A release is the title's** by its ids, its indexer's where it shares a
  catalogue with the title; else by its name: the title, or another of its
  names the catalogue gives, and the year where both give one.
- **The best is grabbed:** the quality plugin (`release.score`,
  [Palantarr Quality](../../plugins/palantarr-quality/docs/README.md))
  scores those releases under the title's profile, and the highest goes to a
  download client (`download.submit`).
- **By its other names:** with none taken by its title, it's searched for by
  its first three other names in turn, until one finds a release it takes.
  Comics are searched for by their title alone.
- **Below the cutoff:** whether a file meets its profile's cutoff is the
  quality plugin's answer too. A monitored title below it is searched for
  again, for a better release only; the file it replaces is recycled.
- **Again, on a schedule:** a job searches for every monitored title wanted
  or below its cutoff.
- **As they appear** (`rss-sync`): the indexers' latest releases are read
  between searches, each feed a page at a time back to the newest release it
  gave the last time (the first time, one page), and grabbed as a search
  would.
- **When a search fails**, or a hand-off, the title's history says so
  (Activity's *Failed*): it isn't taken for nothing found.

### Indexers held back

An indexer that fails is backed off, longer for each failure in a row, and
one asked its most in an hour (searches and feed pages counted) waits for the
next. The others are asked meanwhile, and the search says why one wasn't. A
title whose search came to nothing while an indexer failed or was held is
searched for again when that indexer is asked again (`search-retry`), a few
times in a row at most.

### Blocklist

A blocklisted release is never grabbed again for its title, and the next best
is searched for; with none left the title is wanted again. A release is
blocklisted when:

- its client reports the download failed or stalled, [unless its source was
  away](storage.md#a-download-whose-source-is-away);
- it finished where [it can't be
  imported](storage.md#a-download-that-cant-be-imported);
- someone reports a problem with the file that came from it
  (`problem.report`);
- someone who manages plugins [says so](#picking-a-release).

## Picking a release

A title's **Releases**, for whoever manages plugins, searches the indexers
and lists every release with its verdict: its score, or why it isn't taken.
Over HTTP, under the plugin's `/v1/app`:

| | | |
|---|---|---|
| **Releases** | `GET releases?id=` | Each release, and its verdict. |
| **Grab** | `POST grab` `{"id", "release"}` | Hands any of them to a download client, whatever the verdict. |
| **Blocklist** | `POST blocklist` `{"id", "release", "reason"}` | On any of them, or the release its file came from: searched for again if it was being fetched. |
| **Monitor**, **Unmonitor** | `GET monitor?id=`, `POST monitor` `{"id", "monitored"}` | Whether the scheduled search looks for it. A scanned title is unmonitored until then, but a series. |

## Finished downloads

A download is imported for the title it was grabbed for, else [the one it's
of](storage.md#whose-a-download-is). A folder is imported for the largest
file in it that's the manager's kind, and what goes with it; one with a folder
in it that can't be read isn't, and says why. One of no title kept is a new
title, named as its release's name reads (its path's, else its client's name
for it), never the client's name as it stands. TV differs in both: a pack's
episodes are each filed, and only a series it has gets any.

A finished download naming a title the manager doesn't keep, from a release
it didn't grab, is another plugin's: it isn't imported until that plugin hands
it over (`download.import`), as the title it was `identified` as (the
[Inbox](../../plugins/inbox/docs/README.md)'s pick), else by its name.

Once imported:

- its item's `files` say the release it came from: its name, indexer,
  quality, and when it was grabbed and imported;
- [Palantarr NFO](../../plugins/palantarr-nfo/docs/README.md), where it's
  installed, writes its details beside it;
- its client is asked to [remove the download](storage.md#after-an-import)
  once it's done seeding.

**Activity** shows each manager's queue and history, and removes files into
its `recycleDir`.

## Identifying files

A manager answers `identify`: given names, and what else is known (the type a
file's history says, ids, its path), what each is, with a confidence and the
evidence for it, or nothing for what isn't its kind. Its offer is tagged with
its files' extensions, for callers that don't know a file's type. A library scan
identifies the files it doesn't have yet the same way; those it has stay as
they were named. In turn it weighs:

1. **The file's name**, and the folders above it, nearest first: a name that
   says nothing takes its title from the nearest folder that names one, and a
   folder that agrees lends its year and ids. The library's and downloads
   folders name nothing.
2. **What the file holds**: each manager's own page says what it reads. A
   disc image nothing says is its kind is doubted: it may hold anything.
3. **The library**: a title kept lends its name and ids.
4. **`identify.hints`** (a release database, by a release's name or a file's
   hash), where an admin approved it, asked with each file's size and hash:
   the ids it names that the file lacks are taken, and ones that clash
   disagree.
5. **The catalogue**, asked once a title: by its ids, whether they name it;
   without ids, the one title of its name and year, whose ids it takes. A
   remake or a namesake settles nothing.
6. **The assistant** (`llm`), where an admin approved it, asked once about
   the names still below 60 out of 100, fenced as data. Its answer is worth
   45 at most on its own, so it stands only when the catalogue agrees; one
   about a name it wasn't asked about is dropped.

### What it isn't sure of

An import weighs its file the same way against the title it's for, and what
disagrees is said in the import's history. A file that reads as another
title, or as its own below 60, waits for a person in the
[Inbox](../../plugins/inbox/docs/README.md#doubted-imports)
(`download.review`); so does a scan's new file, left where it is and asked
about once until it changes. With no Inbox, both are taken as they read.

## How much of a file is read

Games and Comics know a file by its bytes. With `wholeFiles` on, each new or
changed file is read to its end once, for its hashes. A scan reads for ten
minutes, keeps what it read, and says how many files are left; the next scans
read on. With it off, the first scan lists every file from its name, its
header and what its archive lists, and a moved file is known by its size and
its first and last 64 KiB, so two alike in those are taken for one. Turned on
later, the files are read then. An import is always read whole.

## Importing another manager's library

A plugin that offers `catalogue.export` (another manager's integration) hands
over its library. `POST /v1/app/import`, or the brokered `library.import`, by
someone who manages plugins, takes it on:

```json
{ "dry_run": true }
```

previews it. With `false` it imports each title's monitoring, tags, profile,
file and ids, and answers what it did with each
([`LibraryImportReport`](../developing/plugins/reference.md#libraryimportreport)).
The quality plugin finds a profile by its name; `profile_map` maps others,
and `default_profile` is the rest's. Titles kept are matched by any shared
id, and equal ones left unchanged, so it can be run again. With several
plugins exporting, name one in `from`.
