# Reader

Native browser reader plugin for comics, ebooks, PDFs and image sets.

## What it does

- Contributes `Read` viewers for comic archives (CBZ, CBR), EPUB, PDF and
  images, by the content types the SDK gives those files.
- Reads CBZ and EPUB archives over HTTP `Range` requests against short-lived
  asset grant URLs, fetching only the ZIP central directory and the active page
  or chapter; a CBR is read through the page images its plugin lists.
- Resumes from saved reading progress and reports progress updates to
  palantarr and the plugins offering `progress.write` on the user's account.
- Keeps a place when the page is turned or scrolled to, not when a title is
  only opened. In an EPUB it's how far into the chapter the page starts, so
  another screen, text size or layout opens at the same words.
- Has a ready-made frontend, **Reading**: the library and search of books and
  audiobooks alone, for someone who only reads and listens. A device keeping
  a copy starts by keeping what they asked for. Enable it under **Settings →
  Custom frontends** ([A frontend for a
  group](../../../docs/administering/users-and-login.md#a-frontend-for-a-group)).

## Settings

None. Install and enable the plugin; any item with an asset of one of those
formats gains a **Read** button in the item inspector.
