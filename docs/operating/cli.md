# The command line

Part of the [documentation](../README.md).

`palantarr` reads what the app reads, from a terminal: the server's health,
who it takes you for, search, the library, the calendar, the plugins and
the Doctor. It knows no media type of its own; it prints what the server's
plugins answer. Search, the library and the calendar are read through the
[public media API](../developing/palantarr/media-api.md).

```sh
cargo install --path crates/cli     # from a checkout
palantarr --server https://palantarr.example health
```

| Command | |
|---|---|
| `health` | Whether the server answers, and its version |
| `me` | Who the server takes you for |
| `search <text> [--type T]` | What the plugins find |
| `library [--type T,U] [--q text] [--have \| --wanted] [--limit N] [--offset N]` | The merged library, a page at a time |
| `calendar [--days N]` | What's coming up, from today |
| `plugins` | The plugins the server knows |
| `doctor` | The Doctor's checks |
| `app <plugin> <path> [--data JSON] [--method GET\|POST]` | A plugin's own endpoint, as its screens call it; POST with `--data` |

`--json` prints the server's answer as it came (`app` always does); the
Doctor's lines as a list.

A request goes through the requests plugin, with what `search --json`
shows for the item:

```sh
palantarr app palantarr-requests requests --data '{"plugin": "…", "media_type": "…", "item_id": "…", "title": "…"}'
palantarr app palantarr-requests mine
```

`--server` (or `PALANTARR_URL`) is the server as a browser reaches it.

## Behind a login

A server behind a login is reached through its login proxy. With the
chart's `auth.bearerTokens` on, the CLI signs in itself, by the device flow: it shows
a code, you approve it in any browser, and the login is kept for that
server (in `palantarr/cli-logins.json` in your config directory, readable
only by you; `PALANTARR_CLI_LOGINS` names another file), refreshed as it lapses.
A file there that isn't its logins is an error, left as it is.

```sh
palantarr --server https://palantarr.example login --issuer https://palantarr.example/dex
palantarr --server https://palantarr.example library --wanted
palantarr --server https://palantarr.example logout
```

`--issuer` (or `PALANTARR_ISSUER`) is the identity provider (the bundled Dex is at the server's
address followed by `/dex`); `--client-id` is the CLI's client there,
`palantarr-cli` by default, and one of `auth.bearerTokens.audiences`. With
your own provider, register that client as public, allowed the device grant.
The bundled Dex keeps one login for a user at a client: signed in on a second
machine, the first asks for a login again once its token lapses.

Without `auth.bearerTokens`, pass a signed-in browser's session cookie instead: the
login proxy knows a browser by it. Sign in with a browser, copy the
`_oauth2_proxy` cookie for the site (and `_oauth2_proxy_1`, … when the
session is split across several), and pass them as `name=value; name=value`:

```sh
export PALANTARR_COOKIE='_oauth2_proxy=…'
palantarr --server https://palantarr.example library --wanted
```

The cookie is a signed-in session: keep it as you would a password. When it
expires, the CLI says the server wants a login; copy a fresh one.
