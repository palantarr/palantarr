# YouTube integration

Subscribes to YouTube channels using YouTube's official public **Atom RSS feeds** (`https://www.youtube.com/feeds/videos.xml?channel_id={id}`) — **no API key required** and no HTML scraping. With a [YouTube Data API v3](https://developers.google.com/youtube/v3) key, search also covers all of YouTube.

## What it provides

- **`video` media type (`Videos`)**: exposes recent uploads across your configured channels in **Library**, **Calendar** (by publish date), **Search**, and item **Lookup**.
- **Global search (`apiKey`)**: with a Data API key, search also asks YouTube's `search.list`, and a video not in the feeds is looked up with `videos.list`; the key is sent as a header, never in a URL. Without one, search covers only the feeds. A feed or Data API failure is logged and, when nothing was found, returned as the search's failure.
- **Request -> `yt-dlp` hand-off**: requesting a video dispatches its `https://www.youtube.com/watch?v={video_id}` URL to any plugin offering `download.submit` with tag `"media-page"` (such as `yt-dlp-integration`).
- **Discover (`recent`)**: contributes a recent-uploads list to the Activity & Discovery plugin.
- **Doctor check (`channels`)**: verifies that configured YouTube channel feeds are reachable and parse cleanly.

## Thumbnails

A video's thumbnail is streamed from YouTube's (`i.ytimg.com/vi/<id>/hqdefault.jpg`,
the one its feed names) through `/v1/images` (`video/<id>`), its `ETag` and
`Cache-Control` passed on and nothing kept. It's offered as `artwork` too, by
the video's `youtube` id: a manager fetches it as it imports the video.

## Example channel (Creative Commons)

You can test immediately with the CC-licensed **Blender Studio** channel:

- **Name**: `Blender Studio`
- **Channel ID**: `UCWWybvw9jnpOdJq_6wTHryA`
- **Label**: `Open Movies`

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `channels` | `PALANTARR_YOUTUBE_INTEGRATION_CHANNELS` |  | YouTube channels to follow via official Atom RSS feeds. |
| `userAgent` | `PALANTARR_YOUTUBE_INTEGRATION_USER_AGENT` | `palantarr-youtube-integration/0.1` | Generic HTTP User-Agent sent when fetching YouTube Atom feeds |
| `apiKey` | `PALANTARR_YOUTUBE_INTEGRATION_API_KEY` |  | Optional YouTube Data API v3 key: with one, search finds videos across YouTube, not only the followed channels (secret). |
| `feedUrl` | `PALANTARR_YOUTUBE_INTEGRATION_FEED_URL` | `https://www.youtube.com/feeds/videos.xml` | Where channels' Atom feeds are |
| `apiUrl` | `PALANTARR_YOUTUBE_INTEGRATION_API_URL` | `https://www.googleapis.com/youtube/v3` | Where YouTube's Data API is |
| `thumbnailUrl` | `PALANTARR_YOUTUBE_INTEGRATION_THUMBNAIL_URL` | `https://i.ytimg.com` | Where videos' thumbnails are |
