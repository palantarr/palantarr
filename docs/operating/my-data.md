# Your data

**Your settings → Your data** has all that's kept for you on the server, for
you alone: nobody else can download it, an admin included.

- **Download my data** saves it as one file, `my-data-<date>.zip`.
- **Bring it back…** takes such a file, on this server or another.

**Everything goes in it** opens what it's made of, each kind of thing by the
plugin that keeps it: untick what to leave out. What's new here later goes in
it, unless its plugin is left out whole. What you left out is said in the
file; brought back, it takes nothing away.

It opens without palantarr: it's a plain zip of JSON and of files as other
programs read them.

## What's in it

| | |
|---|---|
| Your settings | theme, start page, order of ways to open, your picture |
| Places | how far you got in each title, and what you finished |
| Tags | yours, on each title |
| What plugins keep for you | saves, notes, lists, requests, follows, reports |
| Tables | places, tags, requests and follows again, for a spreadsheet or another program |
| Files | a game's save as an emulator reads it, in a folder named by the title |

Not in it, each named on the screen and in the file, with why:

- Secrets, such as a personal webhook's address: enter them again.
- Linked accounts: link them again.
- What an admin decides for you: your group, limits, a request's approval.
- What a plugin that's no longer installed kept, as which of it is a secret
  isn't known.
- Media: the files are where they are, to copy by themselves.

A plugin that couldn't be asked is named before you download, with
**Retry**, and in the file.

## Taking it to another program

`tables/` has a CSV of each kind of title, with how far you got, when, your
tags and its ids elsewhere; and one of each thing a plugin keeps by title: what
you asked for, what you follow. Two are laid out for importing:

| | |
|---|---|
| `Movies (watch log).csv` | the films you finished, with `imdbID`, `tmdbID` and `WatchedDate`, as film diaries import them |
| `Books (reading log).csv`, `Audiobooks (reading log).csv` | those you started or finished, with `ISBN13`, `Exclusive Shelf` and `Date Read`, as a reading site exports them and others import |

Check that yours takes these columns before importing. A series is one row:
what's kept is how far into it you are, not each episode's date. Text that
begins with `=`, `+`, `-` or `@` has a `'` before it, so that a spreadsheet
doesn't take it for a formula; the JSON has it as it is.

Saves are files as they are: see [the format](#the-format).

## Bringing it back

- Titles are matched by their ids elsewhere (the same movie, book or game
  has the same ones), not by name.
- What's here stays. Of a setting, place or document in both, the one
  changed last is kept; where a plugin keeps both, both are. One you removed
  here since stays removed.
- A title that isn't here is listed, and what's yours of it is kept until it
  is: **Look again** tries once more.
- An open request comes back waiting for approval, unless your group's
  rules, your age limits or your quota here refuse it: then it's said why.
- Settings of one device's (a folder on it) aren't brought back.

A file may be 6 GiB. If sending it stops, **Retry** goes on from there. When
the server's disk is nearly full, or you have as much here as you may, it says
so and keeps the file for a day: make room, then bring it back again.

## Copies in your own storage

**Your settings → Copies in your own storage** copies all of the above by
itself to storage that's yours, so you keep it if this server goes away. An
admin turns on a plugin that reaches some; what's linked is yours alone to see,
change and turn off, and its sign-in is sealed on the server and never shown
again, to you either.

**Link storage…** tries it before keeping it: a small file is put there, read
back and removed. Then choose:

| | |
|---|---|
| When | soon after something changes (a few minutes after you stop), once a day, once a week, or only when you ask |
| Days kept | the last copy of each day, for this many days that have one |
| As | ordinary files in a folder, or one zip |
| What goes in it | everything, but for what you untick |

Each copy is whole, named `my-data-<date>-<link>`, in [this format](#the-format).
One in which nothing changed isn't made. Leaving something out holds from
the next copy on, made soon after: earlier ones have it until they're past the
days kept. Only copies this link made are
removed, and only once a newer one is whole.

**The copies aren't encrypted**: whoever can open the storage can read them, and
so can you without palantarr. Where a kind of storage offers a password to
encrypt with, nobody reads them without it, you included.

- **Copy now** makes one, saying how far it is.
- **Copies…** lists the whole ones there. **Bring it back** does as above, on
  this server or another: link the same storage there.
- **Change…** has when, how many, and the sign-in. Its secrets are asked for
  again if where it goes changes.
- **Unlink** forgets the sign-in. The copies there stay.

A copy that fails says why and is tried again by itself, less often each time. If the
storage refuses the sign-in, give another under **Change…**. After a day without
one, you're notified and the app says so when you open it.

## The format

Version 1. Text is UTF-8; a time is RFC 3339; `.jsonl` is one JSON object a
line. A reader skips fields and files it doesn't know. `version` changes only
when an older reader would misread it.

| File | Holds |
|---|---|
| `README.txt` | what this is, for people |
| `palantarr.json` | `format` (`palantarr-my-data`), `version`, `made_at`, `made_by`, `user` (`id`, `name`), `counts`, `left_out` and `missing` (each `plugin`, `what`, `why`). Written last: without it, the archive was cut short |
| `settings.json` | `settings`, by key, and `written_at`, when each was |
| `places.json` | a list: the item, `title`, `finished`, `position` (0 to 1), `cursor` (the same in the player's own terms), `reached_at`, `external_ids` |
| `tags.json` | a list: `tag`, `media_type`, `title`, and the title's id as `scheme` and `value` |
| `titles.json` | a list of the items named elsewhere: the item, `title`, `external_ids` |
| `documents/<plugin>.jsonl` | what the plugin keeps for you: `collection`, `key`, `written_at`, `value` (as the plugin wrote it), and where known `title`, `item`, `secrets_left_out` (fields) |
| `records/<plugin>.jsonl` | what it holds of you among its own: `collection`, `key`, `value`, `title`, `item` |
| `tables/<name>.csv` | the above as tables: UTF-8, commas, a heading row. Never read back |
| `files/<title>/<name>` | the files |
| `files.json` | a list: `sha256`, `size`, and `path` in the archive, for the files a document names by digest |

An item is `plugin`, `media_type` and `item_id`, as the server it was on
named it; `titles.json` has its `external_ids` (`{"<scheme>": "<id>"}`),
which mean the same anywhere.
