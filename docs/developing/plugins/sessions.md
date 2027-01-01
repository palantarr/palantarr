# Sessions

A viewer that opens as a **session** shows what a program the plugin runs
puts on its screen: the plugin sends picture and sound, the app's own player
sends keys, pointer and gamepads back. The plugin brings no page of its own.
palantarr knows whose session it is, that the policies allow its item, and
whether it's running; what runs is the plugin's. The types are in the
[reference](reference.md#sessionrequest); in Rust, `Plugin::start_session` and
the three after it, with `runtime::KeptSessions` for the ones running.

```json
{ "id": "screen", "label": "Screen", "verb": "launch", "accepts": ["application/x-example"],
  "open": { "kind": "session" }, "input": "captured" }
```

## Endpoints

| Endpoint | Takes | Returns |
|---|---|---|
| `POST /v1/sessions` | `SessionRequest`: the `viewer`, the `item` (its plugin may be another), the screen's `size`, `ends_after_secs`, and the `place` the user got to | `SessionStart`: `{"state": "started", "id", "inputs": {"keys", "pointer", "pads"}}`, or `{"state": "full", "message"}` when it runs as many as it can |
| `POST /v1/sessions/{id}/alive` | | `SessionState`: `{"state": "running"}`, or `{"state": "ended", "message"}`; an id it doesn't know has ended |
| `DELETE /v1/sessions/{id}` | | `204`, ended already too |
| `GET /v1/sessions/{id}/stream` | a WebSocket, subprotocol `palantarr.session.v1` | the stream |

- Starting answers at once, with an `id` no one could guess. What takes a
  while is said on the stream.
- Each call comes with the plugin's key, and the user's grant
  ([Plugin API](plugin-api-and-policies.md)); each `alive` brings a new one.
- `alive` comes every 20 s while the player is open. The plugin ends a
  session that isn't kept alive for `ends_after_secs`, its programs with it.
- The stream may close and be opened again: the newest is the session's.
- `inputs` is what the program takes. The player sends nothing else.

## The stream

Text messages are JSON, told apart by `type`. One of a type you don't know is
ignored. Binary messages are pictures and sound, from the plugin only.

The player says `hello` first; the plugin sends nothing but `progress`
before it.

| From the player (`FromPlayer`) | |
|---|---|
| `hello` `pictures`, `sounds`, `size` | what it shows, best first (`h264`, `h265`, `vp8`, `vp9`, `av1`, `webp`, `jpeg`, `png`; `opus`, `pcm`), and the screen's size in pixels |
| `size` `size` | the screen's size now |
| `shown` `time` | the newest picture on the screen, by its `time` |
| `refresh` | send a picture that stands alone |
| `key` `code`, `key`, `down` | a key by its place (`KeyW`) and by what it types; repeats aren't sent |
| `pointer` `x`, `y`, `buttons` | its place on the picture, 0 to 1, and the buttons held: 1 left, 2 right, 4 middle, added |
| `wheel` `x`, `y` | in pixels |
| `pad` `index`, `buttons`, `axes` | a gamepad in the browser's standard layout, as it changes: buttons 0 to 1, axes -1 to 1 |
| `pad_gone` `index` | it's unplugged |
| `release` | let go of everything held: the player lost the focus |
| `choose` `id` | one of the choices offered |
| `text` `text` | typed text that no key says |
| `paste` `text` | text the user pasted |
| `copy` | the user asks for what's selected: answer `copied` |

| To the player (`ToPlayer`) | |
|---|---|
| `progress` `step`, `done`, `total` | what it's doing before there's a picture |
| `picture` `codec`, `size` | what the pictures after it are: `png`, `jpeg`, `webp`, or a video codec in full (`vp09.00.10.08`; `avc1.42E01F`, as Annex B). The next stands alone |
| `sound` `codec`, `rate`, `channels` | what the sound after it is: `opus`, a packet a message, or `pcm`, 16-bit little-endian, interleaved |
| `place` `place` | where the user got to: `position`, `cursor`, `finished` |
| `choices` `groups` | what the user may choose, all of it |
| `takes` `text`, `paste`, `copy` | what it takes of text and the clipboard from now on |
| `copied` `text` | the answer to `copy`; empty, nothing is selected |
| `ended` `message`, `failed`, `retry` | it's over; `failed`, not as it should be; `retry`, false when opening it again can't go better. Then close the stream |

A binary message is a header of 12 bytes and the encoded data:

| Bytes | |
|---|---|
| 0 | `1` a picture, `2` sound |
| 1 | bit 0: it stands alone (a key frame, a still) |
| 2-3 | zero |
| 4-11 | when it's shown, in microseconds since the session began, big-endian |
| 12- | the data |

- **Send the first picture once the item runs.** The player says the session
  runs from then on. Until then, `progress`. A program that refuses the item,
  or shows a menu of its own in its place, is `ended` with `failed` and what
  it gave as the reason.
- **Send only what's shown.** Hold the next picture back while a few sent
  aren't `shown`: on a slow connection they'd arrive late and later.
- **Send a ping** after 20 s of silence, or a proxy may close the stream.
- **Send stills when that's all it shows.** A browser has the video codecs
  and `opus` on a secure page only (`https`, or `localhost`). Stills are
  also the sharper choice for text.
- **Release what's held** as the stream closes.

## The user's place

A session keeps where its user got to as a component viewer does:
`position`, 0 to 1, is what the app shows; `cursor` is the plugin's own, up to
1024 bytes; `finished`, they got to the end.

- **Say it as it changes**, a few times a second at most. The player saves the
  newest every 15 seconds, a finished one at once, and the last as the
  session closes.
- **Start from `place`** in `SessionRequest`, the last one kept. Another viewer
  of the item may have kept it: with a `cursor` you can't read, use
  `position`. One `finished` starts again.
- With no `place`, start at the beginning. If the last one couldn't be read,
  the player saves nothing over it, and says so, with Retry.

## Choices

`choices` is a menu in the player's bar: groups, each with a `label`, its
`options` (`current` names the one in force) and `actions`, things done at
once.

```json
{ "type": "choices", "groups": [
  { "label": "Paper", "options": [{ "id": "light", "label": "Light" }, { "id": "dark", "label": "Dark" }], "current": "light" },
  { "label": "Mark", "actions": [{ "id": "first", "label": "To the first line" }] }] }
```

- What they're for is in your labels: neither the contract nor the app knows.
- An `id` is used once in the whole message. `choose` brings it back; ignore
  one you don't offer any more.
- Send all of them again when anything changes, a choice made too: the
  player marks what `current` says, not what was pressed. No groups, no menu.

## Text and the clipboard

Nothing of either until the plugin says `takes`, and only what it says. Say it
again as it changes (a field to type in has the focus).

- **`text`**: what an input method or a touch keyboard puts in. Keys still
  come as `key`, so a program with a keyboard of its own needs `text` only
  for what no key says.
- **`paste`**: the user pressed Paste, or sent the box **Send text** opens.
  Their Paste key isn't sent as a key then.
- **`copy`**: the user pressed **Copy text**. Answer `copied` within a few
  seconds.
- The player never reads the clipboard: it gets what the browser hands over as
  the user pastes. A `copied` nobody asked for is ignored.
- 64 KiB each way. The player refuses more, saying so; the SDK leaves it out.

Each stream starts anew: say `takes` and `choices` on every one.

## Another protocol behind it

A stream that isn't a tool's own: a plugin in front of a streaming server
translates that server's protocol to this one. Such a protocol comes with its
own client and changes with it, and more than one tool can be behind a
session.

## What the server does

- Starting checks the login, the viewer's `needs` and the policies on the
  item. Each `alive` checks them again: refused, the session ends; not
  answered, it isn't kept alive, and ends when `ends_after_secs` have passed.
- The stream is reached by a grant in its address
  ([Security](../../administering/security.md#plugins)). The server copies it
  and doesn't read it.
- A session ends as its user closes it, as it stops being kept alive, as the
  plugin says so, and a day after it began. The server says `DELETE` to the
  plugin for each but the plugin's own.
- On a device, a followed server's session viewers aren't offered.

## The item's file

The program needs the file the item is. Find it on a volume both plugins
mount, or read it through the server for the session's user: see
[Reading an item's files](plugin-api-and-policies.md#reading-an-items-files),
with what works for a program that only opens an address or a path. Keep
`runtime::Acting::now()` as the session starts and `renew()` it in
`session_alive`: a grant lasts minutes, a session hours.

## Running programs

The [plugin chart](../../administering/kubernetes.md)'s `runs` gives a pod
what a program needs, each off by default: `sharedMemory`, `writable`
folders, claims for `programs` and `saves`, `runtimeClassName` and
`supplementalGroups`. A GPU is one of `resources`. The pod stays without
privileges, on a read-only root.

With no server, the static demo shows a
[recording](../palantarr/browser-tests.md#the-demo) of one. The demo plugin
is [Demo sessions](../../../plugins/demo-sessions/docs/README.md): its
page of text shows all of the above.
