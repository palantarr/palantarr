# Roadmap

What palantarr can do for you next. Part of the [documentation](README.md);
the engineering tasks behind each item are in the [Backlog](BACKLOG.md)
(numbers in brackets), and what works today is in
[Project status](PROJECT_STATUS.md). Resolved items stay here, marked
**Done**, with a link to their docs.

## Now

- **One app for everyone, on every device.** The same app on a phone, a
  desktop or a handheld, signed in to your server, shaped by the person's
  profile and suggesting what suits the device. Someone given only books
  and audiobooks asks for one, it arrives on their phone by itself, and
  where they are in it is kept on the server. On a handheld it's driven by
  a pad: browse, request, play, saves in step. (240)

## Later

- **Every file known by what it is.** A manager identifies a file by
  everything it holds and is called, a catalogue agreeing; what stays
  uncertain goes to the assistant, then to you. Files nobody asked for
  are identified across every media type. (183)

- **Mobile apps.** Android and iOS apps alongside the standalone desktop app,
  opening your server with its own login; on a device, signed for release.
  (16)

- **High availability, optional.** More than one server replica, with
  SQLite and one replica still the default: an optional Postgres store,
  the plugin registry and grants out of memory, and live events shared
  through the database or Redis.

## Done

- **Read, play and launch from palantarr.** One button per item: comics
  and books read, video and audio played, games launched, by a native
  viewer or an integration's, your choice remembered.
  [Using palantarr](operating/using.md#clicking-an-item)

- **Use it from the sofa.** Keyboard, remote and gamepad navigation
  through every screen, and a TV frontend.
  [Using palantarr](operating/using.md#getting-around)

- **A public media API.** Scripts and apps outside palantarr read the
  merged library, search and calendar through a versioned API, signed in
  by your provider's tokens. [Public media API](developing/palantarr/media-api.md)

- **The reviews' security findings fixed.** No plugin reaches another's
  data, a user's grant or an import path it wasn't given; a hosted plugin
  can't stall the server. [Security](administering/security.md)

- **Every check runs before a push.** One command runs what CI runs, from
  the script CI calls. [The dev loop](developing/palantarr/dev-loop.md#before-a-push)

- **One manager you can trust, before more of them.** Movies, made correct
  end to end: it recovers from a bad or failed release, its parser is held
  to real release names, the plugins it talks to agree on typed answers,
  and the live tests assert what comes back. Its live test, run by hand on
  the Compose stack: four generated files named by TMDB, a film requested,
  a dead release passed over, and the Internet Archive's copy downloaded
  by palantarr's own downloader and filed. No outside download client or
  media server has been in the loop.
  [Live end-to-end tests](developing/palantarr/e2e-tests.md)

- **Comics, managed natively.** Comic files identified with no key, by
  ComicInfo, their names, the archive's and the path's folders, page
  counts and hashes; MangaDex as a keyless catalogue for manga.
  [Comics](../plugins/palantarr-comics/docs/README.md)

- **An Inbox for files of no known type.** An unsorted drop or an old
  library asked of every manager that reads it, the candidates ranked
  together, and each file imported by its type's manager or as you pick.
  [Inbox](../plugins/inbox/docs/README.md)

- **Safer plugins in the app.** A plugin running inside palantarr reaches
  only what an admin allowed, answers only the server, and never sees
  palantarr's own secrets. [Security](administering/security.md)

- **Plugins as building blocks.** Small, media-neutral services anyone can
  offer or need, in any language, chosen and ordered by you: one library
  plugin keeps a wishlist for any kind of media and fetches it from
  whichever indexers and downloaders you have.
  [The plugin contract](developing/plugins/contract.md)

- **How proven each plugin is.** Each plugin is a prototype, tested against
  its real upstream, tested in the deployed stack, or in use.
  [Project status](PROJECT_STATUS.md#plugin-maturity)

- **Each user's library, read in place.** The server caches each plugin's
  library per user, and a page copies only its rows.
  [Library](../plugins/library/docs/README.md)

- **Grabs you can trust.** Indexers, download clients and media plugins
  share one release shape, and a search that fails says so in Activity.
  [Contract](developing/plugins/contract.md)

- **Closed until you open it.** Compose listens on this machine only, and
  its plugin token is made on first boot. [Docker](administering/docker.md)

- **Grabs take the wanted title.** Movies, TV and Games grab a release only
  when it is the title (and year) that is wanted. [Movies](../plugins/palantarr-movies/docs/README.md)

- **Everything is a plugin.** Calendar, library, search, requests, reports,
  registry and age restriction are plugins, and any plugin can add screens,
  widgets, policies and settings. [Writing plugins](developing/plugins/overview.md)
- **Integrations across media managers, servers, download clients, indexers,
  public archives, dashboards, and infrastructure**, each in the registry.
  [Plugin registry](../registry/index.yaml)
- **One library for every media type,** as covers of any size, a
  list or a table, with filtering, sorting and grouping. [Library](../plugins/library/docs/README.md)
- **One calendar for everything coming up.** [Calendar](../plugins/calendar/docs/README.md)
- **Requests with approval.** [Requests](../plugins/palantarr-requests/docs/README.md)
- **Reports, plugin datasets & canned report templates** over your library,
  calendar, and live plugin datasets, with flexible chart/row views and
  Pin-to-Home widgets. [Reports](../plugins/reports/docs/README.md)
- **Users, groups and login** through your own sign-in provider, and age
  limits per user and group. [Users and login](administering/users-and-login.md) ·
  [Security](administering/security.md) ·
  [Age restriction](../plugins/age-restriction/docs/README.md)
- **The plugin store, in-process Wasm host, Kubernetes pod installer & standalone desktop app.**
  Browse official and custom registries, install/update/uninstall official
  plugins in one click or declaratively (`PALANTARR_PLUGINS`) inside
  `palantarr-server-wasm` (default on Docker Compose) or the standalone Tauri
  desktop app (with portable `.portable` data paths), or deploy standalone pods
  in distributed mode on Kubernetes (with optional one-click pod installer via
  `server.kubernetesInstaller.enabled`). Nothing is built into the server:
  every deployment installs its default plugins like any other.
  [Setup](administering/deployment-modes.md) ·
  [Kubernetes](administering/kubernetes.md) ·
  [Desktop & native](administering/desktop.md) ·
  [Registry](../plugins/registry/docs/README.md)
- **Your own Home.** Editable drag-and-resize widget grid (GridStack.js) with
  configurable plugin widgets, shared time range and auto-refresh toolbar,
  "Pin to Home" for saved reports, per-user layouts (exported/imported with
  settings), unavailable-plugin placeholders, and admin-configured instance
  defaults. [Using palantarr](operating/using.md#home)
- **Signed releases & in-app screens for signed plugins.** Keyless cosign
  signing for container images, OCI `.wasm` plugins, and Helm charts, desktop
  installers on release tags, cryptographic verification in the Wasm host and
  Kubernetes installer, optional cluster admission policy, and signed plugins
  defaulting to in-app screens with per-plugin admin controls and Doctor
  warnings. [Security](administering/security.md#signing--supply-chain-verification)
- **Cross-plugin item identity, parts, variants & aliases.** Provider-qualified
  `external_ids` that merge the same item across plugins (e.g. wrapper +
  media server) without duplicates, searchable alternate/localised titles,
  named variants on media types and requests, hierarchical parts trees
  (seasons, volumes), and richer request statuses (`downloading` with progress,
  `partially_available`, `failed`).
- **Artwork without the duplicates.** Server image proxy (`/v1/images/{ref}`)
  with `Cache-Control`/`ETag` passthrough and zero core disk cache,
  the `artwork` service with semantic roles (`cover`, `backdrop`, `logo`,
  `thumbnail`), ordered admin source preferences in Settings → Providers, and
  proxied artwork from any plugin offering `artwork`.
- **Observability (OpenTelemetry & local LGTM).** OTLP/HTTP traces, metrics,
  and logs across `palantarr-server` and native Rust plugins with W3C
  `traceparent` propagation from the browser through nginx, server, and
  plugins, automatic secret redaction, always-on `audit` logs, a Doctor OTLP
  reachability check, Helm/Compose `observability` configuration, and a local
  Grafana/Loki/Tempo/Mimir stack with provisioned dashboards.
  [Monitoring & observability](administering/monitoring.md)
- **Generic capability broker & inter-plugin grants.** Plugins declare
  capabilities they `offers` and `needs` in their manifests; the core brokers
  calls across `merge`, `one` (priority/tag with fallback), and `all` modes
  with unread payloads, timeouts, failure reporting, and admin-controlled
  each declared need refused until an admin approves it.
  [Contract reference](developing/plugins/reference.md)
- **Plugin event stream, SSE live updates, subscriptions & scheduled jobs.**
  Plugins emit change events (`POST /api/v1/events`) pushed live to browsers
  over SSE (`GET /api/v1/events` with `Last-Event-ID` replay) and delivered
  with bounded retries to subscribed plugins (`POST /v1/events`); interval and
  5-field UTC cron jobs run once per slot under an SQLite lease
  with run history and manual triggers beside the Doctor.
  [Contract reference](developing/plugins/reference.md)
- **Admin visibility of all users' requests.** Admins and approvers see every
  user's requests (across all statuses, with requester names) on the Requests
  page and in the **Latest requests** Home widget, while regular users continue
  to see only their own. [Requests](../plugins/palantarr-requests/docs/README.md)
- **Requests, following, reports, removals & content limits.**
  Per-media-type/variant auto-approve and group gating, rolling-window quotas
  with part weighting, approver delegation, routing rules, item following,
  problem reports (`problem.report`), removal requests (`media.remove`),
  background request refresh, and general allow/deny field rules in policy
  plugins (`PolicyItem.fields`). [Requests](../plugins/palantarr-requests/docs/README.md) ·
  [Age restriction](../plugins/age-restriction/docs/README.md)
- **Notifications & digests.** Event-driven alerts and batched digests to
  webhooks, chat and push services, with sealed secrets, per-user notification
  preferences and UTC quiet hours, delivery logs, and live channel testing.
  [Notifications](../plugins/notifications/docs/README.md)
- **Whitelabeling & theming.** Admin-configurable instance name, custom logo
  (with `PALANTARR_APP_NAME`/`PALANTARR_APP_LOGO` env overrides and default-only
  logo animation modes), desktop window title sync, documented CSS design-token
  surface and `data-region` hooks, `shell.theme` stylesheet plugin fills, a
  per-user Theme picker with instance defaults, and the `custom-css` plugin for
  admin-wide and optional per-user custom CSS.
  [Theming & whitelabeling](developing/theming.md) ·
  [Custom CSS](../plugins/custom-css/docs/README.md)
- **Activity, History, Discovery & Retention.** Unified cross-plugin Activity
  queue with live SSE refresh, filterable History timeline, Discover lists with
  `external_ids` deduplication and Home widgets, and admin-managed Retention
  rules (dry-run by default with daily scheduled execution) backed by the plugins
  that offer them (including `media.remove`
  and `problem.report` execution).
  [Activity & Discovery](../plugins/activity/docs/README.md)
- **Custom frontends (portals) & premade plugin defaults.** Dedicated
  minimal-chrome portals (`/f/<slug>`) built on one reusable system with
  branding/theme overrides, allowed-group checks, per-group lock-in,
  server-enforced API scope, Admin builder, and one-click premade frontends
  contributed by plugins (Requests' premade **Requests** portal and Services'
  premade **Services** portal).
  [Contract reference](developing/plugins/reference.md)
- **Client media downloads (web & desktop).** Permission-gated (`download_media`)
  and policy-enforced streaming downloads of owned media and related assets
  (primary files, subtitles, artwork, metadata) as range-resumable single files
  or streaming `.zip` bundles, from any plugin offering `assets`.
  [Contract reference](developing/plugins/reference.md)
- **Services board & opt-in public anonymous portals.** Group-scoped board of
  service links (**Services**, the `dashboard` plugin, with a premade
  **Services** portal) aggregating manual tiles and brokered `dashboard.tiles`
  from integrations, plus opt-in unauthenticated `/p/<slug>` public routes with strict
  `X-Auth-Request-*` header-stripping, read-only `anonymous` isolation, Helm
  `ingress.publicRoutes.enabled`, and Doctor warnings.
  [Services](../plugins/dashboard/docs/README.md) ·
  [Security](administering/security.md)
- **Open-source downloads, YouTube/yt-dlp, LibriVox, OPDS & native Newznab/Torznab.**
  Native `palantarr-http-download` and `yt-dlp-integration` (`download.*` + unified
  Activity `queue`), `palantarr-http-directory`, `librivox-integration`,
  `youtube-integration` (official Atom RSS feeds), `palantarr-opds` (OPDS 1.2 Atom XML
  catalog server for e-readers), native `newznab-integration` (`indexer.search`),
  and Doctor same-filesystem hardlink checks.
  [OPDS](../plugins/palantarr-opds/docs/README.md) ·
  [HTTP download](../plugins/palantarr-http-download/docs/README.md) ·
  [YouTube](../plugins/youtube-integration/docs/README.md) ·
  [yt-dlp](../plugins/yt-dlp-integration/docs/README.md) ·
  [Newznab / Torznab](../plugins/newznab-integration/docs/README.md)
- **Plugin-declared sidebar groups, `demo-games`, sidecar metadata & Kavita.**
  Additive `Manifest::sidebar_groups` / `View::group` with per-user collapse
  state and `demo-games` (real open-source/homebrew games metadata), canonical
  `.nfo` + artwork sidecar writing (`palantarr-nfo` over `palantarr-file-ops`,
  completing shared storage plumbing), and `kavita-integration` (books, comics,
  and manga with discovery, watched state, and client downloads).
  [Demo games](../plugins/demo-games/docs/README.md) ·
  [Palantarr NFO](../plugins/palantarr-nfo/docs/README.md) ·
  [Kavita](../plugins/kavita-integration/docs/README.md)
- **Native Games manager, IGDB catalogue, field icons & pinned library filters.**
  Additive `FieldOption` icons (`crates/sdk`), generic per-user **Pin filter**
  saved library views under any media type in the sidebar, brokered
  `catalogue.search`/`catalogue.lookup` contracts, the first native manager
  (`plugins/palantarr-games` with folder scanning, CRC32/SHA-1 DAT identification, wanted
  tracking, and `palantarr-file-ops` import/recycle), and `plugins/igdb-integration`
  with store-backed outage-resilient metadata caching.
  [Games](../plugins/palantarr-games/docs/README.md) ·
  [IGDB](../plugins/igdb-integration/docs/README.md)
- **An optional assistant.** Local or cloud models for natural-language
  search, recommendations from your library, reports drafted from a
  description, the Doctor explained, digests summarised, and episode files
  placed for review, with daily budgets.
  [Assistant](../plugins/llm/docs/README.md)
- **The assistant in the browser.** Ask runs on the browser's own model, or
  on one it downloads, with no server GPU; only the titles it suggests leave
  the device. [Assistant](../plugins/llm/docs/README.md#on-the-device)
- **Native Movies and TV managers, with a TMDB catalogue.** Release and
  episode parsing, quality profiles, import, and migration from Radarr and
  Sonarr.
  [Movies](../plugins/palantarr-movies/docs/README.md) ·
  [TV](../plugins/palantarr-tv/docs/README.md) ·
  [TMDB](../plugins/tmdb-integration/docs/README.md)
- **Signatures you can rely on.** A plugin counts as signed only when
  Sigstore's own records prove it, before it's installed or trusted in the
  app. [Security](administering/security.md)
- **Running on Kubernetes** with Helm, behind a login.
  [Kubernetes](administering/kubernetes.md)
- **Guides for everyone.** Documentation split by reader (Operating,
  Administering, Developing, Project), with plugin-contributed guides in a
  collapsible submenu and scripted screenshots.
  [Documentation](README.md) · [Using palantarr](operating/using.md)

## Non-goals

What palantarr won't become is in [Scope](SCOPE.md).
