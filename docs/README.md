# palantarr documentation

One home for all your media. Watch, read, listen and play, using the apps
you already run or palantarr's own. Every part is a plugin you can swap.

Where to start:

- **Using the app?** Start with [Operating](#operating).
- **Deploying, setting up login, users, or plugins?** See [Administering](#administering).
- **Building a plugin or working on palantarr?** See [Developing](#developing).

These pages are also bundled inside the app (Documentation, in the sidebar),
matching the version you're running. Each installed plugin contributes its own
guides under **Operating → Plugins** (for everyday use) and
**Administering → Managing plugins** (for setup and configuration).

![In-app Documentation viewer](assets/screenshots/docs.png)

## Operating

- [What it's for](operating/use-cases.md) - ways to use it, with pictures: what works, what isn't there yet, what checks it.
- [Using palantarr](operating/using.md) - Home, navigation, the inspector and your personal settings.
- [Your data](operating/my-data.md) - all that's kept for you as one file: downloading it, bringing it back, its format.
- [On your phone](operating/phone.md) - invited to a server: get the app, connect, keep a book and read it offline.
- [Plugins](operating/plugins.md) - how palantarr's screens and features work, plus guides for what's installed here.
- [The command line](operating/cli.md) - the app's API from a terminal: search, the library, the calendar, the Doctor.

## Administering

- [Setup](administering/deployment-modes.md) - choosing how to run palantarr and comparing in-process vs. distributed plugins.
  - [Docker Compose](administering/docker.md) - recommended for most users: run palantarr on one machine with a `.env` file.
  - [Kubernetes](administering/kubernetes.md) - container images, OCI Helm charts, Argo CD, storage, upgrades and network policies.
  - [Desktop & native](administering/desktop.md) - the Tauri desktop client for Windows, macOS and Linux, and running the server natively.
  - [Configuration](administering/configuration.md) - server, web and plugin environment variables and `/data` storage.
  - [Shared media storage](administering/storage.md) - single `/media` volume layout for hardlinks and atomic moves across Docker Compose and Kubernetes.
- [Security](administering/security.md) - trust boundaries, plugin grants, policies, secrets and browser isolation.
  - [Users and login](administering/users-and-login.md) - OIDC, Dex, forward-auth, groups, admins and age limits.
- [Managing plugins](administering/plugins.md) - what plugins are, the Plugin store, default plugins, installing, permissions, settings and registries.
  - [Media managers](administering/managers.md) - what Movies, TV, Games and Comics all do: searching, blocklisting, identifying, importing.
- [Monitoring & observability](administering/monitoring.md) - OpenTelemetry traces, metrics, logs, audit trail and local Grafana/LGTM.
- [Troubleshooting](administering/troubleshooting.md) - diagnosing missing plugins, settings, login and updates.

## Developing

- [Writing plugins](developing/plugins/overview.md) - what a plugin is, registering, permissions, deploying one, rules.
- [The plugin contract](developing/plugins/contract.md) - `/v1` endpoints, items, fields, requests, manifest rules and Wasm transport.
  - [Views, screens and docs](developing/plugins/ui-and-contributions.md) - views, slots, fills, sandboxed web components, host API and plugin guides.
  - [Sessions](developing/plugins/sessions.md) - a program's picture and sound in the app's player, input sent back, and the stream's format.
  - [Plugin API and policies](developing/plugins/plugin-api-and-policies.md) - calling other plugins over port `8081`, grants and fail-closed policies.
  - [Settings, checks and storage](developing/plugins/settings-and-storage.md) - declared settings, Doctor checks and plugin storage.
  - [Theming & whitelabeling](developing/theming.md) - CSS design tokens, stable shell region hooks, `shell.theme` stylesheet plugins and branding.
  - [Contract reference](developing/plugins/reference.md) - every JSON type in the contract, generated from the SDK.
- [Writing a plugin in Rust](developing/plugins/rust.md) - the Rust SDK and container builds.
- [Architecture](developing/palantarr/architecture.md) - repository layout and how container images are built.
  - [The dev loop](developing/palantarr/dev-loop.md) - running the stack on minikube, individual components, the desktop app and the riskiest functions.
  - [Browser tests](developing/palantarr/browser-tests.md) - palantarr in a real browser against a deployed stack, and the installed app on an emulator: running them, where specs live, the kit.
  - [Live end-to-end tests](developing/palantarr/e2e-tests.md) - running `tests/e2e-integration`: Docker, keys, the Compose stack, what reaches the network.
  - [Server API reference](developing/palantarr/server-api.md) - what the server sends its own UI, beside the plugin contract.
  - [Public media API](developing/palantarr/media-api.md) - versioned `/api/media/v1` endpoints, OpenAPI 3.1 spec, and OIDC bearer-token auth for external clients.
  - [Android spike](developing/palantarr/android-spike.md) - the embedded server on Android: wasmtime's build, the process's lifetime, cleartext loopback, scoped storage.

Build principles live in `CLAUDE.md` and release notes in `CHANGELOG.md` at
the repository root.

## Project

- [Scope](SCOPE.md) - what palantarr is not.
- [Project status](PROJECT_STATUS.md) - what works today, what's validated and known gaps.
- [Roadmap](ROADMAP.md) - user-facing milestones: Now, Next, Later and Done.
- [Backlog](BACKLOG.md) - engineering tasks, decisions and open issues.
