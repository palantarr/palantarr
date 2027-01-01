# What it's for

Part of the [documentation](../README.md).

Five ways to use palantarr, what isn't there yet, and what checks each.
palantarr is experimental, and hasn't been run against a
large real library ([Project status](../PROJECT_STATUS.md)). The pictures are
the demo's and the Android app's, with open, public-domain and made-up titles.

## One library for everything

![The library, every kind of media in it](../assets/screenshots/library.png)

Films, TV, books, audiobooks, comics, manga and games are in one library,
one search and one calendar. Open one, and it plays, or reads, where you
are, and goes on from where you left it. A kind of media is there because a
plugin adds it: leave out what you don't have.

- **Not there:** a file no installed plugin opens is listed, and can't be
  opened here. Some games need firmware of your own.
- **Checked by:** the demo's tests, which open one of each kind but TV
  (`./palantarr.sh demo`); TV by
  [Films and TV](../developing/palantarr/e2e-tests.md#films-and-tv-from-request-to-media-server).

## Asking for something, and following it

![Requests, and how far each is](../assets/screenshots/requests.png)

Someone asks for a title. An admin approves it, or a rule does. It's found,
downloaded and filed, and whoever asked sees how far it is and is told when
it's there. Follow a tag, such as a studio, and what's new of theirs is
notified, or requested. If a download's source goes, it says so and is tried
again.

- **Not there:** the Requests page asks for a whole series, not one season
  or episode. palantarr's own managers change your files: try them on a
  copy.
- **Checked by:**
  [Films and TV](../developing/palantarr/e2e-tests.md#films-and-tv-from-request-to-media-server),
  with an open source of files and a stand-in for the catalogue; follows by
  the browser tests of Requests.

## A family's reading, on a phone and offline

![A book on a phone](../assets/screenshots/phone-reading.png)

Each person signs in, with their own places and an age limit an admin sets.
What's over the limit isn't in their library or search, or opened by a link.
Keep a book on the phone, read it with no connection, and your place goes to
the server when it's next reached: [On your phone](phone.md).

- **Not there:** an iPhone app. A phone's browser reads online; keeping a
  title needs the Android app.
- **Checked by:**
  [A family's books and comics](../developing/palantarr/e2e-tests.md#a-familys-books-and-comics-read-on-a-phone),
  in a phone-sized browser; the app itself on an Android emulator, not yet a
  real phone.

## Games and their saves, on more than one device

![A game in the browser](../assets/screenshots/game.png)

Play a game in the browser. On another device, keep it in a folder the
programs there read: it arrives byte for byte, and saves go both ways. A game
played on both while apart keeps both saves until you choose one.

- **Not there:** palantarr doesn't change a save's format, so whether two
  programs read each other's is theirs. Not every platform opens in the
  browser.
- **Checked by:**
  [A second device](../developing/palantarr/e2e-tests.md#a-second-device), the
  device a second palantarr server; a handheld itself hasn't been tried.

## Beside what you already run

![The Plugin store](../assets/screenshots/plugins.png)

Keep the managers, download client and media server you have. An
integration for each asks it over its own API, and palantarr adds one
library, one place to ask and one login. Your tools go
on fetching and filing. If one is away, the library names it and shows the
rest, and a request waits for it.

- **Not there:** an integration does what its tool already does, no more.
- **Checked by:**
  [Beside the managers someone has](../developing/palantarr/e2e-tests.md#beside-the-managers-someone-has):
  every file in place by its SHA-256 and none written again, and nothing
  changed in a manager but the titles asked for. The store lists every
  integration; most are checked by their own tests only.
