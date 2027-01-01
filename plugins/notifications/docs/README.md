# Notifications plugin (admin guide)

The **Notifications** plugin subscribes to palantarr's event stream (a
request's moves, a problem reported and its outcome, a removal's outcome, `media.*`,
`download.failed`, `job.failed`, `follow.available`, `follow.titled`: a title new
to a tag a user follows, to them) and dispatches alerts to
one or more outbound channels, plus batched digests. A new problem report goes to the channels alone, not to its reporter.
A user's own notifications (their personal webhook or digest) carry only what
they'd hear live: an event for them, about nothing their policies hide. The
channels are the admin's, and get every event they match, but one: copies of a
user's data to their own storage failing (`own-copy.failed`) is told to that user
alone.

## Supported channels

Configure channels under **Plugins → Notifications → Settings → Notification
channels** (each entry supports live **Test** delivery before saving):

| Type (`kind`) | Required fields | Notes |
|---|---|---|
| `webhook` | `url`, or `secret` | Generic JSON POST; optional `secret` sent as `Authorization: Bearer <secret>` (or in the custom header named in `target`). A URL that carries its key is the `secret`, with no `url`. |
| `discord` | `secret` | The Discord webhook URL; renders rich embeds with severity colors. |
| `slack` | `secret` | The Slack incoming webhook URL; renders Block Kit header + section. |
| `ntfy` | `url`, `target` (topic) | Optional `secret` sent as Bearer token; sets `Title`, `Priority`, and `Tags` headers. |
| `gotify` | `url`, `secret` (app token) | Posts to `{url}/message` with `X-Gotify-Key`. |
| `telegram` | `secret` (bot token), `target` (chat ID) | Optional `url` overrides `https://api.telegram.org`. |
| `apprise` | `url` | Optional `secret` appends `/notify/{key}`; optional `target` sets Apprise `tag`. |

## Summarised digests

Turn on **Summarise digests** (`summarizeDigests`, off by default) to open
each digest with a two-sentence summary from the
[assistant](../../llm/docs/README.md), when one is installed. The events go to
the model as data it's told not to take instructions from; without an
assistant, or if it fails, the digest goes out as before.

## Event filtering & security

- Set `events` on any channel to a comma-separated list of glob patterns (for
  example `request.*,download.failed`) to restrict which events it receives.
- Secrets are sealed at rest by palantarr and redacted from delivery logs and
  error messages. A `url` never carries a key: one with a query or
  credentials is refused, its whole URL given as the `secret` instead.
- Use the **Notifications** admin screen to inspect recent delivery logs, send a
  test alert, or flush queued digests immediately.
