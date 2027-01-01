# Live end-to-end tests

Part of the [documentation](../../README.md).

The live tests run plugins against the real thing: each upstream in a
throwaway Docker container (`docker run --rm`, stopped when its test ends),
some against public services. A plain `cargo test` leaves them out; they're
run by name.

| Package | Folder | Tests |
|---|---|---|
| `palantarr-integrations-live` | `tests/integrations-live` | Each integration on its own upstream |
| `palantarr-managers-live` | `tests/managers-live` | The native managers and downloaders on open media |
| `palantarr-e2e-integration` | `tests/e2e-integration` | What both share: the containers, seeds and open media |

```sh
cargo test -p palantarr-integrations-live -- --nocapture --test-threads=1    # every test of one
cargo test -p palantarr-managers-live --test <name> -- --nocapture           # one test
```

It needs Docker running and the network: every upstream's image is pulled,
pinned by digest (`tests/e2e-integration/src/images.rs`; `tools/pin-images.sh` moves them to
their tags' latest).

A test runs the server in-process and each plugin as the stack does: its
own process, `plugins/<name>`'s binary (built by the test with `cargo
build`, in the test's profile), registering over HTTP. A test asks a
plugin through the broker, as another plugin would, and hears its events
as a subscriber. A plugin's output is kept in the temp directory when its
test fails.

## What reaches beyond the containers

| Tests | Reach | Need |
|---|---|---|
| `identify_films`, `identify_games`, `movies_library` | A catalogue that answers only an account | `--features catalogue` and the integration's own key variables (each test's header names them); `movies_library` also the Compose stack's images (below) |
| `identify_series`, `partial_season` and those whose upstream looks titles up | That upstream's metadata service, to add what they seed | |
| `public_sources` | Public libraries' APIs, and the dev stack's open directories (`deploy/dev/media.json`) | |
| `torrent_download` | A public library's web seed | |
| `own_storage` (Linux only) | A plugin's own program, which the server fetches | |
| `public_domain_books`, `public_domain_comics`, `homebrew_roms`, `usenet_download`, `videos_download`, `open_movies`, `partial_season`, `long_run` | Their media files, fetched once | |

The media files are held to their SHA-256 and kept by it, in
`target/fixtures` or `PALANTARR_FIXTURES`.

The rest talk only to their containers.

## The long runs, on real files

`long_run` takes the native managers through the
[seeded runs](architecture.md) of the ordinary tests with real media in
place of made-up files. Some have what stands beside a manager for real
too: a torrent client fetching each download, and a server reading the
library, held to having each of its files, under its title, and no other.
Those take fixed steps (an import, an upgrade, a rename, a removal);
`PALANTARR_LONG_RUN_SECS` adds seeded runs, for that long, and
`PALANTARR_LONG_RUN_SEED` runs one alone.

```sh
PALANTARR_LONG_RUN_SECS=600 cargo test -p palantarr-managers-live --test long_run films_fetched -- --nocapture
```

## The Compose stack

`movies_library` runs `compose.yaml` and `compose.media.yaml` as they ship,
so it needs palantarr's own images: built from the checkout, or pulled at
`PALANTARR_TAG` (`main` unless set). The test's header lists them.

```sh
./palantarr.sh build server-wasm web plugin-registry plugin-palantarr-movies …   # the header's list
cargo test -p palantarr-managers-live --features catalogue --test movies_library -- --nocapture
```

A scenario (each of those below) removes what it made when it ends, passed
or failed: its containers, networks, volumes and the images built for it.
`--keep` leaves them, and says how to remove the images.

## A second device

```sh
./palantarr.sh second-device                       # this checkout's images, built first
PALANTARR_TAG=main ./palantarr.sh second-device    # those built or pulled at a tag
./palantarr.sh second-device --keep                # both stacks left up, to look at
```

A person's games on two devices, from nothing, on the images that ship:
one Compose stack is the server, another the device (the server image with
`PALANTARR_FOLLOWS`, as the app runs it), on a network of their own. A
browser (Playwright, in its container) sets both up through their pages and
plays; the test writes to the device's folders as another program there
would. `tests/e2e/second-device/run.sh` runs the steps, each a spec:

1. `server`: open games are put in a new server's library and scanned.
2. `device`: a new device installs Device folders, is given a folder for
   games and one for saves, and keeps the games offline. Saves go from the
   browser to its folder, and from the folder to the server.
3. `settled`, after the server restarts.
4. `away`, with the server out of the device's reach: a game is added and
   others are played on the server, and others on the device, one of them
   on both. `back`, once it's in reach: all of it is on both sides, and the
   save made on both is there twice until one is chosen.
5. `settled`, after the server's containers are made again from their
   images over the same data.

`settled` holds every game and save on both sides to its SHA-256, with no
file or title more, then again after everything that moves a file has run
twice more. `back` finds the server's new game by **Sync now**.

It publishes no port, reads no `.env`, and removes its projects
(`palantarr-second-device-server`, `-here`), network and volumes. Reports
and traces, and on a failure both stacks' logs, are in
`tests/e2e/results/second-device`. The games are fetched once, pinned with
the live tests' fixtures.

Not covered: the app's own window and connecting it to a server, an update
to another version, a login, and folders kept the same between devices.

## Films and TV, from request to media server

```sh
./palantarr.sh films-and-tv                       # this checkout's images, built first
PALANTARR_TAG=main ./palantarr.sh films-and-tv    # those built or pulled at a tag
./palantarr.sh films-and-tv --keep                # the stack left up, to look at
```

One Compose stack from nothing, on the images that ship, behind its login
(`compose.yaml`, `compose.media.yaml`, `compose.auth.yaml`), beside a real
media server. The admin sets it up in its pages; a user who isn't one asks,
and watches. `tests/e2e/films-and-tv/run.sh` runs the steps, each a spec:

1. `setup`: the plugins are approved and set. The media server is set up
   by its API.
2. `request`: a film (offered at three qualities) and a series are asked
   for, approved, fetched, filed, and on the media server. Whoever
   asked plays both, and each goes on from where it was left.
3. `underway`: the server restarts with a film's download under way.
4. `dropped`: the source is killed with a season's downloads under way.
   `sourceless`: each says it's tried again. `away`: one is given up on,
   its release left for later. The source comes back.
5. `unwatched`: the media server is stopped, and a film asked for. It
   comes back.
6. Every container is made again over the same data. `watched`: each title
   goes on from where it was left.

`settled` follows each of 3 to 6: every file asked for is in its place by
SHA-256, and no other; the source gave each whole once; the media server
has each once; the library lists each title once; each request is available; no
download is left. Then again after every plugin's jobs have run.

The source is nginx over the open files, giving out slowly those a step
catches under way. The catalogue is a stand-in (`catalogue.mjs`) with
made-up ids, for the real one wants an account. The files are fetched once, pinned
with the live tests' fixtures. The browser has the stack's address by
`scenario/localhost.mjs`, as the login's is `localhost:8080`.

It publishes no port, reads no `.env`, and removes its project
(`palantarr-films-and-tv`), networks and volumes. Reports and traces, and
on a failure the stack's logs, are in `tests/e2e/results/films-and-tv`.

Not covered: a season or an episode asked for by itself (the Requests page
asks for a whole series), the real catalogue, a file converted to play,
and an update to another version.

## Beside the managers someone has

```sh
./palantarr.sh own-managers [--keep]              # PALANTARR_TAG as above
```

A films' manager, a series' manager, a download client, an indexer's
stand-in and a media server come first, set up by their own APIs, with films
and a series on disk. Then a Compose stack behind its login, whose
containers have none of the files. The managers fetch and file; palantarr
asks them. `tests/e2e/own-managers/run.sh` runs the steps, each a spec:

1. `before`: the managers and the media server have the library.
2. `setup`: the admin approves the integrations and gives their addresses
   and keys. Each title held is listed once, available, and plays for a
   user who isn't an admin.
3. `request`: a film and a series are asked for and approved, and play once
   their manager has filed them.
4. `underway`: the server restarts with a film's download under way.
5. `asked`, then the films' manager is stopped. `unmanaged`: a search and
   an approval say it didn't answer, the request waits, the library names
   it and plays on. `managed`: it's back, and what waited is approved.
6. `unwatched`: the media server is stopped, and a film asked for.
   `rewatched`: it's back, and looks through its libraries because whoever
   runs it says so, for nothing tells it what a manager filed meanwhile.
7. Every container is made again over the same data. `watched`: each title
   goes on from where it was left.

`settled` follows each of 4 to 7: every file is in its place by SHA-256, and
no other, none written again; each manager's log has one title added for each
asked for, and no other change; each title is listed once; each request is
available. Then again after every plugin's jobs have run.

It publishes no port, reads no `.env`, and removes its project
(`palantarr-own-managers`), networks and volumes. Results:
`tests/e2e/results/own-managers`.

Not covered: the managers look titles up on their own internet services, so
those aren't stood in for, and it needs them up; an indexer manager;
Usenet; a season or an episode asked for by itself; a file converted to
play; and an update to another version.

A scenario is a folder of `tests/e2e` with a `run.sh` and the `images` it
needs, on what they share: `scenario.sh` and `scenario/`.

## A family's books and comics, read on a phone

```sh
./palantarr.sh family-reading [--keep]            # PALANTARR_TAG as above
```

A Compose stack from nothing behind its login, beside a real book server.
The admin sets it up in its pages; a user who isn't one reads on a
phone-sized touch browser, and on a device: a second stack, its server
following the first. `tests/e2e/family-reading/run.sh` runs the steps, each
a spec:

1. `setup`: the plugins are approved and set, and the user given an age limit.
2. `read`: a comic and a book are come back to where they were left, on
   its side too. The admin's places are their own.
3. `limited`: what's over the limit isn't in the library, search or Home,
   nor by a link, and can't be asked for.
4. `request`: a comic is asked for, approved, fetched, filed and read.
5. `kept`: two titles are kept on the device. `away`: with the server out of
   reach, both are read on, there and on the phone. `back`: the place
   reached last is on both.
6. `underway`: the server restarts with a download under way.
7. `dropped`: the source is killed with one under way. `sourceless`: it says
   why, and that it's tried again.
8. `unshelved`: the book server is stopped. The library says so and shows
   what it last had, and a comic asked for comes.
9. Every container of the stack is made again over the same data.
   `signedout`: the login forgot the device, which says so and is read on.
   `reopened`: signed in again, it's in step.

`settled` ends `setup` and follows each of 6 to 9: every file is in its place
by SHA-256, and no other; each title is listed once, to each person what they
may read; each request is available; each place is where it was left. Then
again after every plugin's jobs have run.

The comics but one are made by `made.py` from an open one's pages. The
catalogue is a stand-in (`catalogue.mjs`).

It publishes no port, reads no `.env`, and removes its projects
(`palantarr-family-reading`, `-here`), networks and volumes. Results:
`tests/e2e/results/family-reading`.

Not covered: the app's own window and its sign-in page, a real phone, the
real catalogue, a held comic the catalogue can't be matched to, a PDF, a
series of several books, audiobooks, other book servers, the device's own
containers made again, and an update to another version.

## Large media by an address of its own

```sh
./palantarr.sh media-address                       # this checkout's images, built first
./palantarr.sh media-address --keep                # both stacks left up, to look at
```

The app at one address and its media at another, behind TLS with a
certificate made for the run that nobody public signed. An open film is
played and downloaded, by `tests/e2e/media-address/run.sh`'s steps:

1. `untrusted`: a browser that doesn't trust the certificate is told so by the
   player, a download and the Settings card, and uses the app's address once
   an admin has it so.
2. `trusted`: one that does gets every byte from the media address, which
   answers nothing else and is sent nobody's login.
3. `device`: a server following this one (as the app runs it), told the
   certificate's fingerprint, plays and keeps the film from there.
4. `away`, with the media address gone: the kept film plays, and a browser
   says what's out of reach.

Not covered: a session's stream, the app's own window, and a cluster's
Ingress.

## In CI

The `e2e-integration` workflow runs the suite by hand (a `--test` filter,
or all) on the pinned images, with the catalogue keys, and weekly on the
tags' latest images, with no keys and no catalogue tests.

## Recording a plugin's corpus

`upstream_seed` is ignored: it seeds each upstream and leaves it running,
for `tools/record-upstream.sh` to record a plugin's corpus from.
