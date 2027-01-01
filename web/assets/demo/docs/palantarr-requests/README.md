# Palantarr Requests

Part of [Managing plugins](../../../docs/administering/plugins.md).

Installed from the store ([Managing plugins](../../../docs/administering/plugins.md));
source: `plugins/palantarr-requests`. It asks to act with `manage_users`
(`acts-with.manage_users`) and for the `media.remove`, `problem.report`,
`request.status`, `request`, `request.parts`, `catalogue.tagged` and
`artwork` capabilities (`request.parts` lists what a title can be asked
for in parts; `artwork`, or `request` where a plugin serves none, shows the
covers of what's asked for and followed; `catalogue.tagged` the titles of
followed tags), which an admin approves at install or in its details.

Lets users request items from plugins with the `request` capability, with
optional admin approval.

Who takes requests for a media type is the server's answer: the plugins
offering `request` for that type, switched on, in the admin's order for
`request` (Settings). The **Request** button shows only where the item's
plugin is one of them. A request naming no plugin goes to the first a
routing rule picks among them, else the first; one naming a plugin that
doesn't take its type is refused.

| Caller | Workflow |
|---|---|
| Approver (`approve_requests`: admins) | Sent straight to the item's plugin |
| User (`request`) | Waits for an approver unless `autoApprove` is enabled |

Where the item's plugin offers `request.parts`, **Choose parts** asks for
some of a title (a season, an episode), one already in the library in part
included. Parts held or asked for already aren't offered. Each choice is a
request of its own, naming its parts for the approver; one within a request
that stands adds nothing. Without that approval, titles are asked for whole.

An open page follows its requests: on news of a request, a download or
media, and by itself while one is on its way.

Before accepting or forwarding a request, palantarr checks active
[policies](../../../docs/developing/plugins/plugin-api-and-policies.md#policies) (such as age limits)
for the requesting user so hidden items cannot be requested.

Once approved, a request is forwarded to the item's plugin as the approver;
from then on that plugin reports its status (`requested`, `approved`,
`declined`, `available`). An approver can decline a waiting request with an
optional reason. Users can withdraw their own requests (anything already
sent upstream remains there), and declined items can be requested again.
When one becomes available it says so (`media.available`), so a media
server picks the title up whoever filed it; not for a plugin that says it
itself (its status answer's `announces`).
It says what each user asked for (`requested`), which their devices can
keep offline as it arrives.
A request sent but not recorded, or refused and not put back, is an error
that says so.

| Contribution | Who sees it |
|---|---|
| **Request media** (view): one search box held to a media type someone takes requests for, a **Request** on each result | `request` |
| **Requests** (view): your requests, or everyone's requests and waiting queue for approvers | `request` (all users & approval: `approve_requests`) |
| **My requests** (view, not in the sidebar): your own requests only | `request` |
| **Open requests**, **Latest requests** (Home — all users with requester name for approvers) | `request` |
| **Waiting for approval** (Home) | `approve_requests` |
| **Request** button (inspector and search rows) | `request` |

## Following a tag

A tag (`director:Ada Vance`, `studio:Northlight`) is followed from its
**Follow** in the library or an item's details, in one of three modes,
the follower's to change or remove on **Requests → Following**:

| Mode | A title new to the follow |
|---|---|
| Notify me | a notification (`follow.titled`), once |
| Add to my requests | a request in the follower's name, saying which follow asked, sent straight to its plugin (choosing the mode is the follower's approval, whatever `autoApprove` says), by the rules for the group they're in by then, their policies and their quotas. One the rules or policies refuse is marked **Refused** on the follow, and not asked again |
| Just show me | nothing sent |

With no one's call to send it in, the job sends a follow's request on
its own account, naming the follower (`request` approved, for a user it
keeps their follows for): the server holds it to their permissions and
policies, and asks the plugin taking it itself.

The `follows` job asks the catalogues (`catalogue.tagged`) for each due
follow's titles, released since it was followed or still to come. A catalogue that says
it's limiting palantarr isn't asked before the time it gives (an hour
when it gives none, or when it refused the key); the follow shows the
failure. In every mode, a follower sees the titles to come in Discover
(**Upcoming**) and dated ones in the calendar, each marked when they hold
it.

## The Requests frontend

A premade custom frontend (Settings → Custom frontends, slug `requests`):
**Request media** first, **My requests** second, no sidebar. Approving,
following, problems, removals and the rules stay in the app's **Requests**
view. Its media types are those someone takes requests for (`GET types` on
the plugin's app), in the media types' order; the last one chosen is kept
per user in the browser.

## Settings

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `autoApprove` | `PALANTARR_REQUESTS_AUTO_APPROVE` | `false` | Off: a request waits for an approver, unless whoever asks may approve or a rule matches. On: every allowed request goes straight to its plugin. |

## Storage & running separately

Requests are kept in the plugin's own storage (`requests` collection, keyed
by `<user>|<plugin>|<item_id>`); each user's followed tags in theirs
(`tag-follows`, and what was last found in `tag-checks`, keyed by
`<prefix>:<value>`), and when a limiting catalogue may be asked again in
`catalogue-rest`.

`palantarr-plugin-palantarr-requests` serves it as a standalone service; it also ships as a
WebAssembly component (`palantarr-plugin-palantarr-requests-wasm`).
