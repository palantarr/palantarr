# Using Palantarr HTTP directory

Part of [Plugins](../../../docs/operating/plugins.md).

**HTTP directory** makes the files in your administrator's chosen web
directory listings browsable and searchable in palantarr.

## Finding files

Each source appears as a media type in **Library** (**Open files** unless it
was given another name), unless your administrator keeps it out: then its
files reach you only through a manager of its media type that fetches
them. Files show their source, extension, size and modified date, and you
can filter, sort and group by them. **Search** finds
files across the sources by name.

## Getting a file

Request a file from **Search** or from its inspector. The request is passed to
a downloader if one is installed, and the file shows under **Activity** while
it downloads. Without a downloader, the request answers with the file's direct
link instead. A request fails with a message if the file is no longer in any
source or the downloader refuses it.
