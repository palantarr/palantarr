# Using Library

Part of [Plugins](../../../docs/operating/plugins.md).

**Library** brings every media collection connected to palantarr into one
place. You can browse everything together on the main **Library** page, or pick
a specific media type (such as movies, series, or books) listed right under it
in the sidebar, each with how many titles it holds (of how many, where
some are only wanted).

Some media types have the values of one of their details listed under them
(films by genre, say): the most common ones, each opening the library
filtered to it. **All …** lists the rest in place, and **Show less** puts them
away. What you had chosen in the library stays as it was. Turn the list off for a media
type in **Your settings → Listed under each library in the sidebar**, or with the
arrow beside it in the sidebar.

## Shelves

Above a library with nothing filtered in it are its shelves, each only when
it has something:

- **In progress**: what you've started and not finished, the latest first,
  with how far you are.
- **Finished**: what you got to the end of.
- **Recently added**: what came in lately, where the plugin it's from knows
  when.
- **Your own**: filter the library (by a tag, say), choose **Save as shelf**
  and name it. It's on your other devices too, and under its media type in
  the sidebar.

**See all** shows the whole shelf in the library, in the view you've set;
**Clear** goes back. **View** has which shelves show; there you also rename,
move and remove your own. **Shelf** in the toolbar puts a shelf together with
other filters.

## Switching views

- **Covers** shows artwork in a grid so you can browse visually.
- **List** shows a row for each, with small artwork and its details.
- **Table** shows compact rows with extra columns and metadata.

The slider beside it makes the covers bigger or smaller, and the list's
artwork with them. **View** has the rest: whether titles show under covers,
and which details the list and the table show.

palantarr remembers your preferred view, its size and options, filters,
sorting, and grouping on each device you use, separately for the combined Library and for each individual media type.

## Filtering, sorting, and grouping

Use the toolbar at the top of the Library to narrow down what you're looking
for:

- **Search box:** Type part of a title, or a term, `<prefix>:<value>`:
  `genre:horror`, `author:"Ana Bell"` (quoted for spaces), `tag:cosy` (your
  own tags). Each term becomes a chip, and its × (or Backspace) takes it
  out; the prefixes, then their values, are offered as you type (arrows and
  Enter). A term matches a value whole, ignoring case, and items match every
  term. When nothing does, the page names the terms that match nothing, each
  with **Remove**.
- **Type chips & source picker:** On the combined Library page, click a media
  type chip or choose a source to focus on one part of your collection.
- **Filter:** Narrow by whether items are already **Available** or **Wanted**,
  or by tags, genres, ratings, and other fields provided by your media sources.
- **Sort:** Order items by title, availability, or any sortable field
  (ascending or descending).
- **Group:** Organize items into sections (for example by media type, genre, or
  status).

## Inspecting an item and Coming up

Click any cover or row to open the **inspector** on the right with its backdrop
and poster, actions, overview, metadata, and collapsible details.
Each genre, author and the like there is a link to everything with it, of
every media type (a link you can share; Back returns). Under **Tags**, add
your own (yours are offered as you type) and × takes one off.

On a single media type's page, use the **Library | Coming up** switch at the
start of the toolbar to view upcoming releases for that type (soonest first, in
any of the views, with title filtering). Your choice is remembered per
media type.

## Home widgets

Library also adds a **Library sizes** tile for each media type to your **Home**
dashboard — click any tile to jump straight to that collection.
**Continue** has what you're partway through, the latest first: click one to
open it where you were.
