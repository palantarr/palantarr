# Demo sessions plugin

A viewer that opens as a [session](../../../docs/developing/plugins/sessions.md),
with nothing behind it but what the plugin draws: for trying the app's
player, and the smallest example of a plugin that runs something.

- **Test picture (demo)**: a moving picture with a frame counter, as video
  (VP9) where the browser plays it, else as stills, and a quiet tone. Takes
  no input.
- **Page of small text (demo)**: sent as stills at the size of the screen,
  it says back each key, the pointer, the wheel, the gamepads, and what's
  typed by an input method or pasted. It keeps the line that's marked, offers
  choices, and gives that line to copy.
- The page's text is a file of the item's, read through the server
  ([how](../../../docs/developing/plugins/plugin-api-and-policies.md#reading-an-items-files))
  once an admin approves its `assets`, and again at an address on its own
  machine, as a program would. The page says which, or why not.
- A few sessions run at once; one more is told so.

It has no settings, and runs as a container only.

## Attribution

`data/test-picture.ivf` is ffmpeg's generated `testsrc2` picture:

```sh
ffmpeg -f lavfi -i testsrc2=size=640x360:rate=30:duration=4 -c:v libvpx-vp9 \
  -b:v 0 -crf 40 -g 120 -auto-alt-ref 0 -lag-in-frames 0 -bitexact test-picture.ivf
```
