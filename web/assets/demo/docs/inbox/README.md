# Inbox (`inbox`)

Files of no known type (an unsorted drop, an old library) identified
blindly and imported by the manager of their type. It is the one place
identifiers' confidences are compared.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `folder` | `PALANTARR_INBOX_FOLDER` | `/media/inbox` | Where files of no known type are put, on the shared media volume, to be identified and imported. |
| `importSettled` | `PALANTARR_INBOX_IMPORT_SETTLED` | `false` | Import a file without asking when its best candidate is sure and no other type's comes close. |

## Identifying

The `scan` job (and **Scan now**) reads the folder, four folders deep.
Each file new to it, changed, or unanswered last time (an identifier
failed, or answered what isn't an answer) is asked of the
plugins offering `identify` that read its kind: an identifier's offer is
tagged with the file extensions it reads (`palantarr_manager::blind`),
so a comic archive goes to the comics manager alone and a video to the
film and series managers. A file's kind is the format `file.tags` says it
is ([Fingerprinter](../../palantarr-fingerprinter/docs/README.md)): a film
named `.txt` still goes to the film managers. With no plugin to say, it's
its extension. A file neither names is asked of every identifier; one whose
kind nothing reads (an `.nfo`, a `.srt`) is left
alone. Files are asked many at a call, with no media type: each
identifier weighs its own evidence, outside hints and assistant included,
and answers candidates or nothing.

Every candidate is ranked by confidence, whoever gave it. The best
settles the file when it's at least 60 (the managers' threshold for
asking the assistant) and no candidate of another media type is within
15 of it; otherwise a person says (`not sure`, `it reads as … or …`,
`nothing here recognises it`). The cases are a corpus,
`tests/blind_corpus.json`, run against the real managers by the
managers' tests (`tests/managers/tests/inbox.rs`).

What that leaves unsettled with candidates is put to the assistant
(`llm`), many files a question: each file's name, path and size and its
candidates (type, title, year, parts, confidence, identifier, signals),
fenced as data. It may only choose one of a file's candidates, by its
number and title, or none; anything else is dropped. A choice at 0.8 or
more raises that candidate to settle the file (at least 60, 15 past any
other type's) and the file is weighed again; a lesser one is evidence
on the candidate (`llm`), and none chosen adds its reason to what's
asked. Each manager asks it of its own type only; this is the one place
it's asked across types. No assistant, or one failing, changes nothing.

## Importing

A file is imported by handing it to the plugin that named the chosen
candidate (`download.import`, that plugin only): a finished download at
its path, `identified` as the candidate, which the manager files as that
title rather than by the file's name. With `importSettled`, a scan
imports what settles itself; without it, everything waits on the
**Inbox** screen. What came of it is kept (`imported by <plugin> as
<title>`, or `not imported: <why>`); the file stays in the folder (the
manager hardlinks or copies it) and isn't asked about again. A file gone
from the folder is forgotten.

When no candidate is right, a person searches a catalogue
(`catalogue.search`, `POST /v1/app/search` with `media_type` and
`query`) of a type something imports (`GET /v1/app/types`: the server's
media types with a `download.import` provider). The catalogues' titles
come back with the catalogue that has each, `plugin-image:` images
through the server; none answering is no titles and a `reason`. A title
picked (`import` with `pick`: its media type, title, year,
`external_ids`, and any `parts`) goes to whatever imports its type, at
confidence 100, its evidence the person's pick.

## Doubted imports

A manager importing a finished download first identifies the file as it
would any other: one that reads as another title, or as its own below
60, waits here instead (`download.review`, a `DownloadReview` naming
the manager, the file and its candidates, the title fetched for among
them), and history says `held`. It's picked and imported like any other
file, back to that manager; ignored, it stays where it is. It stays
listed while it's where the manager left it, or until the manager takes it
back (`withdrawn`: a scan found it's a film's trailer, say), which leaves one
a person acted on. With no Inbox installed,
the manager imports it and its history says what it disagrees with.

A library scan does the same with a new file of the library: one that
reads as another title than its name's, or as that below 60, waits here
where it is instead of being recorded, and the scan's outcome counts it
as waiting for a person. It's asked about once, until it changes; picked,
the manager files it as picked, moved within the library by its rename
template.

A file a manager can't place by its name, that the assistant places
confidently (TV's `renameAssist`), waits here too: one candidate, at the
parts the assistant said (`s1e3`), its reason the evidence. Picked, the
manager files it there, and places it so on later imports.

`GET /v1/app/cases` gives the imports a person made as `identify` corpus
cases (`IdentifyCase`), the file's path under the inbox as its facts.

## Capabilities

- Needs `identify` (every identifier of a file's kind),
  `download.import` (one) and `catalogue.search`; `llm` (one) if
  approved; offers `download.review`.
- A view, **Inbox** (`manage_plugins`), and the `scan` job.
- Works on the shared media volume: the folder must be where the
  managers read it, at the same path.
