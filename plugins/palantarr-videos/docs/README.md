# Videos

Generic offline video library manager for local clips, web videos, and home
movies.

## What it does

- Scans `libraryRoot` for video files, probes resolution and duration, and
  streams them with HTTP `Range` support for direct playback in the browser.
- Tracks wanted videos requested by URL or through any installed video
  catalogue or indexer, hands downloads off to brokered `download.submit`
  (media-page or direct HTTP downloaders), and imports finished files into
  `libraryRoot`. A finished download that's there already is skipped, and
  the scan says so.
- Works standalone with zero brokered catalogues, indexers, or downloaders
  (for local-only libraries such as home movies).

## Extras

A video's trailers, featurettes and other extras are listed with its files,
by kind, and play from its page. They're known as [Movies'](../../palantarr-movies/docs/README.md#extras)
are, where the video has a folder of its own name; a channel's `Shorts` are
videos.

## Covers

A video's cover is the image beside its file: `<file>-poster`,
`<file>-thumb`, or one named as the file is (`Clip.jpg` for `Clip.mp4`), and
only its own, as a channel's videos share a folder. On import it's the one
beside the download, else one from the `artwork` providers by the ids its
lookup gave, with a backdrop if they have one, written as `<file>-poster`
and `<file>-fanart`, never over one there. A scan sees one added or removed
since, and asks the providers for one where there's none: one that can open
the file may take a frame of it. A video requested by its URL is looked up too: a plugin that lists
that address gives the ids, else its cover is the one beside it. See
[Beside the media](../../../docs/administering/storage.md#beside-the-media).

## Multiple libraries

Run additional instances with `PALANTARR_PLUGIN_ID` and
`PALANTARR_PLUGIN_NAME`, setting `libraryRoot`, `mediaType`, and
`mediaTypeLabel` per instance.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `libraryRoot` | `PALANTARR_VIDEOS_LIBRARY_ROOT` | `/media/library/videos` | Root directory for stored video files |
| `mediaType` | `PALANTARR_VIDEOS_MEDIA_TYPE` | `video` | Media type id managed by this instance (override for separate libraries) |
| `mediaTypeLabel` | `PALANTARR_VIDEOS_MEDIA_TYPE_LABEL` | `Videos` | Plural display label for this video library |
