# Backlog

The engineering work: tasks, bugs, refactors, tests and chores, numbered,
with the decisions behind them. Part of the [documentation](README.md). What
palantarr does for users next is the [Roadmap](ROADMAP.md); what works today
is [Project status](PROJECT_STATUS.md).

- New feedback goes here at once, with its decision and reason. A new
  capability also gets a headline on the Roadmap.
- A resolved item is marked **Done** with its commit and a link to the docs
  that resulted, in the same change, never deleted. A note for part of one
  names the part ("the Compose bullet"); an item resolved in several notes
  ends with one saying "every bullet". Done items leave the Order and the
  Roadmap's Now and Later (`check-planning.mjs`).
- Items refer to each other by number.
- A commit named here from before the repository was public (2027-01-01)
  isn't in its history, which starts there.

## Order

Open items, in the order they're expected to be picked up. The Roadmap's
"Now" items are the top of this list.

Depth before breadth (owner, 2026-12-02): one native manager, movies, made
correct end to end before the plugin set widens; no new plugins until
then. Duplication is the enemy (owner): two copies is a finding; DRY,
KISS, TDD.

Then the contract before what builds on it (owner, 2026-12-03): names
and mechanism settle first, the library plugin and shared code on top,
recorded answers and live tests once the names stop moving, the build
and other languages once the contract is stable.

The owner, 2026-12-31: the Roadmap's two goals first, then the
repositories split and public, so that palantarr runs on a home cluster with
a phone and a handheld signed in to it.

1. One app for everyone: what's left of 225-230, and 240
1. Every file known by what it is: what's left of 183
2. 261's switch-over, then 274's rest: the repositories public, and a first
   release built from them
3. 284, 285, 287, 288
3. That release on a home cluster, a phone and a handheld signed in to it
4. 260, then 273's (b) to (d)
5. The remainders of 185, 189, 202, 203, 205, 206 and 276 to 280 by need,
   beside the steps they touch
6. "Other items" at the end, by need

187's main CI green is **blocked** on the account's GitHub billing: the
owner waits for it to renew (2026-12-08), and the repo goes public later.
Movies end to end (the Roadmap's "One manager you can trust"): run by
hand (560a1ab, [Live end-to-end tests](developing/palantarr/e2e-tests.md)),
on the Compose stack: four generated files named by the real TMDB, one
film requested and downloaded from the Internet Archive by palantarr's own
downloader; 185's notes say what it found. An outside download client, a
media server and a dead release's blocklisting are tested since (187's
bullet).

Deferred (owner, 2026-12-04: mobile is the lowest priority, iOS above
all): 16's remainder, release signing, store packaging and the iOS app.


## UI: sidebar and navigation

1. **Sidebar order: Library first, then Calendar.**
   **Done** (e9a98a8).

2. **Calendar and Library are the same kind of entry**, each with its own icon.
   **Done** (e9a98a8).

3. **Library has a child per registered media type.** palantarr itself
   supports no media types natively; the children come only from live
   plugins (already the `/api/v1/media-types` merge).
   **Done** (e9a98a8).

4. **Each media type gets an icon** beside it in the sidebar.
   **Done** (3820bda).

5. **The user entry in the sidebar gets a user icon** on its left: the
   user's own picture if there is one (an avatar URL from the login, or
   a setting), otherwise a default icon.
   **Done** (e9a98a8).

6. **A Home page**: an overview of the system, like an earlier project's dashboard
   (`frontend/web/app.js`, `renderDashboard`; there it's the default route).
   **Done** (e9a98a8).

## Logo animation (instance/admin branding setting)

The animated logo is arriving shortly (2026-11-24); these assume it. Updated
2026-11-25 (owner): moved from per-user settings to an **instance-wide admin
setting** alongside whitelabeling (item 67), and **only available when using
the default palantarr logo** (not a custom logo).

12. **Admin/instance option to turn the logo animation off.** **Done** (with 14, `925b364`).
13. **Admin/instance option to animate the logo only on hover.** **Done** (with 14, `925b364`).
14. **Admin/instance option to animate the logo only on click.**
    - Notes: one instance-level setting with four values rather than three
      switches, `logo_animation: always | hover | click | off`, stored in
      instance branding settings alongside whitelabeling (item 67) and edited
      by admins in Settings → Branding. Only shown/enabled when no custom logo
      is set (a custom logo has no built-in animation). Default `always`, with
      the client still respecting `prefers-reduced-motion` (treating it as
      `off`). Applied as a class on the default logo, with CSS doing the rest.
    - **Done** (`925b364`, shipped inside item 67, [Theming & whitelabeling](developing/theming.md)):
      implemented `LogoAnimation` (`always | hover | click | off`) in
      `crates/sdk` and `crates/server/src/branding.rs`, exposed in Admin
      Branding settings only when using the default palantarr logo, and applied
      via CSS respecting `prefers-reduced-motion`.

111. **The logo never blinks.** Owner, 2026-12-02: whatever the setting.
    The setting drove only a CSS pulse on `assets/logo.svg`; the blinking
    logo (`assets/logo-blink.svg`, SMIL lids on a 5s loop) was never loaded,
    and in an `<img>` nothing could start a blink anyway.
    - **Done** (36e91f5, [Theming & whitelabeling](developing/theming.md)):
      the default logo is inlined from `logo-blink.svg` (ids scoped):
      looping for `always`, one blink begun on hover or click for those;
      `off`, a custom logo and reduced motion keep the still `<img>`.

## Demo plugins

7. **Split the demo plugin.** One provider serving both books and comics is
   not wanted. Either `demo-books` + `demo-comics`, or `demo-books` +
   `demo-manga-comics`, where the second shows off one plugin serving
   several media types (manga and comics).
   **Done** (c4cb949).

## Calendar

8. **The calendar UI is poor; use an existing calendar component** for
   better UX.
   **Done** (d9d23fd). [Calendar](../plugins/calendar/docs/README.md)

## Library (needs the `library` capability, Roadmap item 2)

9. **Several library views**: table, covers (grid), and others.
   **Done** (64bfb67). [Library](../plugins/library/docs/README.md)

10. **A filter toolbar across all media types**: filter, sort and group by
    metadata (genre, rating, anything a plugin exposes). The fields are
    **dynamic**: palantarr knows none of them; plugins declare them.
   **Done** (64bfb67). [Library](../plugins/library/docs/README.md)

## Reporting

11. **Reports, like an earlier project's**: users query their own instance.
   **Done** (444fc4b). [Reports](../plugins/reports/docs/README.md)

## Build and images

15. **A Dockerfile per app, in its own folder, on a shared base.** The root
    `Dockerfile` (four targets) goes. Discussed and agreed with the user,
    2026-11-24.
    **Done** (4cb1d93). [Architecture](developing/palantarr/architecture.md#images)

## Plugin registries and a marketplace

16. **Plugin registries, with palantarr's own as the default; a marketplace
    in the web app that installs plugins; users can add their own
    registries.** Raised by the user 2026-11-24, discussed, not yet decided.
    - **A registry** is a YAML index at a URL, like a Helm repo's
      `index.yaml`. Per plugin: id, name, description, icon, the media types
      it serves, the contract version, homepage, and its versions, each with
      an image (by digest), a chart version and default values. The default
      would live in its own repo (e.g. `palantarr/registry`), with CI that
      checks entries and, ideally, that their images are signed.
    - **Containers and Kubernetes being immutable is not the problem.**
      Installing never writes into palantarr's own container: a plugin is
      its own service, so "install" means "deploy another pod or container",
      and plugins already register themselves once they're running. The
      real problem is **privilege**: something must be allowed to create
      Deployments (Kubernetes) or containers (Docker socket). Installers, in
      order:
      - `manual` (default, works everywhere, GitOps-safe): the UI produces
        what to apply (a `helm upgrade --install` line, a values file, an
        Argo CD Application, or a compose service) and the plugin appears
        once it's deployed. "Config-driven" in the user's sense.
      - `kubernetes` (opt-in): installs through the generic plugin chart,
        with RBAC scoped to the release's namespace. It conflicts with
        Argo/Flux pruning anything it didn't create, so it's for clusters
        not run by GitOps.
      - `docker` (opt-in): needs the Docker socket, which is root on the
        host. It needs a loud warning, or should be left out.
      - Desktop or bare metal: downloading a binary and running it is the
        one place literal "download and run" works. Later, if at all.
    - **Plugins as a media type (the user's idea, and the proposed
      recommendation):** ship a `registry` plugin (`plugins/registry`, on
      by default in the chart) that serves media type `plugin` through the
      existing contract, so the core gets the marketplace for free:
      - `library`: installed plugins plus what the registries offer, with
        fields (version, latest version, contract version, media types,
        registry, status). The library's filter, sort and group, and its
        table and cover views, work unchanged.
      - `search`: the registries' catalogues.
      - `request`: install. The request lifecycle already fits:
        requested → approved (by an admin) → available (deployed and
        registered). Uninstall and update ride the same.
      - `calendar`: plugin releases.
      - An update is simply "latest version > installed" as a field, with
        no update logic in the core.
      - The privilege sits in that optional pod, never in the core:
        principle 2 and the core-minimal direction hold, and the core
        still names no media type.
    - **Contract additions this needs** (additive, v1):
      - A media-type hint for where the UI puts it, so `plugin` sits under
        Settings/Admin, not between Books and Comics. A generic flag such
        as `MediaType.section: library | admin`, not a special case for
        `plugin`.
      - A plugin-facing read of what's registered (`/api/v1/plugins` with
        the plugin token), so the registry plugin knows what's installed
        without its own bookkeeping.
      - Request approval by an admin, which needs the next point.
    - **Prerequisite: roles. See item 19** (decided: the first user is
      admin; groups admin / user / guest). Custom registries are
      instance-wide, admin-only settings (in the store), not per-user ones.
    - **Trust:** a custom registry is someone else's code running with the
      plugin token. Show the registry beside every plugin. Signing is item 20.
    - **Update (user, 2026-11-24): plugins run either in containers or
      in-process.** The goals:
      - palantarr runs as a local or portable system: a desktop app, or one
        portable container.
      - A marketplace install puts a plugin straight into a running
        instance.
      - It's optional: off by default in Helm, and it can be enabled. When
        it's off, the marketplace shows installation instructions for the
        plugin (the `manual` installer above).
      - **The proposed recommendation for in-process: WebAssembly components**
        (wasmtime, WASI 0.2).
        - Rejected: native dylibs (Rust has no stable ABI; unsafe; a build
          per OS and arch; a crash takes the server down) and compiled-in
          crates (they can't be installed at runtime).
        - Rejected for now: a supervised child process (it's the same HTTP
          contract, but needs a binary per OS and arch, and there's no
          sandbox).
      - **One contract, two transports.** An in-process plugin is the same
        HTTP plugin compiled to a `wasi:http` component: the host hands it
        `/v1/...` requests in memory instead of over the network. Same
        paths, same JSON, same `Capability` handling. In the SDK, the
        plugin author writes the same trait; the build target picks a
        container image or a `.wasm`. This brings back an earlier project's "one
        Service, several transports", which the audit left out (its "Left"
        section, Tauri command layer), so the audit should record that it
        has returned in this form.
      - **The plugin host is in the core, so it must be minimal and
        optional:**
        - It loads `.wasm` plugins from the data directory (the
          PVC). That's why Kubernetes immutability doesn't matter, and no
          RBAC is needed.
        - It verifies the digest and signature from the registry index.
        - It registers them in the same registry as network plugins
          (principle 2: no lists).
        - It enforces limits per plugin: an epoch/fuel CPU limit, memory, a
          timeout (principle 3).
        - Outbound HTTP only to hosts the plugin's manifest declares
          (`wasi:http` outgoing, allow-listed by the host).
        - **Weight, decided direction (user, 2026-11-24): two server
          images, the chart picks one.** The plugin host is a cargo feature
          (`plugin-host`). The lean `palantarr-server` image is built
          without it and doesn't contain wasmtime at all;
          `palantarr-server-wasm` (name to confirm) is built with it, from
          the same `crates/server/Dockerfile` (two targets, or a feature
          build arg) on the shared bases of item 15.
          - Chart: `pluginHost.enabled: false` by default; when true, the
            image helper selects the `-wasm` image and sets
            `PALANTARR_PLUGIN_HOST=true` (the data PVC is already there from
            Storage).
          - Compose: a `compose.wasm.yaml` override, or an image variable.
          - Bake: both targets.
          - The desktop app is always built with the feature.
          - No silent fallback: a lean server asked to host plugins refuses
            to start, with "this build has no plugin host: use the
            palantarr-server-wasm image". The Doctor shows whether the host
            is on.
      - **The registry index lists both artifacts per version**: `image`
        (container) and/or `wasm` (component, by digest). A plugin ships
        one or both.
      - **Install flow with the host on:** an approved `request` for a
        `plugin` item makes the core's host fetch, verify and load the
        `.wasm`, which then registers as usual. With the host off, the
        same request shows install instructions (or uses the `kubernetes`
        installer, if that's enabled).
      - **Declarative in-process plugins (aligned 2026-11-24):** users who
        want GitOps / `.env`-driven config without running separate containers
        declare a list of plugins (e.g. `PALANTARR_PLUGINS=radarr-integration,sonarr-integration`
        or pinned `id@version`, a mounted config file, or Helm values). On
        startup the plugin host reconciles `/data/plugins/`: cached matching
        digests load straight from disk; missing or updated ones are pulled
        from GHCR as OCI `.wasm` artifacts, verified (digest + cosign), and
        cached — reusing the same install code as the UI store. Pre-mounted
        read-only `.wasm` files (Docker bind mount, K8s OCI `image` volume,
        or init container) also load directly with zero network. Declared
        plugins show as locked/managed in the UI (same pattern as
        `PALANTARR_ADMINS` and env-var settings).
      - **Desktop and portable:**
        - The desktop app can embed the server (it's already a
          library, `palantarr_server`) plus the plugin host, and so run with
          no server elsewhere.
        - This brings back an earlier project's portable data paths
          (an earlier project's crate: a `.portable` sentinel, the OS data directory),
          which the audit lists as waiting for storage.
        - A "portable docker" is one container: server, web and wasm
          plugins.
      - **Secrets for in-process plugins:** decided in item 17 (both
        environment variables and sealed admin-stored secrets in palantarr,
        resolved by one SDK resolver).
      - **Prerequisites, in order:** roles/admins → the registry index
        format with both artifact kinds → the SDK's `wasi:http` target and
    - **Done** (acba41ed, 8e1b58e5, [Deployment modes](administering/deployment-modes.md) ·
      [Kubernetes](administering/kubernetes.md) ·
      [Desktop & native](administering/desktop.md) ·
      [The plugin contract](developing/plugins/contract.md#in-process-webassembly-transport) ·
      [Writing a plugin in Rust](developing/plugins/rust.md#webassembly-component-in-process-mode)):
      added `wasm` / `wasm_sha256` to `registry/index.yaml` and `plugins/registry`,
      SDK `wasm` feature + `export_wasm!` (`wasm32-wasip2`), dual-target builds
      for all 9 standalone plugins, optional `plugin-host` feature on
      `crates/server` (Wasmtime WASI 0.2, 64 MiB cap, 15s epoch timeout, SHA-256
      verification, outbound host allowlist, `/data/plugins/` persistence,
      declarative `PALANTARR_PLUGINS`, read-only `PALANTARR_PLUGINS_DIR`,
      lean-build fail-fast, Doctor check, `/api/v1/host*`), `palantarr-server-wasm`
      image target, opt-in namespace-scoped in-cluster Kubernetes pod installer
      (`PALANTARR_K8S_INSTALLER=true`, `server.kubernetesInstaller.enabled`),
      one-click install/update/uninstall in `plugins/registry` (`store.js`) for
      both Wasm and Kubernetes modes, and standalone Tauri desktop app embedding
      `palantarr-server` (`plugin-host`) with OS/portable (`.portable`) data
      paths and auto-generated `secret.key`. (Signing enforcement is tracked in
      item 20.)
        a demo plugin built both ways → the plugin host behind its flag →
        the marketplace (registry plugin) → embedding in the desktop app and
        portable paths.
    - **Mobile apps (Android, iOS):** the same Tauri shell, with no embedded
      server: a phone opens a server's own page, so the deployment's login
      applies.
      - **Done** (5b964d3, [Desktop](administering/desktop.md)):
        authenticated remote connections. The shell tells every page it's
        inside the app and where its home is; the embedded server's address
        is given only to the app's own pages; connecting opens the server's
        page (login and same-origin `/api` as in a browser), remembered for
        the next launch, with **Switch server** back home.
      - **Done** (`d54a37d`): the mobile entry point, the embedded server
        on desktop only.
      - **Done** (0af924d, [Desktop](administering/desktop.md#android)):
        the Android build, in containers (`desktop/android.Dockerfile`,
        `./palantarr.sh android`), the SDK's license accepted by the user
        2026-11-28; a debug APK for arm64 and x86_64.
      - **Done** (`0a02aca`, [Desktop](administering/desktop.md#android)):
        CI builds it on every push (the APK kept with the run), and builds
        the app's Rust for iOS on macOS. **Left:** running the APK on a
        device or emulator, release signing and store packaging, the iOS
        app itself (it needs signing).
      - **Part done** (44fc43b): run on an emulator (Android 15,
        x86_64) against the local stack: the app's home asks for a server,
        the deployment's login (Dex) comes up in the app and signs in. A
        server's page then offered to connect again: the UI took any page
        inside the app for the app's home and never asked its own origin
        for a server; now only the app's home does. Seen there, **left:**
        the page draws under Android's status bar (edge-to-edge, no
        safe-area inset), and under 820px the sidebar rail hides only the
        nav labels, so its search box, server badge and footer links
        overflow it; release signing, store packaging, the iOS app.
      - **Done** (f71592e, on the emulator): the phone layout. Under
        640px the sidebar is a drawer from a corner button; to 820px a rail
        of icons; the page is edge to edge inside the safe-area insets, so
        clear of the status bar. **Left, deferred** (owner, 2026-12-04):
        release signing, store packaging and the iOS app.
    - **Answers (user, 2026-11-24):**
      - (a) `manual` is fine at first, but **one-click is the aim**: it's
        what makes palantarr easy. The `kubernetes` installer and the wasm
        plugin host are the way there, not optional extras to drop.
      - (b) Roles: the first user is admin, everyone after is `user`, and
        maybe a `guest` group. See item 19.
      - (c) Signing: the user asked what enforcing it would take. See item
        20; not decided yet.
      - (d) **One repo for everything for now**: the default registry index
        lives in `palantarr/palantarr` (e.g. `registry/index.yaml`), served
        from the repo (raw URL or the GitHub Pages site), not a separate
        `palantarr/registry` repo.
      - (e) **WebAssembly components for in-process plugins: agreed.**
      - (f) Secrets: both env and stored. See item 17.
      - (g) Two images; the chart picks the wasm one when
        `pluginHost.enabled`. **Name confirmed: `palantarr-server-wasm`.**

## Plugin settings and secrets

17. **Plugins declare their settings; each is resolved from the environment
    first, then from palantarr's stored config; a required one missing from
    both fails validation, and the Doctor shows it.** Decided by the user,
    2026-11-24. It applies to every plugin, in a container or in-process,
    and replaces the "secrets only from env" rule.
   **Done** (04c93db). [Settings and storage](developing/plugins/settings-and-storage.md)

## Doctor: checks plugins register

18. **Adding a plugin registers its checks with the Doctor automatically,
    with their parameters, and the Doctor starts reporting on them at
    once.** User, 2026-11-24.
    **Done** (425c08d). [Settings, checks and storage](developing/plugins/settings-and-storage.md#checks)

## Users and groups

19. **Groups: the first user is admin, everyone after is a user, and
    guests.** Decided by the user, 2026-11-24.
    **Done** (78c0d20). [Users and login](administering/users-and-login.md) · [Security](administering/security.md)

## Signing

20. **Enforce signing for the default registry.** Decided by the user,
    2026-11-24. Custom registries: the per-registry admin policy below
    (require by default, admin may turn it off with a warning). The proposed
    write-up of what it takes:
    - **Signing (publisher side): cosign keyless**, in GitHub Actions. The
      workflow's own OIDC identity is the signature. There are no keys to
      keep, and every signature is logged publicly (Rekor). Container
      images are signed by digest. `.wasm` plugins are pushed to ghcr as OCI
      artifacts and signed the same way, so it's one mechanism for both.
      Cost: a few lines in the release workflow, plus the same in the
      plugin template so third-party authors sign too.
    - **The registry index pins, per version:** the digest, and the
      expected signer: an issuer (`token.actions.githubusercontent.com`)
      and identity (the workflow's URL, matched by pattern). An entry with
      no signer is "unsigned".
    - **Verification (palantarr side):**
      - **In-process (wasm) installs: palantarr can enforce fully.** The
        plugin host verifies the digest and signature before loading,
        with the `sigstore` Rust crate. That dependency only goes in the
        `-wasm` image, so the lean core stays lean. Cosign bundles carry
        their own log proof, so verification also works offline (the
        desktop app, portable use) against Sigstore's trust root,
        embedded in the build.
      - **One-click Kubernetes installs: palantarr can enforce.** It
        verifies before creating the Deployment, and deploys by digest so
        what was verified is what runs.
      - **Manual installs: palantarr cannot enforce**, because the user
        runs `helm` themselves. Enforcement there belongs to the cluster:
        an admission controller (Kyverno or Sigstore's policy-controller)
        that refuses unsigned images. The chart can ship that policy,
        optional and off by default. palantarr can't check afterwards
        either: a plugin registers with a URL, and any image digest it
        reported would be its own claim, so worthless as proof.
    - **Policy (admin setting, per registry):** "require signatures", on by
      default and on for the default registry. A custom registry declares
      its signer in its index. Turning the requirement off for a registry
      is an admin decision, with a warning on every install from it.
    - **What it takes, in order:**
      1. Signing in palantarr's release workflow (Roadmap item 4).
      2. The signer fields in the index format (item 16).
      3. Verification in the wasm host and in the Kubernetes installer.
      4. The per-registry policy setting (needs item 19's admin).
      5. The optional admission policy in the chart.
      6. The plugin template's signing workflow.
      7. Docs: SECURITY.md (what is and isn't guaranteed: notably, manual
         installs are only as safe as the cluster's admission policy).
    - **Done** (8e1b58e5, 2f7b99f9, [Security](administering/security.md#signing--supply-chain-verification)):
      added cosign keyless OIDC signing for container images, OCI `.wasm`
      artifacts, and Helm charts plus multi-OS desktop release builds in
      `.github/workflows/ci.yml`; `signer` fields in `registry/index.yaml` and
      `plugins/registry`; pure-Rust ECDSA P-256 / Fulcio X.509 cosign verifier
      (`crates/server/src/signing.rs`) supporting `.sig` manifests and OCI 1.1
      Sigstore bundles, wired into `plugin_host` and `k8s_installer` (pinning
      deployed images by verified digest) with local/dev compatibility via
      `PALANTARR_VERIFY_SIGNATURES=auto|strict|false` and per-registry
      `unsignedRegistries`; optional Kyverno / Sigstore admission policy in
      `deploy/helm/palantarr`; and Doctor warnings when disabled.

## Sidebar, round two (from a screenshot of e9a98a8)

21. **Library collapses its media-type children in the sidebar.** Media
    types now sit indented under Library (`by_media_type`), so what remains
    is a chevron on Library to fold them away, with fold state kept per
    user in their settings document (localStorage in demo mode).
    **Done** (acba41ed): added a `.nav-chevron` toggle on `by_media_type` sidebar views
    in `web/app.js` and `web/linear.css`, persisted per user in
    `sidebar_folded` (or `localStorage` in demo mode).

## Features as plugins ("should calendar be a plugin?")

22. **Make the core's features plugins too: requests, home, calendar,
    library, search, reports, and later a Homer-style dashboard.**
    **Done** (ccf1b428, 251715c7, ffc793a9, 25091e0a, 444fc4b2,
    20e7edde, 5c0e0205, 2f7b99f9) — contribution points, plugin-facing API, per-plugin storage, UI
    host API/iframe sandbox, built-in plugins (`calendar`, `library`,
    `registry`, `search`), standalone native plugins (`requests`, `reports`,
    `age-restriction`), and part (b) per-plugin admin screen trust
    (`plugin_trust` table, `PUT /api/v1/plugins/{id}/trust`, signed plugins
    defaulting to in-app, unsigned defaulting to framed, amber Doctor warning
    for unsigned in-app plugins, and `PALANTARR_IN_APP_PLUGINS` for local dev).
    [Writing plugins](developing/plugins/overview.md) ·
    [Contract](developing/plugins/contract.md) ·
    [Security](administering/security.md#plugins).
    - **Original design record (2026-11-24):**
    - **Where the Requests entry comes from today:** the main thread's
      contract work (3820bda) put requests in the core.
      `crates/server/src/media.rs` (`list_requests`, `make_request`,
      `withdraw_request`) keeps them in the store's `requests` table and
      asks the provider's `request` capability to fulfil them and say how
      they stand. The web app's `renderRequests` and Home's request tiles
      read them.
    - **The idea is sound, and it's the natural end of the core-minimal
      rule.** The core keeps:
      - the plugin registry and contract;
      - users, groups and login;
      - the store;
      - settings, and their resolution (item 17);
      - the Doctor;
      - the fan-out/merge machinery (principle 3, in one place);
      - the UI shell: layout, navigation, Settings, docs, the palette.

      Everything a user would call a feature is a plugin.
    - **Not a fake media type: two kinds of contribution.** A "component"
      media type would be a special case wearing a media type's clothes.
      Instead, the manifest grows **contribution points** (VS Code style),
      and one plugin may contribute any of them:
      - `media_types` (what providers do today: data for library,
        calendar, search, request fulfilment).
      - `views`: a sidebar entry (id, label, icon, section, position) and
        the UI that renders it.
      - `widgets`: tiles for the Home page.
      - `settings` (item 17) and `checks` (item 18), as already planned.

      So `demo-books` contributes media types; a `calendar` plugin
      contributes a view; a `requests` plugin contributes a view, a widget
      and settings (auto-approve). A Homer-style plugin contributes a view
      and widgets and no media at all. Nothing is special-cased.
    - **Plugins contribute into existing screens, not only whole screens**
      (confirmed by the user, 2026-11-24, from the artwork case, item 23).
      There are two kinds of contribution point:
      - **Views:** a whole screen and its sidebar entry.
      - **Slots:** named places in a screen someone else owns, which other
        plugins fill. The shell owns some slots:
        - `settings.section`: a section on the Settings page;
        - `home.widget`;
        - `item.panel` / `item.action`: on an item's detail and its
          actions;
        - `toolbar.action`;
        - `doctor.check`: item 18, already this.

        **Plugins can declare slots of their own** for others to fill.
        For example, the library plugin declares `library.item.action`;
        the artwork plugin fills `settings.section`. Slot ids are
        namespaced by their owner. Each slot has a documented, versioned
        shape, and where several contributions land in one slot they are
        ordered and labelled by their plugin.
      - **Declarative first, code only when needed.** Most contributions
        need no plugin UI code at all:
        - a settings section is item 17's schema, rendered by the shell as
          a form;
        - a widget can be a declared stat or list the shell draws.

        Only something the shell can't draw from data (the artwork
        plugin's sortable, toggleable source list; a custom widget) ships
        a web component for its slot. Declarative contributions are safe
        whether the plugin is signed or not, look consistent, and keep
        working in demo mode from fixtures.
      - **Framed code in a slot** (unsigned, (b) below): the shell sizes
        the iframe to its content (it reports its height over
        `postMessage`), so a framed section sits in Settings like any
        other.
    - **Feature plugins consume capabilities, providers supply them.** The
      calendar plugin doesn't call every provider itself. It asks the
      core's plugin-facing API ("the merged `calendar` capability for this
      range, for this user"), so fan-out, timeouts and failure reporting
      (principle 3) stay in one place, and every feature gets them free.
      That API is the existing `/api/v1/...` merge, made reachable by
      plugins (plugin token, acting for a user).
    - **The hard part is UI contributed by plugins.** Today `web/` is the
      only UI (principle 4). For a plugin to own a view, it has to ship UI:
      - **Proposed:** each view is a **web component** (a custom element in
        a plain ES module, no build step, matching principle 4), served by
        the plugin and passed through the core at
        `/api/v1/plugins/{id}/ui/...`. The shell loads it when the route is
        opened and gives it a small, versioned host API: `api`, `el`, the
        table/chart helpers, toast, the current user.
      - **Trust:** a same-origin module can do anything the user can. So
        only admin-installed, signed plugins (items 19, 20) get same-origin
        views, and others are sandboxed in an iframe. Decide with the user.
      - **Demo mode and desktop:** views ship with their plugin, so the
        GitHub Pages demo needs the first-party views bundled with their
        fixtures, and the desktop app with the plugin host loads them from
        the in-process plugins.
    - **Cost of running them: first-party feature plugins are built in,
      not extra pods.** Shipping calendar, library, search, requests, home
      and reports as six more containers would make the lean install heavy.
      Instead, first-party feature plugins are Rust crates implementing the
      same SDK trait, linked into the server and registered at startup
      through the same registry. They use the same contract, but in
      process, with no network and no wasm, so the lean image keeps them too.
      This isn't a shortcut: the contract is identical, and any of them could
      be pulled out into a pod or a `.wasm` unchanged. Each can be turned off
      by config (e.g. a deployment that doesn't want requests). Third-party
      feature plugins are containers or wasm, like providers.
    - **What stays core, honestly:** the shell, the Settings page (it
      renders every plugin's settings form), the Doctor page, the Plugins /
      marketplace entry point, and the docs. Library is the closest call: its
      filter/sort/group over plugin-declared fields (item 10) is generic, but
      it's still a view over a capability, so a built-in plugin is
      consistent.
    - **Requests as a plugin answers the user's auto-approve question.**
      The `requests` plugin owns the workflow (ask, approve or decline,
      auto-approve, notify) and its admin setting. Fulfilment stays each
      provider's `request` capability. The `requests` table moves to that
      plugin's own storage, which needs **per-plugin storage**: a namespaced
      key/value or document API in the core's store, offered to plugins (in
      process: direct; containers: over the plugin API). That's a new
      prerequisite.
    - **Prerequisites, in order:**
      1. Contribution points in the manifest.
      2. The plugin-facing API (merged capabilities, acting for a user).
      3. Per-plugin storage.
      4. The UI host API and web-component loading in the shell.
      5. Built-in plugin registration in the server.

      Then move the features out one at a time, with `verify` green
      after each: requests first (smallest, and it proves storage and
      settings), then home widgets, calendar (with EventCalendar, item 8,
      so it's written once, in the plugin), search, library, and reports
      (item 11).
    - **Decided (user, 2026-11-24):**
      - (a) **Everything is a plugin.** An architectural decision:
        everything follows contracts, so the application is extensible
        without big PRs or forks. First-party feature plugins are compiled
        into the server, as above. CLAUDE.md principles 1, 2 and 4 get
        rewritten around it (the core is registry + contract + users +
        store + settings + Doctor + merge + shell; every feature is a
        plugin).
      - (b) The user deferred to the planner. **Per-plugin, chosen by the
        admin at install, with a safe default:**
        - A view runs **in the app** (same-origin web component) or
          **framed** (sandboxed iframe with no same-origin access, talking
          to the shell over `postMessage` with the same host API, narrowed).
        - At install, signed plugins from a registry that requires
          signatures default to in-app. Unsigned plugins (or ones from a
          registry with signing off) default to framed, and the install
          dialog warns: "unsigned: it will run framed. Running it in the
          app gives it everything you can do." The admin can change it then
          or later in the plugin's settings.
        - It's stored per plugin (instance setting, admin-only, item 19),
          and the Doctor shows any unsigned plugin running in-app as a
          warning (amber, item 18), so it stays visible.
        - Built-in first-party plugins are in-app (they're part of the
          signed build).
        - A framed view can't touch the shell's DOM, the user's session or
          other plugins. The host API it gets over `postMessage` is the
          same contract, so a plugin is written once and works either way.
      - (c) **Wrap up the current UI work at its current scope, then move
        it into plugins straight away.** Home and the sidebar finish as
        they are. EventCalendar (item 8), the library toolbar (item 10) and
        reports (item 11) are not started in the core: they're built as
        plugins once the prerequisites above land. The main thread was told
        on 2026-11-24.

## Artwork without duplication

23. **Don't duplicate posters, thumbnails and other artwork that the user's
    *Arr tools and Jellyfin/Plex already hold (gigabytes across tools).
    Could palantarr reuse Jellyfin's (or Plex's) cache? Should artwork come
    from a dedicated plugin, from each provider, or both? Optional?**
    Raised by the user, 2026-11-24. The proposed analysis is below; not decided.
    - **Where it stands today: palantarr stores no artwork at all.** The
      contract's `image` is "a URL a browser can load" (`crates/sdk`,
      calendar entries and library items), and the Radarr plugin hands
      over Radarr's `remoteUrl` (TMDB's CDN). So there's no duplication on
      disk, but two real problems:
      - The user's browser loads straight from TMDB: a third-party request
        per poster (privacy), and it breaks offline or air-gapped
        (desktop, portable).
      - Radarr already holds those posters locally (`/MediaCover/...`,
        behind its API key) and palantarr doesn't use them. That's
        exactly the reuse the user is after, one tool closer.
    - **Principle, proposed: palantarr never owns an artwork cache by
      default. Artwork is a reference to where it already is.** A new
      CLAUDE.md principle, alongside core-minimal.
    - **Contract (additive, v1): an image may be a reference the plugin
      serves**, not only a public URL:
      - The plugin answers `GET /v1/images/{ref}?size=thumb|card|full` by
        streaming from wherever the art already lives: Radarr's
        MediaCover, Jellyfin's `/Items/{id}/Images/Primary?maxWidth=`, or
        Plex's photo transcoder. It uses its own key (item 17), which never
        reaches the browser (principle 6).
      - The core passes it through at
        `/api/v1/plugins/{id}/images/{ref}`, behind the login, streaming
        and storing nothing, with the upstream's `Cache-Control` and `ETag`
        passed on, so the browser's cache is the only copy palantarr
        causes.
      - Sizes matter: the upstreams resize on the server (Jellyfin
        `maxWidth`, Radarr's `poster-250`), so cards don't pull full-size
        posters.
    - **Who supplies artwork: both, provider first, an artwork plugin
      optional.**
      - **Default: each provider serves its own artwork** from its
        upstream's existing cache (Radarr → MediaCover). No extra plugin
        and no extra disk. Change the Radarr plugin to proxy MediaCover
        instead of handing out `remoteUrl`.
      - **Optional: an `artwork` contribution point** (item 22). A plugin
        says "give me an item's external ids, I'll give you its art". A
        **Jellyfin plugin** resolves by the ids Jellyfin already stores
        on its items (`ProviderIds`: Tmdb, Tvdb, Imdb...), so palantarr
        shows Jellyfin's cached art, including art the user picked or
        uploaded in Jellyfin. A Plex plugin could do the same through
        its GUIDs (lower priority, as the user says).
      - **Admin setting: artwork source order**, e.g. Jellyfin → the
        provider → none. The first source that has art for the item wins;
        the provider's own is always the fallback.
      - This needs items to carry **external ids**: a generic
        `external_ids: { scheme: value }` map. The schemes are strings the
        plugins agree on ("tmdb", "tvdb", "isbn", "comicvine"); the core
        only matches equal strings and never knows what they mean, so it's
        still media-agnostic. Artwork plugins declare the schemes they
        resolve.
      - A Jellyfin plugin would naturally contribute more than artwork:
        `library` availability ("playable in Jellyfin"), and later
        watch state. One plugin, several contributions.
    - **Optional, and off by default: a caching artwork plugin** for where
      no upstream is reachable from the browser's side (desktop, portable,
      offline). It keeps a size-capped, LRU cache in the data directory and
      sits last in the source order. It's the only thing that would ever
      store art, and only when chosen.
    - **Decided (user, 2026-11-24):**
      - (a) **palantarr stores no artwork by default.** Add this as a
        CLAUDE.md principle.
      - (b) **Provider first; Jellyfin as an optional artwork source; an
        admin-set order; Plex later.**
      - (d) **The caching plugin: later**, probably not needed if Jellyfin,
        Radarr and Plex can be used directly.
      - (c) The user asked: if a film is in Radarr and Jellyfin (and Plex
        later), does the admin need a UI to choose where art comes from,
        or is there something simpler? The proposed answer, to confirm:
        - **One ordered list, set once, not a choice per item.** Settings
          → Artwork: the artwork sources in order (drag to reorder). For
          each item, the first source that has art for it wins, and the
          item's own provider is always the last fallback. Nothing else to
          configure, and no per-film picking.
        - **The default needs no UI at all.** With only providers
          installed, each item shows its provider's art. When an artwork
          source is installed (the Jellyfin plugin), it goes to the top of
          the list, on the assumption that a media server's art is the art
          the user curated. The install dialog says so in one line, with
          the setting to change it.
        - **Per-item choices belong in Jellyfin**, which already lets the
          user pick or upload art per item. palantarr follows Jellyfin's
          choice instead of keeping a second one.
        - A per-media-type order (e.g. Jellyfin for films, the provider for
          comics) is the only refinement likely to be wanted, and later.
          The list is generic either way, so it can grow into that without
          a redesign.
        - **The Radarr plugin should still switch from TMDB's `remoteUrl`
          to proxying Radarr's own cache** (MediaCover), whatever the
          order: whenever Radarr is the source that wins, its local copy
          beats the browser fetching from TMDB (privacy, offline).
    - **Refined (user, 2026-11-24): a built-in `artwork` plugin owns this,
      and art can come from art-only plugins.** This follows item 22
      (everything is a plugin):
      - **The `artwork` plugin** (first-party, built in) contributes the
        Settings → Artwork view: every plugin that contributes `artwork`,
        listed in order, each one **enabled/disabled** and **sortable**.
        It also owns the resolution: given an item (its plugin, item id and
        `external_ids`), it walks the enabled sources in order, and the
        first with art wins. The item's own provider image is the final
        fallback. That keeps "which source wins" in one place: the library,
        calendar and home plugins, and the shell, all ask it (through the
        plugin-facing API) and never order sources themselves.
      - **Any plugin can be an artwork source, including ones that do
        nothing else.** Contributing `artwork` means "give me external ids,
        I'll give you art". So:
        - Providers that also contribute it (Radarr: art for anything with
          a TMDB id it knows).
        - Media servers (Jellyfin, later Plex): their cached and curated art.
        - **Art-only plugins**, e.g.:
          - tinyMediaManager: serves the artwork files it writes beside the
            media (`poster.jpg`, `fanart.jpg`), read-only from a mounted
            library path.
          - Kometa: it writes its posters and overlays into Plex/Jellyfin,
            so it's reached through those. A Kometa plugin, if any, would
            point at its asset directory.
          - fanart.tv or TMDB directly: proxied, never stored.
      - **Roles, not one image:** the contract's art gains a generic role
        (`cover`, `backdrop`, `logo`, `thumbnail`), and sources say which
        roles they serve. Later, the order can be per role (one source for
        covers, another for backdrops) without a redesign; at first, one
        order for all.
      - **Still stores no art.** The `artwork` plugin may keep a small
        index of "which source had art for this item" (its per-plugin
        storage, item 22), so it doesn't ask every source on every page.
        References only, never images, invalidated when the order changes.
      - **Metadata, later, same pattern:** titles, overviews and ratings
        from several sources want the same "ordered, enable/disable" model.
        When that's wanted, a `metadata` plugin of the same shape. If
        artwork and metadata end up identical, extract the ordered-sources
        settings into a shell component then. Not before: one use is not a
        pattern yet.
      - Prerequisites: item 22's contribution points, plugin-facing API and
        per-plugin storage; `external_ids` on items; image references the
        core passes through (above).
    - **Done** (`2c98d39`): added principle 9 in `CLAUDE.md` ("never stores a duplicate
      artwork cache by default"); added additive `v1` image proxy contract
      (`plugin-image:` refs, `ImageSize`, `ImageResponse`, `GET /v1/images/{*ref}`
      on native + Wasm runtimes, `GET /api/v1/plugins/{plugin}/images/{*path}`
      with raster content-type allowlist, `X-Content-Type-Options: nosniff`,
      and `Cache-Control`/`ETag`/`If-None-Match` passthrough); added
      `Capability::Artwork` (`ArtworkRole`, `ArtworkLookup`,
      `ArtworkResolveRequest`, `ArtworkMatch`, `POST /v1/artwork/resolve`);
      added ordered reference-only resolver (`crates/server/src/artwork.rs`,
      `GET/PUT /api/v1/artwork/sources`, persisted in `instance_settings`) and
      **Settings → Artwork** reorder/toggle UI in `web/app.js`; upgraded
      `radarr-integration` (`/MediaCover`), `sonarr-integration`
      (`/MediaCover`), `jellyfin-integration` (`/Items/{id}/Images/...`), and
      `plex-integration` (`/photo/:/transcode`) to proxy local artwork and serve
      as `Artwork` sources; covered end-to-end by
      `crates/server/tests/artwork_and_merging.rs`.
    - **Note on future metadata/artwork downloaders (rides on 35 / 61 / 63):**
      downloading canonical sidecar files (`poster.jpg`, `fanart.jpg`,
      `movie.nfo`, ROM boxart/manuals) onto shared storage (item 63) or
      tracking/downloading curated artwork/metadata sets (MediUX/TPDB sets,
      DAT packs) is *not* duplication: a sidecar/set downloader writes canonical
      files once and registers as a top-priority `Artwork` source so this
      resolver, media servers, and client downloads (item 65) all reuse the
      same files.

## Writing: README, docs, repo description

24. **Cut the README and docs to plain fact; fix the repo description.**
    User, 2026-11-24. Standing rule saved in memory
    (`docs-terse-factual`): terse, matter-of-fact, one place per fact,
    nothing that goes stale.
   **Done** (083f3ee and 22c923c).

## Dashboard plugins and public pages

25. **Kubernetes/Docker integration plugins, so palantarr can be a
    Homer/Homepage-style dashboard; plugins can expose pages to guests or
    the public as entry points.** Raised by the user, 2026-11-24. Today the
    user runs three Homepage instances, each behind its own Dex/OIDC
    config, because Homepage has no users; palantarr has them.
    - **Verdict (the proposed): reasonable roadmap, not scope creep, once
      items 19 and 22 land.** With everything a plugin, a dashboard is a
      plugin contributing a view and Home widgets (item 22), and per-group
      visibility comes from item 19. The core gains nothing dashboard-
      specific. The product stays a media library first (item 24's
      description); the dashboard is an optional first-party plugin, off
      by default.
    - **Plugins:**
      - `dashboard`: the view (groups of tiles: name, icon, link, status,
        optional widget), configured as items in its own settings, each
        entry visible to chosen groups. One instance and one login replace
        the three Homepage instances: each group sees its own dashboard.
      - `kubernetes-integration`: discovers services from
        Ingresses/HTTPRoutes and palantarr's own annotations, and
        contributes tiles plus status (pod ready, restarts) to the
        dashboard's slot (item 22: the dashboard declares a
        `dashboard.tile` slot). Read-only RBAC (list/watch Ingresses,
        Services, Pods) on the plugin's own ServiceAccount: the privilege
        sits in the plugin, never the core.
      - **`homepage-integration` (user, 2026-11-24): a separate plugin,
        the same way Radarr has one.** It reads Homepage's own config
        (`gethomepage.dev/*` annotations, `services.yaml`) and contributes
        the same tiles to the dashboard's slot, so an existing Homepage
        setup moves over by installing it. Neither the dashboard nor the
        kubernetes plugin knows Homepage exists.
      - `docker-integration`: the same from container labels (read-only Docker API,
        via a socket proxy that allows only reads, never the raw socket).
      - Service widgets (Homepage-style "Radarr: 3 queued") come from the
        plugins that already talk to those services, contributing to the
        same slot. No duplicate integrations.
      - **Uses item 68 (Custom frontends):** instead of bespoke portal chrome,
        `dashboard` ships a premade default frontend definition under item 68
        (and its public entry points reuse item 68's routing and access rules).
    - **Guest vs public: two different things.**
      - **Guest** (item 19) is a signed-in user with few permissions.
        Dashboards visible to `guest` need nothing new.
      - **Public** means not signed in at all. That's new, and it touches
        principle 5 (auth belongs to the deployment):
        - Plugin views may declare `access: public`. Nothing is public
          until an admin turns it on per view (off by default; the Doctor
          lists every public view, as a warning, item 18).
        - The chart gains a public path (e.g. `/p/...`) where
          oauth2-proxy is skipped (`--skip-auth-route`, or a separate
          Ingress without the auth annotations). The server serves only
          views and API calls marked public there, as an `anonymous`
          principal with no settings and no requests.
        - **Security, must be done properly:** on a route that skips the
          login, nothing sets the user headers, so a client could send
          `X-Auth-Request-Email` itself and be anyone. The ingress must
          strip incoming `X-Auth-Request-*` headers on every route
          (and the NetworkPolicy keeps the server unreachable except
          through it), and the server must treat the public path as
          anonymous whatever headers arrive. `verify` asserts both:
          a forged header on the public path is ignored, and a non-public
          view there is refused.
    - **Prerequisites:** item 19 (groups), item 22 (views, slots,
      plugin-declared settings, per-plugin storage), item 17 (settings),
      then public access in the chart and server. The dashboard plugin
      first, kubernetes second, docker third.
    - **Questions for the user:** (a) dashboard as an optional
      first-party plugin, with palantarr's description staying
      media-first? (b) is public access wanted, or would `guest`
      (signed in) cover the three current Homepage audiences?
    - **Done** (`2c98d39`, `2420feb`, Wave 6, [Dashboard](../plugins/dashboard/docs/README.md) ·
      [Security](administering/security.md)): `dashboard` (group-scoped service
      link dashboard with `dashboard.tile` slot, brokered `dashboard.tiles`,
      and premade **Dashboard** custom frontend under item 68),
      `homepage-integration`, `docker-integration`, and `kubernetes-integration`
      (Ingress discovery) all ship; Wave 6 added opt-in public anonymous routes
      (`/p/<slug>`, `/api/v1/public/frontends/{slug}/...`) with `CustomFrontend.public`
      (off by default), strict ignoring of `X-Auth-Request-*` headers for a
      read-only `anonymous` principal, policy & scope enforcement, Doctor
      `public-frontends` warning check, Admin toggle, Helm
      `ingress.publicRoutes.enabled`, and nginx stripped `/p/` & `/api/v1/public/`
      locations (covered by `crates/server/tests/public_frontends.rs`).

## Naming: no outside tool in palantarr's own code; integrations say so

26. **No palantarr code outside an integration plugin ever names an
    existing tool** (Radarr, Sonarr, Homepage, Jellyfin, Plex, Kometa,
    TMDB...). That covers the core, the SDK, the web shell and the
    generic first-party plugins (dashboard, artwork, requests, library...).
    Anything that talks to or imitates an outside tool is its own
    plugin, and **its name says it's an integration.** User, 2026-11-24.
   **Done** (0547eb9). [Radarr integration](../plugins/radarr-integration/docs/README.md)

## Home: widgets from plugins, a layout each user edits

27. **Every plugin can offer widgets (the calendar plugin's "Coming up
    this week", the reports plugin's reports...), and each user arranges
    their Home: adds, removes, moves, resizes and configures widgets.**
    User, 2026-11-24. The inspiration is the Azure Portal's editable
    dashboards; the user has built this before with angular-gridster2.
    - **Already there:** the main thread's slot work (item 22) has
      `home.widget` fills (`stat`, `list`, `component`) in the contract
      (`crates/sdk`). This item extends them.
    - **Widgets from feature plugins, not the shell:** "Coming up" moves
      out of Home's code into the calendar plugin's `home.widget` fill;
      library counts into the library plugin's; open requests into the
      requests plugin's. **Every saved report can be a widget** (item 11):
      reports contribute a `home.widget` with a "report" parameter, plus a
      "Pin to Home" action on a report (Azure's "pin to dashboard"). Any
      view may offer "Pin to Home" for something it shows.
    - **Contract additions to a widget fill (additive):**
      - size hints: default, min and max width/height in grid cells;
      - **parameters**, as a settings-style schema (item 17), so one
        widget can be placed several times, configured differently. E.g.
        "Coming up" with range = this week / next month, filtered by media
        type; a report widget per report. That's the Azure screenshot's
        pattern: the same chart once per team.
      - the dashboard's shared context (below), which a widget may use.
    - **The grid: GridStack.js** (MIT, plain JS, no dependencies, drag and
      resize, layout as JSON, column breakpoints for phones).
      angular-gridster2 is Angular-only, so it can't be used with a
      no-framework UI. Vendor a pinned GridStack into `web/vendor/`, the
      same way as EventCalendar (item 8). Record it as the second
      third-party UI library.
    - **Layout per user, in their settings document** (Storage): widget
      instances `{ plugin, widget, instance id, x, y, w, h, parameters }`.
      Edit mode adds, removes, resizes and configures; view mode is
      read-only. Export and import come free with settings export.
      - **Default layout:** an admin sets the instance's default Home (an
        instance setting, item 19), and new users start from it. "Reset to
        default" is in the user's edit mode.
      - **Later:** several named dashboards per user, and dashboards
        shared with groups (Azure's "Shared dashboard"). Only the layout
        is shared; each viewer's data is still their own.
    - **Dashboard-wide context, like Azure's toolbar:** auto-refresh
      (off / interval), and a time range that widgets which use time pick
      up (the calendar widget's window, a report's period). A widget can
      override it in its own parameters.
    - **A widget whose plugin is gone stays in place** as a placeholder
      ("Calendar is unavailable"), like Azure's "Resource not found" tile.
      It isn't silently dropped (the same rule as item 18), and it can be
      removed in edit mode.
    - **Rendering:** `stat` and `list` are drawn by the shell from data;
      `component` widgets are web components given their cell's size; a
      framed (unsigned) widget's iframe fills its cell. One widget failing
      shows an error in its own cell only (principle 3).
    - **Home is then the `home` plugin's view hosting the grid** (item 22),
      not shell code.
    - Prerequisites: item 22's slots (done in part) and per-plugin settings
      schema (item 17, for parameters); item 19 for the admin default.
      Before the grid, move "Coming up" and the other tiles out of Home into
      their plugins' widgets.
    - **Done** (`2c98d39`, [Using palantarr](operating/using.md#home) ·
      [UI and contributions](developing/plugins/ui-and-contributions.md#configurable-home-widgets)):
      added `WidgetSize`, `WidgetParam`, `uses_time_range`, and `FillContext::params` /
      `time_range` to `palantarr-sdk` (with server query forwarding across native and
      Wasm plugins); upgraded `calendar`, `library`, `requests`, `reports` (new
      `palantarr-report-widget` + **Pin to Home** action via `host.pinToHome`), and
      integration widgets with sizing/parameters; added `instance_settings` migration +
      `GET`/`PUT /api/v1/home/default` (admin-only write); vendored GridStack.js v11.5.1
      into `web/vendor/gridstack/` and built the editable drag-and-resize Home dashboard
      (`web/lib/home.js`) with shared time range & auto-refresh toolbar, per-widget
      configuration modal, unavailable-plugin placeholders, per-user settings storage
      (demo `localStorage` fallback), and admin default layout saving.

## Logos

28. **Use the new logos everywhere; replace the placeholders.** User,
    2026-11-24.
   **Done** (acfb3e4).

## Custom CSS and JS, themes

29. **Allow custom CSS (and JS) in the web app, maybe through plugins.**
    User, 2026-11-24 ("custom css, custom cs": read as CSS and JS; confirm).
    - **A theme API first, so custom CSS doesn't break on every release:**
      `linear.css`'s design tokens (CSS custom properties: colours, radii,
      spacing, fonts, for light and dark) become a documented, versioned
      surface, plus a small set of documented hooks (`data-` attributes or
      stable class names on the shell's regions: sidebar, header, cards,
      tiles). Everything else in the markup is internal and may change.
      Documented in `docs/`, once.
    - **Themes as plugins:** a `theme` contribution point (item 22) is a
      stylesheet the plugin serves, setting tokens and styling the hooks.
      Each user picks a theme in their settings, and an admin sets the
      instance default. With built-in light and dark as the first two
      themes, plugins and built-ins work the same way.
    - **Custom CSS without a plugin:**
      - Admin: instance-wide CSS (an instance setting, item 19), loaded
        after themes.
      - Each user: their own CSS in their settings document, loaded last.
        Optional, and an admin can turn it off.
      - Served by the server as a stylesheet (never inlined), so a strict
        Content-Security-Policy still holds. CSS can still make requests
        (`url()`), so the CSP's `img-src`/`font-src` decide what it may
        load. Document that.
    - **Custom JS: only through plugins, no free-text box.** Script runs as
      every user who loads the page, so pasted JS from an admin is a
      stored-XSS by design. It belongs in a plugin with the trust model
      from item 22: signed and in-app, or unsigned and framed, chosen by an
      admin at install. A plugin that only adds behaviour contributes a
      component to the shell's slots. Same capability, with review and
      signing behind it.
    - **Demo mode:** the theme picker and user CSS work from localStorage.
    - **Simplified (user, 2026-11-24): the purpose is themes and custom
      functionality, and item 22 covers almost all of it.** What the core
      actually adds:
      1. A `stylesheet` fill kind for a shell slot (`shell.theme`): a
         plugin serves CSS, and the shell loads it.
      2. The documented token and hook surface above.

      Everything else is a plugin:
      - Themes are plugins filling `shell.theme`, picked per user, with an
        admin default.
      - **Free-text custom CSS is a plugin too** (`custom-css`: a settings
        text box, admin-wide and optionally per user, served back as its
        stylesheet fill), not core code.
      - Custom functionality is component fills under the existing trust
        model.

      The admin/user CSS boxes above become that plugin's settings.
    - Prerequisites: item 22's contribution points, item 19 for admin
      settings; the token surface can be documented before them.
    - **Done:** ([Theming & whitelabeling](developing/theming.md) ·
      [Custom CSS](../plugins/custom-css/docs/README.md)): added additive
      `FillContent::Stylesheet` + `shell.theme` slot in `crates/sdk` (updating
      `docs/developing/plugins/reference.md`), served plugin theme CSS through
      `crates/server/src/plugin_ui.rs` as external `text/css; charset=utf-8`
      with `X-Content-Type-Options: nosniff` (preserving strict CSP), stabilized
      `web/linear.css` design tokens (`--bg-*`, `--fg-*`, `--accent-*`,
      `--radius-*`, `--font-*`) and `data-region` hooks, wired the Theme picker
      in **Your settings** + instance default theme in Admin Branding (with
      `localStorage` support in demo mode), and shipped the standalone
      `palantarr-plugin-custom-css` plugin (`plugins/custom-css/`, native HTTP
      + `wasm32-wasip2`, listed in `registry/index.yaml`) providing admin-wide
      and optional per-user custom CSS with size caps and sanitization.

## Demo plugins must not look like features

30. **Rename the demo-books plugin's "Shelf" view so it's obviously a demo,
    not a default feature.** User, 2026-11-24. Shelf (added in 24484c2)
    shows plugin views, a Home stat, an item panel and per-plugin storage,
    but in the sidebar it reads as a built-in palantarr feature.
   **Done** (acfb3e4).

## Plugin-declared sidebar groups, and a games demo to show them

31. **Plugins can create sidebar groups; a new demo plugin uses one.**
    User, 2026-11-24.
    - **Contract (additive):** a manifest may declare sidebar groups
      `{ id, label, icon, position, collapsible }`, and its views may name
      a group to sit in. Group ids are namespaced by the plugin. A view
      with no group goes where its `section` says (item 30: no grouping
      forced by the shell). Several plugins may put views in a group
      only when it's declared shareable; otherwise a group is its own
      plugin's. Collapse state is per user, kept with the Library fold
      (item 21).
    - **A `demo-games` plugin to show it off** (the user's idea: games,
      ROM-style):
      - A `game` media type in the Library (item 21), with plugin-declared
        fields (platform, players, genre, year, rating) so the library's
        filter, sort and group (item 10) get a third, different shape to
        prove against.
      - A sidebar group, e.g. "Arcade (demo)", holding two or three views:
        a "Consoles (demo)" view (games grouped by platform), and a "Play
        log (demo)" view using per-plugin storage. It also contributes a
        Home widget ("recently played").
      - Calendar entries (release dates of made-up games), so the calendar
        shows three plugins' entries.
      - **All made up, like the other demos:** invented titles, invented
        platforms (e.g. "Pixel-8", "Vectra 16"), generated cover art. **No
        ROMs, no real games, no console or company names.** Shipping or
        naming real ROMs is a copyright problem, and real platform names
        are outside tools (item 26).
      - Every label says "demo" (item 30).
      - **Alternative raised by the user: real open-source/homebrew games
        as the demo data.** Workable, with conditions:
        - Candidates, from memory, **each licence to be verified on pickup**:
          - Super Tilt Bro (NES, reportedly WTFPL);
          - Nova the Squirrel (NES, GPL code);
          - Shiru's NES homebrew (Alter Ego, Lan Master...; reportedly
            released free with source);
          - Tobu Tobu Girl (Game Boy; reportedly MIT code, CC-BY art);
          - µCity (Game Boy, GPL).
        - **Metadata only, never the ROM files.** palantarr shows and
          manages; it doesn't need the binaries. Title, author, year,
          licence, homepage link, and a cover or screenshot only where its
          licence allows redistribution, with attribution in the plugin's
          docs. That keeps the repo small and copyright clean.
        - **Tension with item 26:** real games bring real platform names
          (NES, Game Boy) as field values. That's data describing the game,
          not palantarr code naming a tool, so arguably fine, but it's the
          user's call. The made-up-everything option avoids the question.
      - Add it to `palantarr.sh`'s local stack and `verify` (the group is
        in the merged contributions; its views load), plus a demo-mode
        fixture.
    - **Done** (25471e34, Wave 7, [Contract reference](developing/plugins/reference.md) ·
      [Demo games](../plugins/demo-games/docs/README.md)): added additive `v1`
      `SidebarGroup` (`Manifest::sidebar_groups`, `View::group`,
      `Contributions::sidebar_groups`) with manifest validation and server-side
      namespacing, shareable vs private group attachment, and empty-group hiding
      (`crates/server/src/contributions.rs`, `crates/server/tests/sidebar_groups.rs`);
      wired collapsible sidebar groups with per-user persisted collapse state in
      `web/app.js` and `web/linear.css`; shipped `plugins/demo-games` with
      real licence-verified open-source/homebrew games metadata (never ROMs) in
      `plugins/demo-games/data/catalogue.json`, the collapsible **Arcade (demo)**
      sidebar group (`Consoles (demo)` + `Play log (demo)`), the **Recently
      played (demo)** Home widget, and synced static demo fixtures via
      `tools/demo/sync-fixtures.mjs`.

## Demo data: real open and public-domain works

32. **Every demo plugin's data uses real open-source or public-domain
    works instead of made-up ones**: games, films, series, books, comics,
    manga, and any future type. User, 2026-11-24. This supersedes item
    31's "all made up", and the user is fine with real platform names as
    data. It replaces the invented titles in `demo-books` and
    `demo-manga-comics`.
    - **Metadata only, never the media files:** title, creator, year,
      licence, link to the source, and art only where its licence allows
      redistribution, credited in the plugin's docs page.
    - **Candidates, from memory, each licence verified on pickup:**
      - Films: the Blender open movies (Big Buck Bunny, Sintel, Tears of
        Steel, Elephants Dream, Spring, Sprite Fright; CC-BY);
        public-domain features (Nosferatu 1922, Night of the Living Dead
        1968, His Girl Friday).
      - Series: public-domain TV episodes (several early sitcom and
        western episodes lapsed; verify which). Or a CC-licensed web
        series.
      - Books: Project Gutenberg (Pride and Prejudice, Frankenstein,
        Alice's Adventures in Wonderland, Moby-Dick...).
      - Comics: Pepper&Carrot (CC-BY), Little Nemo in Slumberland (public
        domain), Golden Age comics from public-domain archives.
      - Manga: genuinely open manga is scarce; find CC-licensed works on
        pickup, or show the type with CC-licensed webcomics drawn in
        manga style.
      - Games: the open homebrew list in item 31.
      - Music, if a demo ever needs it: CC-licensed albums.
    - **Calendar entries:** real works have past release dates, but the
      calendar demo needs upcoming ones. Either upcoming events attached
      to the real titles (new editions, restorations, anniversaries),
      labelled as demo, or the dates the fixtures already shift relative to
      today. Pick one and say so in the plugin's docs. Don't present an
      invented date as a real release.
    - Keep one source of truth per demo plugin (a data file beside its
      code), used by the plugin and by the web app's demo-mode fixtures,
      so the two never drift.
    - **Done** (c1004aa7, [Demo books](../plugins/demo-books/docs/README.md) ·
      [Demo manga & comics](../plugins/demo-manga-comics/docs/README.md)):
      replaced invented demo titles with real, licence-verified public-domain
      and CC-licensed metadata in single-source catalogues
      (`plugins/demo-books/data/catalogue.json` and
      `plugins/demo-manga-comics/data/catalogue.json`), synced static
      `web/assets/demo/*.json` fixtures via `tools/demo/sync-fixtures.mjs`,
      labelled shifted calendar entries `(demo)`, and added full source/licence
      attribution tables to both plugins' docs.

## README and docs restructure (user's draft)

33. **Finish the README from the user's draft, and restructure `docs/`
    around who's reading.** User, 2026-11-24. Supersedes the README parts
    of item 24.
   **Done** (22c923c and 63135b8). [Contract reference](developing/plugins/reference.md)

## The registry as data, and a store view

34. **The official plugin list is a YAML registry index, not markdown;
    palantarr shows it as a browsable store.** User, 2026-11-24. This
    sharpens item 16.
   **Done** (20e7edd). [Registry](../plugins/registry/docs/README.md)

## Download sources

35. **Plugins that download from common sources, each used by the demo for
    a different kind of media.** User, 2026-11-24:
    - an open directory (Linux ISOs in the demo);
    - archive.org (a public-domain film);
    - LibriVox (the "podcast" demo; LibriVox is public-domain
      *audiobooks*, so either an audiobook demo, or podcasts from a
      CC-licensed RSS feed instead);
    - Project Gutenberg (books);
    - yt-dlp (a YouTube channel).
    - **This is new ground: palantarr has no downloading at all.** It needs
      its own contract pieces (item 22's contribution points), designed
      once and generically:
      - **`source`:** given an item (title, `external_ids`, media type),
        search the source and list what it offers (files or releases:
        name, size, format, quality, licence, link).
      - **`fetch`:** get one of them. Simple HTTP sources (all five here)
        fetch it themselves. Later, the "downloader" plugins (torrent,
        usenet clients) take over fetching from sources that only give a
        link, so source ≠ downloader, the same split the indexer/client
        world has.
      - **Where files land:** a downloads location (a volume or path the
        admin sets) and a hand-off to the media type's plugin to file it
        in its library. That's a contract between the fetcher and the
        library plugin. palantarr's core never touches the files.
      - **The queue:** progress, retry, cancel, history. A first-party
        `downloads` plugin (a view, a Home widget, settings), not core code.
      - Ties into requests (item 22): an approved request can search the
        sources and fetch automatically.
    - **Split by role (confirmed by the user, 2026-11-24, including the
      yt-dlp / http-download separation).** Open directories
      (`palantarr-http-directory`) are a listing only: they browse and search an
      HTTP index and return links, and `palantarr-http-download` does the fetching.
      "What exists" and "how to fetch it" are separate plugins
      whenever the fetching part is reusable by other sources.
      - **YouTube:** `youtube-integration` offers library, calendar,
        search and request (channels and their videos, upload dates as
        calendar entries). Channel RSS feeds need no API key; the Data
        API is optional, with a key (item 17). Separately,
        `yt-dlp-integration` offers **`download`, the first downloader**,
        for any URL yt-dlp supports (hundreds of sites), so a later
        PeerTube or Vimeo source reuses it.
      - **LibriVox, Gutenberg, archive.org, open directories:** the files
        are plain HTTP links. Each plugin could do everything (the contract
        allows any mix of capabilities). But then every plugin re-implements
        queueing, progress, resume and checksums. Better: **a second
        first-party downloader, `palantarr-http-download`** (native, no suffix), and
        each of these is a source only (library/search/calendar/request,
        returning links). One HTTP downloader serves all of them and every
        later source.
      - **Rule for official plugins:** sources never download; downloaders
        never know what media is. A third-party plugin may still bundle
        both if it wants.
      - **Matching a link to a downloader:** downloaders declare what they
        handle (URL schemes and host patterns, or a link kind: `http`,
        `yt-dlp`, later `magnet`, `nzb`), and source results carry the link
        plus a kind hint. If several match, an admin-ordered list decides.
        That's the third "ordered sources" list (after artwork and
        metadata, item 23), so extracting it into one shell component now
        counts as a pattern.
    - **Naming (item 26):** a generic open-directory/HTTP-index plugin is
      native (e.g. `palantarr-http-directory`); the rest name a service, so
      `archive-org-integration`, `librivox-integration`,
      `gutenberg-integration`, `yt-dlp-integration`. New media types come
      with them (audiobook, podcast, online video), each from its plugin.
    - **Do it properly with each service:**
      - Use the official APIs and feeds: archive.org's API; LibriVox's
        API/RSS; Gutenberg's catalog feeds and mirrors (its robots policy
        forbids crawling the website).
      - Respect rate limits; identify with a generic user agent.
      - yt-dlp runs in the plugin's own container, never the core.
    - **The demo can't download.** The GitHub Pages demo has no server:
      it shows each source's search results and listings from fixtures,
      with Fetch disabled ("Not in the demo"). A real local stack
      (`palantarr.sh up`) can fetch.
      - Keep demo fetches small. A Linux ISO is gigabytes: show the
        listing, and fetch something small (a checksum file, a small
        netinst image) in `verify`, if at all.
    - **The YouTube demo should use a CC-licensed channel**, e.g. the
      Blender Studio channel (CC-BY films), not a regular creator's channel
      (the user suggested Techmoan). A regular channel's videos are the
      creator's copyright, and a public demo that fetches and shows them
      redistributes them, against YouTube's terms. Using yt-dlp for a
      user's own personal library is their call; the demo is ours.
      Matches item 32: demo data is open or public domain.
    - Prerequisites: item 22 (contributions, per-plugin storage), item 17
      (settings: paths, API keys), item 19 (who may fetch: probably
      admins and users, not guests), plus a decision on the downloads
      volume in the chart and compose.
    - **Done** (`2c98d39`, `a928ef0`, `925b364`, `2420feb`, Wave 6):
      `palantarr-http-download` (`download.*` tag `"http"` + unified `queue`, atomic writes,
      dataset/report, Doctor check), `palantarr-http-directory` (Apache/nginx/Caddy autoindex
      source with JSON corpus), `librivox-integration` (official LibriVox JSON API
      audiobooks), `youtube-integration` (official YouTube channel Atom RSS feeds
      with `video` media type, calendar, `discover`, and JSON/XML corpus),
      `yt-dlp-integration` (`download.*` tag `"yt-dlp"` + unified `queue`, option-
      injection guards, dataset/report, and Doctor binary check),
      `archive-org-integration`, `gutenberg-integration`, and `metube-integration`
      all ship.

## Age restrictions

36. **Per-user age restrictions, set by an admin.** User, 2026-11-24.
    - **The core stays media-agnostic:**
      - Rating systems differ by media type and country (film and TV
        boards, game boards, publishers' age ranges), so the core never
        knows them.
      - Items gain two optional, generic fields in the contract
        (additive): `min_age` (whole years, the plugin's mapping of its
        own rating system) and `rating` (the label to show, e.g. the
        board's own code).
      - Each plugin maps its source's ratings to `min_age`, and documents
        the mapping.
    - **Per user, admin-controlled** (item 19). It's not a user setting
      the user can change:
      - **Maximum age:** none / a number.
      - **Unrated items:** allowed or hidden. Most items from some sources
        have no rating, so this matters. The default for restricted users
        is hidden.
      - **Media types:** admins can also hide whole media types from a
        user (e.g. a type that is all adult content).
      - Defaults per group (e.g. `guest` restricted), and individual
        overrides.
    - **Enforced on the server, in the merge**, never only in the UI:
      - Library, search, calendar, Home widgets and requests are filtered
        for the user before they're returned. That's where every
        plugin's data already passes, so one place covers them all.
      - Plugins that act for a user through the plugin-facing API
        (item 22) get the same filtered answers.
      - The user's limits are passed to plugins with each call for a user
        (beside the grant), so a plugin's own screens and storage respect
        them too. A plugin ignoring them is a bug the contract docs call
        out.
      - Requests: a restricted user can't request what they can't see.
      - Download sources (item 35): results filtered the same way.
    - **Admin UI:** the Users page (item 19) shows each user's limits. A
      restricted user sees no hint of what's hidden: counts are of what
      they can see.
    - **As a plugin (user's question, 2026-11-24; the proposed answer, to
      confirm): yes, `age-restriction`, a built-in first-party plugin, on a
      generic hook the core adds.**
      - **The core adds one generic thing: a `policy` contribution point
        in the merge.** Before any merged answer goes to a user (or to a
        plugin acting for one), the core passes it through every enabled
        policy for that user, and a policy may drop items. The core knows
        nothing of ages; it only runs policies.
      - **`age-restriction` is the first policy.** It owns:
        - the per-user and per-group limits (its per-plugin storage);
        - the admin UI (fills in the Users page and its own settings
          section, item 22 slots);
        - the rule: compare `min_age` and unrated against the user's
          limit.

        Hiding whole media types per user can live in it too, or be a
        second policy.
      - **It must fail closed.** This is a safety control: if an enabled
        policy can't answer, the merge returns nothing for that user, with
        the failure reported, and **never** the unfiltered results. Built
        in, it runs in-process (item 22), so it can't be "down"; the
        fail-closed rule covers third-party policies. Installing a policy
        is admin-only.
      - **Plugins' own screens:** a plugin that shows items should get
        them through the merged API, so policies apply. One that reads its
        own upstream directly for a user's screen has to ask the policy
        hook about those items (`POST /policy/check` on the plugin-facing
        API, for a user). The contract docs say so, and the official
        plugins follow it.
      - It also gives later policies a home without core changes (e.g. a
        per-user library scope).
    - **Tests:** a fake plugin with rated, unrated and adult-type items
      through a real server, as an adult user, a restricted user and a
      restricted user with unrated hidden. Then `verify` checks one
      restricted user on the stack.
    - Prerequisites: item 19's groups (some of it has landed), item 22's
      plugin-facing API (has landed in part).
   **Done** (5c0e020, [Age restriction](../plugins/age-restriction/docs/README.md),
   [Policies](developing/plugins/plugin-api-and-policies.md#policies)): the `policy` capability, applied to every merged view and
   failing closed; `min_age` and `age_rating` (not `rating`, which
   fields already use for a score); `POST /api/v1/policy/check` and
   `GET /api/v1/users` on the plugin port; the built-in `age-restriction`
   plugin, off by default, with its Age limits view; tests and `verify`.
   Left: 50 and 51.

50. **Requests checked against policies.** A request names an item
    (`ItemRef`) without its rating, so the server can't ask the policies
    about it, and a restricted user's request isn't checked (they can
    only request what they're shown). Needs the item's rating at request
    time from a source the user doesn't control: a contract call to look
    an item up by id, or the requests plugin keeping what search showed.
   **Done** (5ddf8c16, [Policies](developing/plugins/plugin-api-and-policies.md#policies)): the
   `lookup` capability (`GET /v1/items/{media_type}/{id}`, in the demo
   plugins) gives the server the item's rating; the server checks a
   request before it reaches its plugin, and the requests plugin asks
   (`POST /api/v1/plugins/{plugin}/requests/allowed`) before keeping one.
   An item its plugin can't look up counts as unrated; the integrations'
   `lookup` is part of 51.

51. **Ratings from the integrations.** Every item is unrated until its
    plugin maps its source's ratings to `min_age` (and documents the
    mapping on its page): Radarr's and Sonarr's certifications, Chaptarr's
    and Comicarr's age ranges where they have them, and `lookup` (50) so
    their requests are checked by rating. The official plugins'
    own screens that show items they didn't get through the merged views
    (fills, the requests lists) ask `policy_check` first.
   **Done** (acba41e, [Radarr](../plugins/radarr-integration/docs/README.md#age-ratings),
   [Sonarr](../plugins/sonarr-integration/docs/README.md#age-ratings)): Radarr and Sonarr
   map their certifications to `min_age` (tables on their pages, tested)
   and have `lookup`; Chaptarr and Comicarr have no ratings, so their items
   stay unrated, and need no lookup (unrated is what the server assumes
   without one). The demo books fills ask the policies before counting or
   listing. The requests lists are left: "mine" is what a user asked for
   when they could see it, "all" is the approvers'.

## Built in ≠ on by default

37. **Requests and age restriction don't ship enabled; users add them
    from the default list (the store, item 34) if they want them.** User,
    2026-11-24. Built-in plugins ship on or off by default (admin-toggled
    in Plugins); moving off-by-default plugins out of the server binary is
    tracked alongside item 16's plugin host.
    **Done** (09d433d; follow-up completed: moved `age-restriction`, `reports`,
    and `requests` out of `palantarr-server`'s binary into standalone container
    images and `wasm32-wasip2` artifacts listed in `registry/index.yaml`,
    leaving only the 4 always-on core built-ins `calendar`, `library`,
    `registry`, and `search` compiled into the server).
    [Requests](../plugins/palantarr-requests/docs/README.md) · [Managing plugins](administering/plugins.md)

## Settings → Server: show the connection

38. **The Server box in Settings shows whether the connection is
    healthy.** User, 2026-11-24 (screenshot of Settings → Server: the
    "The palantarr server this window talks to" field and Save, with no
    status).
   **Done** (0df1a4f).

## Split up Settings

39. **Settings is split by whose it is.** User, 2026-11-24.
   **Done** (0df1a4f).

## The Library root: everything, with the filter bar

40. **Library (the root, above the media types) shows the combined library
    with the same filter bar as a media type's page.** User, 2026-11-24.
    Today the root shows one card per media type ("Books: 4 in the
    library, from Demo books"), and the filter bar (filter text, owned or
    not, per-field filters, sort, direction, grouping, Covers/Table) is
    only on each type's page.
   **Done** (c19f9bb). [Library](../plugins/library/docs/README.md)

## The roles: catalogue, manager, source, downloader

41. **Done** (a8cb37f). **How a media type is managed end to end, and how the *arr apps get
    replaced: four plugin roles, connected only through the contract.**
    Discussed with the user, 2026-11-24 (from "how would game libraries
    work, with NES/SNES/GB?").
    - **The roles:**
      - **Catalogue** (integration): what exists. Search, metadata,
        release dates (calendar), `external_ids`. E.g. a games-database
        integration, a TV-database integration. Catalogues also serve
        metadata and artwork through the ordered-source lists (item 23).
      - **Manager** (native, one per media type, e.g. `games`, `tv`):
        what the user has and wants. Owned and wanted, monitoring, the
        rules for choosing a release (quality profiles, release-name
        parsing, season packs, platform and checksum matching), and
        importing finished downloads into the library. **The only role
        that knows the media.**
      - **Source** (item 35): where it can be found. Indexer integrations,
        homebrew archives, `palantarr-http-directory`, archive.org.
      - **Downloader** (item 35): how it's fetched. `palantarr-http-download`,
        `yt-dlp-integration`, later torrent and usenet clients.
    - **The flow:**
      1. Search the catalogue, then request.
      2. Approved (requests plugin, item 37), the manager marks it wanted.
      3. The manager asks the sources for releases, picks one by its rules,
         and hands it to a downloader (matched by link kind, item 35).
      4. The downloader reports completion, and the manager imports and
         files it.

      The calendar shows catalogue release dates for what the manager
      monitors.
    - **Contract pieces this needs (additive):**
      - a `catalogue` capability (search and lookup by id; may be the
        existing `search` plus id lookup);
      - manager-side wanted/monitored state (its own storage, item 22);
      - the source and downloader capabilities (item 35);
      - a completion hand-off from downloader to manager;
      - the requests plugin dispatching an approved request to the
        manager of its media type.
    - **A catalogue and a manager may be one plugin** for a simple media
      type; keeping them apart lets catalogues serve every type and the
      metadata and artwork lists.
    - **A free-text media type chosen at install is not a manager:** with
      no catalogue it can't search, request or want anything. It has a
      place only as a simple "show my files" plugin.
    - **Games, from the discussion:**
      - One `game` media type, with `platform` as a list field whose
        values come from the manager's settings (free text, each with an
        icon). Not one media type per platform: that multiplies types and
        breaks cross-platform search.
      - Needs **icons on list-field options** (contract) and **saved
        filters as sidebar children** (generic: any user pins a filtered
        library view under its type, e.g. Games › NES, Books › Unread).
      - The games manager scans folders (per-platform path and
        extensions) and identifies files by hash against the standard ROM
        checksum databases, which gives reliable `external_ids`.
      - palantarr ships no ROM sources; users add their own (homebrew
        archives, their own server via `palantarr-http-directory`).
      - Later: an in-browser emulator plugin as a Play item action (a web
        component, item 22).
    - **How native managers sit beside the *arr apps.** Each *arr is a
      catalogue, a manager, indexer search, a decision engine, a download
      hand-off and import, in one app.
      - First, wrap it in an integration plugin (as Radarr is now).
      - Then build palantarr's own pieces beside it: a TV-database
        catalogue integration, a native `tv` manager, indexer source
        integrations, downloader integrations.
      - The shared roles (sources, downloaders, the queue, requests,
        calendar) are written once and reused for films, TV, books and
        games; only the manager is per media type.
    - Order: item 35's sources and downloaders first (they're shared), the
      catalogue capability, then the first native manager. Games are a
      good first manager: no *arr to wrap, small files, an open demo
      (item 32). Then `tv` / `movie` managers, beside the wrapped
      *arrs.
    - **Progress (Wave 8, [Games](../plugins/palantarr-games/docs/README.md) ·
      [IGDB](../plugins/igdb-integration/docs/README.md)):** added additive `v1`
      `FieldOption` icons (`Field::options` in `crates/sdk`, passed through
      `/api/v1/library/page` and `/api/v1/media-types`), generic per-user
      **Pin filter** saved library filters rendered under their parent media
      type in the sidebar (`web/app.js`, `web/linear.css`), the brokered
      `catalogue.search` / `catalogue.lookup` contracts, the first native
      manager **`plugins/palantarr-games`** (configurable platforms with icons, folder
      scanning, pure-Rust IEEE CRC-32 & SHA-1 hashing, Logiqx/No-Intro/Redump
      XML `.dat` corpus parser, wanted/monitored store, `download.completed`
      import & `media.remove` recycle via `palantarr-file-ops`, optional
      `palantarr-nfo` hand-off, `queue`/`history`, dataset/report, and Doctor
      same-FS check), and the first dedicated catalogue **`plugins/igdb-integration`**
      (Twitch OAuth2 + IGDB API v4, `catalogue.search`/`lookup`, `discover`,
      `calendar`, `artwork` proxy, and store-backed metadata caching with stale
      fallback on upstream outage).
    - **Done** (a8cb37f, [Movies](../plugins/palantarr-movies/docs/README.md) ·
      [TV](../plugins/palantarr-tv/docs/README.md) ·
      [TMDB](../plugins/tmdb-integration/docs/README.md)): native `movies`
      and `tv` managers (release and episode/season-pack parsing against
      corpora, quality profiles, import, Radarr/Sonarr migration importers)
      and the `tmdb-integration` catalogue for both; built native and wasm,
      in CI, the image bake and the registry.

## Reports contributed by plugins

42. **Plugins that provide media types (or manage them) also contribute
    reports suited to them, which appear once the reports plugin is
    installed.** User, 2026-11-24.
    - **Mechanism (item 22 slots):** the reports plugin (item 11, off by
      default per item 37) declares a `reports.definition` slot. Other
      plugins fill it with report definitions. While the reports plugin
      isn't installed, those fills sit unused and nothing shows. Once it's
      installed, they appear in its list, labelled with the contributing
      plugin.
    - **Declarative, not code:** a definition is data the reports plugin
      runs over the merged library and the plugin's own capabilities:
      - filters, grouping and aggregates by field id (item 10);
      - a period (dashboard time range, item 27);
      - a chart type or table.

      It's the same field vocabulary as the library toolbar, so the core
      and the reports plugin stay media-agnostic. A plugin needing
      something the definition can't express provides the data through a
      capability the definition then reads (its own query endpoint),
      still with no UI code.
    - **Examples:**
      - a provider: "Library by year", "Highest rated not yet owned";
      - a manager (item 41): "Wanted vs owned", "Missing episodes by
        series", "Largest files", "Downloaded this month";
      - a source or downloader: "Downloads by source".
    - **Users can copy and edit them:** a plugin's report is read-only,
      and "Duplicate" makes the user's own editable copy (saved per user
      in the reports plugin's storage). A plugin update changes its own
      definitions, never the user's copies.
    - **Reports as widgets:** every report, contributed or user-made, can
      be pinned to Home (item 27).
    - **Age and media-type policies (item 36) apply** to report results
      like any merged answer.
    - Prerequisites: item 11 (reports plugin), item 22 (slots), item 10
      (field schema), item 27 for pinning.
   **Done** (`2c98d39`, `d68ff80`, [Contract reference](developing/plugins/reference.md)): plugins
   declare typed `datasets` (served at `GET /v1/datasets/{id}`) and canned
   `reports` in `Manifest`. The server merges and permission-filters them
   (`/api/v1/datasets`, `/api/v1/datasets/{plugin}/{id}`,
   `/api/v1/reports/templates`), and `plugins/reports` executes canned plugin
   reports (with flexible chart/row views and read-only "Save as yours…"
   cloning) and exposes every live dataset and its fields in the self-service
   Source picker, backfilled across the integration plugins. Pinning reports
   to Home rides on item 27.

## Plugins page: one table

44. **The Plugins page has one table, not a "Built in" on/off list above
    the plugin table.** **Superseded by 54** (one Plugins page, the store).
    User, 2026-11-24 (screenshot of the Plugins
    page). Today a separate "Built in" list holds the On badges and
    Turn off buttons, and the table below lists every plugin again.
    - **One table, every plugin, with on/off in its row:** a State column
      (On / Off, plus Not responding from item 18) and the action in the
      row (Turn on / Turn off, later Uninstall, Settings). The same for
      built-in and outside plugins, since item 37 makes enable/disable
      apply to every plugin. The Runs column (Built in / Own service,
      later In-process wasm) already says which is which. A filter on it
      replaces the separate list.
    - **Also wrong on the page now:**
      - "Off until turned on" shows beside Reports and Requests while they
        are **On**. The default and the current state read as one. Show the
        state; put the default in the row's details (or "default: off"
        muted).
      - The built-ins show empty Media types and Capabilities. They
        contribute views, widgets and slots, not capabilities. Make the
        column "Provides": capabilities plus contributions (views,
        widgets, policies...), so no plugin looks like it does nothing.
      - The subtitle "Everything palantarr knows about media comes from
        these" is no longer true (plugins are features too). Use something
        like "Everything palantarr does comes from plugins."
    - Later, the store (item 34) is the same table's "Available" filter,
      or a tab beside "Installed", not a third list.

## Search: one path

45. **One search, everywhere.** User, 2026-11-24 (screenshots: the
    sidebar, the Ctrl+K overlay for "the" and for "noresults", and the
    Search page at `#view?plugin=search&id=search&q=the`).
    - **Why the two disagree today:** the Ctrl+K overlay
      (`openPalette` in `web/app.js`) doesn't search at all. It filters,
      in the browser, the cached calendar entries for the next three
      months (hence two hits, both tagged "Published"), plus navigation
      items, by substring. The Search page asks the plugins' `search`
      capability through the server (four hits, with In library /
      Request). Two code paths over different data.
    - **One search path:** the overlay calls the same search the Search
      page uses: the search plugin's merged query (`/api/v1/search`,
      age policies applied, item 36), debounced as you type, showing the
      top results. Navigation and commands ("Settings", "Plugins", a
      view's name) stay in the overlay as a separate section, matched
      locally, because they're places, not search results. Calendar
      entries are only in results if a plugin's search returns them.
    - **"View all results" is always the last row**, whatever the result
      count, including none. Enter on it (or click) opens the Search page
      with the term: `#view?plugin=search&id=search&q=<term>`. With no
      matches it still shows, so a user can go to the full page (other
      media-type filters, sources later).
    - **No Search entry in the sidebar.** The search box at the top of the
      sidebar (Ctrl+K) is the entry point, and "View all results" reaches
      the page. The search plugin keeps its view (routable, linkable), it
      just doesn't contribute a sidebar entry. That needs a contract option
      for a view with no sidebar entry (`nav: false` or similar), not a
      shell special case.
    - **Test:** one test pins that the overlay and the page get identical
      results for a term (same endpoint, same order), so they can't drift
      again.
   **Done** (8b9dbc1, [Search](../plugins/search/docs/README.md)): the overlay asks `api.search`, the call the Search view
   makes, and keeps its order; places are matched apart; "View all
   results" is always last. Views gain `unlisted` and `search_results`, so
   the shell names no plugin. The agreement is structural (one call),
   checked in the demo; there's no browser test harness to pin it.

## No other projects named in the repo

46. **Remove every mention of the owner's earlier projects
    in general, from the repo.** User, 2026-11-24 (screenshot: the docs
    viewer's audit page of what was taken from an earlier project). Cite the technique, never the
    project.
    - **Where it is now:**
      - ~~the audit page under `docs/`~~ (removed during the docs restructure,
        and `docs/plugins/reports.md` cleaned up);
      - `CLAUDE.md` (principle 4 and storage convention);
      - code comments: `crates/doctor`, `crates/store`,
        `crates/server/src/settings.rs`, `plugins/reports` (engine, lib,
        UI), `web/app.js`, `web/lib/api.js`, `web/styles.css`,
        `web/linear.css`, `web/landing.css`, `web/index.html`, the demo
        reports UI;
      - `Cargo.toml`, `deny.toml`, `desktop/build.rs`,
        `.githooks/pre-push`, `.github/workflows/pages.yml`, the
        NetworkPolicy template, `CHANGELOG.md`.
    - **Rewrite, don't just delete:** where a comment explains *why*
      something is done a certain way ("docs are copied recursively; a flat
      copy loses subfolders"), keep the reason and drop the attribution.
      Where it only credits the origin ("from an earlier project"), delete it.
    - **The audit doc leaves the repo.** Its useful content (what was
      taken, what was left, what's waiting) moves out of the repo, into
      agent memory. The "reuse earlier projects first" working rule
      moves from CLAUDE.md to agent memory (done by the planner, 2026-11-24:
      `reuse-earlier-projects` memory note), so agents still check
      earlier projects without the repo naming them.
    - **Git history keeps old commit messages** that name it (e.g.
      ff6addb "storage, an earlier project's way"). Rewriting published history isn't
      worth it, and `main` is already pushed in part. Leave history; stop
      in new commits.
    - **Guard against it coming back:** a pre-push/CI check that fails on
      the names (a small deny list kept outside the repo, like the owner's
      guard pattern, or a CI secret), so it isn't left to memory alone.
      Confirm with the user where the list lives.

   **Done** (d722c91): no mention is left anywhere in the tree, CLAUDE.md
   included (the owner agreed), nor in CHANGELOG.md; comments that gave a
   reason keep it without the attribution. No guard: the owner decided a
   list of names isn't needed.
    - **Reopened** (general review, 2026-12-04): D1 in 188.

## Roadmap and backlog out of sync

47. **Keep one authoritative Roadmap and Backlog in `docs/`.** User,
    2026-11-24. Earlier there were two backlogs (a working notes file and a
    brief `docs/BACKLOG.md`) that drifted out of sync.
    - **Decision (user, 2026-11-24):** planning stays in `docs/` and ships
      with the code, including `PROJECT_STATUS.md` (no move to GitHub
      issues). `ROADMAP.md` holds user-facing outcomes (Now / Next / Later,
      Done with docs links, Non-goals) with no chores or bugs; `BACKLOG.md`
      holds engineering tasks. Resolved items in both are marked **Done**
      with their commit and a link to the resulting docs, never deleted.
    **Done** (70d8d2e8, f5dd79b4). [Roadmap](ROADMAP.md) · [Backlog](BACKLOG.md) · [Project status](PROJECT_STATUS.md)

## Plugin docs: one entry, plus installed plugins

48. **The docs index has one "Plugins" entry, not a flat list of every
    plugin's page; installed plugins appear as a collapsible submenu under
    it.** User, 2026-11-24. **The docs are user-facing guides:** write
    for someone running palantarr, not for its developers (item 33's
    split; developer material goes under `docs/developing/`).
    - **"Plugins" (the one page):** what a plugin is, in user terms
      (adding kinds of media and features); the official registry and
      the store (item 34); installing, turning on and off, settings; and
      registries you add.
    - **Submenu, one entry per installed plugin, appearing when it's
      installed:**
      - Each plugin ships its own user guide (markdown) and contributes it
        through a `docs` contribution point (item 22): pages the plugin
        serves, like its UI files.
      - The docs viewer lists them under Plugins, collapsible, named by
        the plugin, and only while the plugin is installed and on.
      - Built-in plugins work the same way.
      - The guides move out of `docs/plugins/` into each plugin's folder
        (e.g. `plugins/<name>/docs/`), so a plugin carries its docs when
        it moves to its own repo (principle 2).
    - **Plugins not installed:** their guide is linked from their store
      listing (item 34, from the registry index), not from the docs index.
    - **Rule out the flat list:** `docs/README.md`'s Plugins group shrinks
      to the one entry. The docs viewer builds the submenu from the merged
      contributions, never from a hand-kept list.
    - **Demo mode:** the fixtures carry the demo plugins' doc
      contributions.
    **Done** (acba41ed): added the `docs` contribution point (`Doc` in `palantarr-sdk`,
    `GET /v1/docs/{path}`, `/api/v1/plugins/{id}/docs/{path}`, merged into
    `/api/v1/contributions`), moved all 13 plugin guides from `docs/plugins/`
    into `plugins/<name>/docs/README.md`, shrank `docs/README.md` to one
    Plugins entry, added the collapsible installed-plugins submenu in the
    in-app docs viewer, updated `registry/index.yaml` and the demo fixtures.
    [Plugins](administering/plugins.md) · [Plugin documentation](developing/plugins/ui-and-contributions.md#plugin-documentation)
    - **Done** (447785d, [Plugin documentation](developing/plugins/ui-and-contributions.md#plugin-documentation)):
      every plugin ships a user guide and an admin guide, served by the
      SDK's `guides!`; CI fails a plugin without both.

## Docs: four sections by reader, a timeless Project section, scripted screenshots

49. **Review the whole of `docs/` and split it into Operating,
    Administering, Developing and Project, each in language for its
    reader; rework Overview; embed scripted screenshots.**
    User, 2026-11-24. Supersedes the `docs/using/` layout from item 33;
    item 47 (keeping `ROADMAP.md`, `BACKLOG.md`, and `PROJECT_STATUS.md` in
    `docs/`) and item 48 (per-plugin guides as a submenu) fit inside it.
    - **Done (restructure & correctness pass):** split `docs/` into
      `operating/` (`using.md`, `docker.md`, `kubernetes.md`,
      `troubleshooting.md`), `administering/` (`users-and-login.md`,
      `plugins.md`, `security.md`), `plugins/`, `developing/`, and Project
      (`PROJECT_STATUS.md`, `ROADMAP.md`, `BACKLOG.md`, `SCOPE.md`);
      reworked `docs/README.md` by reader; removed the earlier-project audit
      page; fixed broken integration Helm commands, contract gaps, and
      in-app viewer links. [Documentation](README.md)
    - **Done (scripted screenshots):** added the `playbk` playbook
      (`tools/screenshots/docs.playbook.yaml`), local demo server
      (`tools/screenshots/serve-demo.mjs`), and Windows runner
      (`tools/screenshots/run.ps1`) capturing 1920×1080 screens against
      `app.html?demo=1` via focus-free UI Automation (`invoke`) into
      `docs/assets/screenshots/` and `assets/screenshot.png`, embedded across
      [Using palantarr](operating/using.md), [Plugins](administering/plugins.md),
      [Troubleshooting](administering/troubleshooting.md), [Documentation](README.md),
      and the root README.
    **Done** (311ecffa, acba41ed). [Documentation](README.md) · [Using palantarr](operating/using.md)


## Observability: OpenTelemetry, and an LGTM stack locally

52. **Traces, logs and metrics through OpenTelemetry, everywhere, and a
    local LGTM stack (Loki, Grafana, Tempo, Mimir) to see them.** Owner,
    2026-11-24: "a deep sweep adding tracing, logging, metrics, of various
    verbosities all over the codebase, and any other obvious logging gaps".
    Replaces the one-line "Telemetry" entry under Other items.
    - **Where it stands:** `tracing` with an env filter, printed to stdout.
      There are only a few dozen `tracing::` calls across the server and
      plugins, and no spans across the server-to-plugin hop, no metrics and
      no export.
    - **One setup, in the SDK and the server:**
      - `tracing` stays the API. `tracing-opentelemetry`,
        `opentelemetry-otlp` and the logs bridge
        (`opentelemetry-appender-tracing`) export traces, logs and metrics
        over OTLP.
      - Configured by the standard variables (`OTEL_EXPORTER_OTLP_ENDPOINT`,
        `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`). Unset, nothing is
        exported and stdout is as today.
      - `PALANTARR_LOG_FORMAT=json` gives structured stdout for log
        collectors that read container logs.
      - The SDK's plugin runtime sets it up, so every Rust plugin gets it
        with no code. Built-in plugins share the server's pipeline, with
        their own `plugin` attribute.
    - **Traces across the hops:**
      - W3C `traceparent` propagated on every server → plugin call (the
        fan-out, fills, settings fetches) and every plugin → server call
        (the host API, grants).
      - The web app starts a trace per API call (`web/lib/api.js` sends
        `traceparent`), so one user action is one trace: browser → web pod
        → server → each plugin → its upstream.
      - Client errors (`/api/v1/client-error`) carry the trace id.
      - Contract docs say third-party plugins should propagate `traceparent`
        (optional, additive).
    - **Spans:**
      - one per HTTP request (route template, not raw path);
      - one per plugin call in a fan-out (plugin id, capability, outcome,
        timeout);
      - store queries;
      - Doctor checks;
      - registry heartbeats and expiry;
      - policy evaluation;
      - settings resolution (the source only: env, stored or default,
        never the value).
    - **Metrics** (low-cardinality labels only, never user ids or emails):
      - HTTP rate, errors and duration per route;
      - per plugin and capability: calls, failures, timeouts and latency;
      - live plugins and heartbeat age;
      - store query duration and database size;
      - Doctor check state per check;
      - requests by status;
      - policy denials;
      - built-ins on and off.
    - **Log levels, as a convention written down** (Developing docs):
      - `error`: something failed and a user or admin sees it;
      - `warn`: degraded but working (a plugin failing in a fan-out, a quiet
        plugin, a fallback such as the bundled registry);
      - `info`: lifecycle and admin actions (start, registration, settings
        stored, built-ins toggled, approvals);
      - `debug`: per-request decisions (which plugins were asked, policy
        outcomes, cache hits);
      - `trace`: payload shapes and sizes, redacted.

      `RUST_LOG` per target (`palantarr_server=debug,palantarr_plugin_palantarr_requests=trace`).
    - **The sweep for gaps:**
      - Every error path logs once, with context, where it's handled (not at
        every layer).
      - Silent `unwrap_or_default` and `.ok()` on fallible I/O get a `warn`.
      - Plugin registration, refusal (token, version), expiry and
        re-registration.
      - Settings source changes.
      - The web pod's nginx access log in JSON, with the trace id.
      - Startup prints the effective config: no secrets, which settings came
        from env, which from the store.
    - **An audit trail, separate from debugging logs:** admin actions
      (users' groups, built-ins on/off, plugin settings stored, policy
      limits, approvals and declines, registries changed) on an `audit`
      target, with who, what and when, at `info`, always on. Possibly also
      kept in the store, for an admin "Activity" view later.
    - **Never logged** (principle 6), with a test that pins it:
      - secrets, tokens, plugin keys, grants, cookies;
      - `Authorization` and `X-Auth-Request-*` header values;
      - stored-setting values of kind `secret`.

      A redaction layer on the subscriber catches field names (`token`,
      `secret`, `key`, `password`, `authorization`). Emails are personal
      data: at `debug` and below only, or hashed.
    - **The local LGTM stack:**
      - `grafana/otel-lgtm` (one container: an OTel collector, Loki, Tempo,
        Mimir or Prometheus, and Grafana), pinned.
      - Deployed by `palantarr.sh up` as its own small manifest or chart in
        the `palantarr` namespace, with Grafana at
        `grafana.palantarr.localhost` through the same ingress forward.
      - The chart's `observability.otlpEndpoint` value sets the OTEL
        variables on the server and, through the plugin chart, on every
        plugin. The minikube values point it at the LGTM service.
      - Compose: an `observability` profile with the same image.
      - Grafana provisioned from files in the repo:
        - data sources;
        - dashboards: server overview, plugins and fan-out, store, Doctor,
          requests;
        - a "logs for this trace" link.
      - `verify` asserts that a calendar call produces a trace in Tempo
        spanning server and plugin, that metrics for it exist, and that its
        logs reach Loki.
      - Real deployments point `observability.otlpEndpoint` at their own
        collector; the chart ships no LGTM of its own.
    - **The Doctor:** a check that the OTLP exporter is reaching its
      endpoint, when one is configured (warning, not critical).
    - **Docs:**
      - Administering gets a Monitoring page: what's exported, the variables,
        and pointing at a collector.
      - Developing gets the logging and tracing conventions above, and how
        to open the local Grafana.
    - Order: the setup and propagation first (they're useful alone), then
      the local LGTM stack and `verify`, then the sweep, crate by crate,
      then dashboards, then audit.
    - **Done** (`d68ff80`, [Monitoring & observability](administering/monitoring.md) ·
      [The dev loop](developing/palantarr/dev-loop.md#observability-logging--local-grafana)):
      added shared `palantarr_sdk::telemetry` (OTLP/HTTP traces, metrics, and
      logs via `OTEL_EXPORTER_OTLP_ENDPOINT` / `OTEL_SERVICE_NAME` /
      `OTEL_RESOURCE_ATTRIBUTES`, `PALANTARR_LOG_FORMAT=json`, always-on
      `audit` target, secret redaction across text/JSON stdout, OTel spans,
      and OTel logs, and W3C `traceparent` extraction/injection) wired into
      `palantarr-server` and all native Rust plugins via `runtime::serve`;
      added server HTTP/fan-out/policy/registry/store/Doctor spans and
      low-cardinality metrics (`crates/server/src/telemetry.rs`), startup
      effective non-secret config log, `observability` Doctor check, browser
      `traceparent` + `trace_id` client-error forwarding (`web/lib/api.js`,
      `web/app.js`), JSON nginx access logs (`web/nginx.conf.template`),
      Helm `observability.*` values, Compose `observability` profile +
      `deploy/observability/lgtm.yaml` with provisioned Grafana dashboard,
      `palantarr.sh` LGTM deployment & verify checks, and unit + integration
      tests (`crates/sdk/src/telemetry.rs`, `crates/server/tests/observability.rs`).

## Notifications

53. **Notifications**: event/notification support (`notify` capability,
    dispatch `all`, e.g. Apprise, webhook, email, Discord via plugins) with
    per-user notification preferences in the core, notifying approvers of
    waiting requests and users/followers when requested media arrives (over
    item 60's event stream), plus periodic **digests** summarizing newly
    available items.
    - **Done:** shipped the standalone `palantarr-plugin-notifications` plugin
      (`plugins/notifications/`, compiling to both native HTTP and
      `wasm32-wasip2`, listed in `registry/index.yaml`, wired into
      `docker-bake.hcl` and CI) subscribing to `request.*`, `media.*`,
      `download.failed`, `job.failed`, and `follow.*` events over item 60's
      event stream and offering the brokered `notify` capability (`dispatch:
      all`); supports 7 outbound channels (`webhook`, `discord`, `slack`,
      `ntfy`, `gotify`, `telegram`, `apprise`) via testable `SettingKind::List`
      entries with sealed secrets and error/log redaction, per-user preferences
      and UTC quiet hours (`settings.section` UI `ui/preferences.js` stored in
      user storage), a 15-minute `digest` scheduled job that batches queued
      notifications, an admin view (`ui/notifications.js`) with recent delivery
      log, live test alert, and manual digest flush, plus a `channels` Doctor
      check; covered by unit and mock-HTTP tests in
      `plugins/notifications/src/`.

## Plugins: one page, the store

54. **The Plugin store becomes the one Plugins page; the old Plugins page
    goes.** Owner, 2026-11-24, from a screenshot of today's Plugins page
    (a "Built in" on/off list above a plugin table) beside the separate
    Plugin store. **Supersedes 44.** The owner turned down tabs ("why
    would it need to be tabs?"). The design:
    - **One sidebar entry, "Plugins",** opening what is now the store. The
      old Plugins page is removed.
    - **What the old page has that the store lacks moves onto the store's
      cards:**
      - on/off for installed plugins (built-ins today);
      - where it runs (built in / own service, later in-process);
      - last heard, and Not responding (18);
      - its media types and what it provides (capabilities and
        contributions);
      - a link to its settings (17), checks and guide (48).
    - **Order:** installed and running plugins first, then everything not
      installed.
    - **A "State" filter:** not installed, running, update available.
      Proposed fourth: installed but not running (turned off, or not
      responding). It sits beside today's kind, status and media type
      filters and the search.
    - **Buttons, icon only (each with an `aria-label` and a tooltip):**
      - every installed entry, including those with an update: **Uninstall**,
        a red button with a bin icon, behind a confirmation (it can delete
        the plugin's data);
      - every entry with an update: **Update**, a green button with an
        up-arrow icon.

      What they do depends on how the plugin was installed (16):
      - built in: turn off, optionally deleting its data;
      - in-process (wasm): unload and delete the file;
      - the Kubernetes installer: `helm uninstall` / `upgrade`;
      - manual: show the commands to run.
    - **"Update available"** means the installed version (from its
      manifest) is older than the newest `versions` entry in the registry,
      compared by semver in the registry plugin.
    - **An "installed" registry kept by palantarr itself:**
      - Installing a plugin records its listing in a local index: the
        metadata, the installed version, the registry it came from, and
        the artifact digest.
      - It's kept in palantarr's data volume (or the registry plugin's
        storage, 22), in the same YAML index format.
      - It's merged with every configured registry when the store lists,
        first, so installed plugins are always listed even when a registry
        can't be read or there's no network.
      - Plugins that register without having been installed from the store
        (a manual `helm install`, compose, a built-in) are added to it on
        first registration, from their manifest, so they're tracked too.
        Uninstalling removes the entry.
    - **The Plugins page stays available when the registry plugin is off.**
      Either the page becomes core (shell) with the registry plugin
      supplying the not-installed listings, or the registry plugin can't be
      turned off. Decide when building; don't leave admins with no way to
      manage plugins.
    - **Sidebar:** an update count on the Plugins entry.
    - Tests:
      - the merged listing order;
      - state filters;
      - the installed index surviving an unreadable registry;
      - `verify` updating and uninstalling a demo plugin through the page's
        API.

   **Started** (45dd913, [The Plugins page](administering/plugins.md#the-plugins-page)):
   the store is the one Plugins page (a view declaring `plugins_page`;
   without one, the app's own table, one row per plugin, so plugins can
   always be managed); installed plugins first by state, with what they
   provide, last heard, settings (`host.showPlugin`) and a built-in's
   on/off; a State filter (running, installed but not running, not
   installed); a plugin running here that no registry lists gets a card
   from its manifest. Tested: the order and states, and an admin (not a
   user) switching a built-in through the page. **Left:** update available
   (semver) with the Update and Uninstall buttons, the installed index kept
   on disk, the sidebar's update count, and `verify` through the page.
   **Then** (4eb54ba): update available (by number), the Update
   (up-arrow) and Uninstall (bin) icon buttons, showing the commands until
   16's installers exist, Forget, and the installed record in the plugin's
   own storage, merged into the listings so installed plugins stay listed
   when stopped or with no registry readable; the "Update available"
   filter. Tested: the comparison, updates, and the record surviving an
   unreadable registry.
   **Done** (acba41ed, [The Plugins page](administering/plugins.md#the-plugins-page) ·
   [Registry](../plugins/registry/docs/README.md)): added the `plugins.badge`
   shell slot (`FillKind::Stat`), the registry plugin's `updates` fill, the
   sidebar update-count pill beside **Plugins**, demo fixtures, tests, and
   `palantarr.sh verify` checks through the Plugins page API (actual one-click
   install/update/uninstall actions remain under item 16).

## Deployment modes: in-process and distributed

55. **Document the two ways to run plugins, make in-process the simple
    default for one machine, and benchmark both.** Owner, 2026-11-24.
    - **The two modes** (this needs 16's plugin host for third-party
      plugins; built-ins are already in-process):
      - **In-process:** plugins run inside the server: built-ins compiled
        in, others as WebAssembly through the plugin host
        (`palantarr-server-wasm`). One container or pod.
      - **Distributed:** every plugin is its own container or pod, talking
        to the server over HTTP, in any language.

      The docs say when to choose which:
      - in-process for a single machine, Docker Compose, the desktop app,
        or small setups;
      - distributed for clusters, isolating plugins from each other,
        scaling them separately, or plugins that can't be built to wasm.
    - **Docs:**
      - A centralized **"Deployment modes"** page in `Operating` (covering
        **In-process mode** and **Distributed mode** side by side: what runs
        where, declarative vs. UI plugin management, the plugin chart per
        plugin, the plugin token and port, NetworkPolicies, plugins in other
        namespaces, upgrading plugins separately, and when to choose each).
      - Every guide that starts palantarr in a container (Docker, Compose,
        Kubernetes/Helm) mentions and links this centralized page up front,
        making clear that **Docker Compose (in-process) is the recommended
        default for most users** on one machine while **Helm defaults to
        distributed** (with one value to switch).
    - **Defaults and the switch (confirmed 2026-11-24):**
      - **Docker / Compose defaults to in-process** (`palantarr-server-wasm`,
        single service, declarative `PALANTARR_PLUGINS` in `.env` or UI
        installs), with a `distributed` profile adding separate plugin
        containers.
      - **Helm defaults to distributed** (lean `palantarr-server`, separate
        plugin pods, NetworkPolicies), with a global (`global.pluginMode:
        in-process | distributed`) that sets `PALANTARR_PLUGIN_HOST=true`,
        picks `palantarr-server-wasm`, and reconciles declared `.wasm`
        plugins in the server instead of separate `palantarr-plugin`
        releases.
      - On the server: one environment variable (`PALANTARR_PLUGIN_HOST=true`),
        plus the `-wasm` image (16: a lean image asked to host plugins refuses
        to start and names the image to use).
      - The minikube stack can run either; `verify` covers both.
    - **Benchmarks of resource use, in-process vs distributed:**
      - A script in the repo runs the same plugin set both ways on the
        local stack. It measures:
        - memory and CPU at idle;
        - memory and CPU under a fixed load (calendar, library pages,
          search, with a load tool such as `oha` or k6, run in a container);
        - cold start to every plugin registered;
        - image sizes on disk;
        - container or pod count.
      - Results go in a generated page (Operating → Deployment modes →
        Benchmarks), stamped with the commit, date and machine class,
        regenerated per release, never hand-edited. Benchmarks are numbers
        that age, so they must say when and where they were measured.
      - Optionally a CI job that fails on a large regression.
    - Prerequisites: 16 (the plugin host and `palantarr-server-wasm`), 15
      (images), 37's follow-up (off-by-default plugins as registry
      artifacts, so they can be loaded in-process).
    - **Done** (acba41ed, [Deployment modes](administering/deployment-modes.md) ·
      [Docker Compose](administering/docker.md) ·
      [Kubernetes](administering/kubernetes.md) ·
      [Benchmarks](../tools/benchmarks/README.md)): added centralized
      `docs/administering/deployment-modes.md` linked from Docker Compose,
      Kubernetes and `docs/README.md`; defaulted Docker Compose (`compose.yaml`
      + `.env.example`) to in-process mode (`palantarr-server-wasm`,
      `PALANTARR_PLUGIN_HOST=true`, `PALANTARR_PLUGINS`) with container profiles;
      defaulted Helm (`deploy/helm/palantarr`) to `global.pluginMode: distributed`
      with `in-process` switching to `palantarr-server-wasm` + `server.plugins`;
      added `server-wasm` to `docker-bake.hcl` and CI; and added the reproducible
      in-process vs. distributed benchmark script in `tools/benchmarks/modes.ps1`.

## WebAssembly builds & runtime plumbing for integration plugins

56. **Compile official integration plugins to `wasm32-wasip2` and wire
    settings, secrets, host API, and dynamic outbound hosts.** Follow-up to 16
    and 55. Currently only `demo-books` and `demo-manga-comics` ship `.wasm`
    artifacts, so in-process Docker Compose users still need container profiles
    for integrations.
    - Build and publish OCI `.wasm` artifacts for `radarr-integration`,
      `sonarr-integration`, `chaptarr-integration`, and `comicarr-integration`
      in CI and `registry/index.yaml`.
    - Pass resolved plugin settings/secrets and plugin-facing host API access
      into hosted `.wasm` instances (currently `palantarr_sdk::wasm` handles
      stateless HTTP routes only).
    - Provide a `wasi:http/outgoing-handler` HTTP client layer for integrations
      compiling to `wasm32-wasip2`, and allow dynamic `allowed_hosts` derived
      from admin-configured upstream URLs (since a user's Radarr/Sonarr host is
      not known at compile time).
    - Publish generated per-release benchmark results from
      `tools/benchmarks/modes.ps1` (item 55) and add an optional CI regression
      check.
    - **Done** (8e1b58e5, [Deployment modes](administering/deployment-modes.md)): added
      cross-target `palantarr_sdk::http::Client` (backed by `reqwest` on native
      and `wstd::http::Client` on `wasm32-wasip2`), plumbed `caller()`,
      `settings()`, and `host()` into `palantarr_sdk::wasm` via internal host
      bridge headers over `wasi:http/outgoing-handler`, dynamically merged
      admin-configured upstream URL hosts into each Wasm plugin's
      `allowed_hosts` on load and settings update, ported `radarr-integration`,
      `sonarr-integration`, `chaptarr-integration`, and `comicarr-integration`
      (plus `age-restriction`, `reports`, `requests`, `demo-books`, and
      `demo-manga-comics`) to dual-target `wasm32-wasip2` components, and added
      GHCR OCI `.wasm` publishing via `oras` in CI and `registry/index.yaml`.
      (Per-release benchmark generation rides with item 20's release workflow.)

## Multi-instance plugins, duplicate-ID guard & multi-upstream wrappers

57. **Support running multiple instances of a plugin or multiple upstreams per
    wrapper safely.**
    - **Duplicate-ID refusal:** if a plugin registers with an `id` already live
      at another URL, refuse it with a clear error instead of silently
      overwriting the existing plugin.
    - **Instance ID (`PALANTARR_PLUGIN_ID`):** allow one plugin image to run as
      several instances (e.g. a 4K Radarr beside a standard Radarr).
    - **Settings lists & multi-upstream wrappers:** support list-of-entries
      settings (with masked secrets and a per-entry test action) so one wrapper
      deployment can connect to multiple upstreams and expose each as a variant
      (e.g. `movie`/`4k`) without multiplying pods.
    - **Done** (`2c98d39`, [Security](administering/security.md)):
      `Registry::register` refuses duplicate live plugin IDs at a different URL
      (`409 Conflict`); `palantarr_sdk::runtime::Config` honors
      `PALANTARR_PLUGIN_ID` & `PALANTARR_PLUGIN_NAME` (`InstancePlugin` rewrites
      manifest id/name, slot prefixes, and dataset report references, with first-class
      `pluginId`/`pluginName` values in `deploy/helm/palantarr-plugin`); added
      `SettingKind::List` (`fields`, `testable`), sealed/masked list secrets with
      `__keep_index` preservation, `POST /api/v1/plugins/{plugin}/settings/{id}/test`
      (and `POST /v1/settings/test/{id}` on native + Wasm runtimes), UI list-settings
      editor with per-entry **Test** button, and multi-upstream `instances` +
      `variant` support in `radarr-integration`.

## Items with cross-plugin IDs, parts, variants & aliases

58. **Additive `v1` item and request model extensions.**
    - **Provider-qualified `external_ids`:** opaque cross-plugin identifiers
      (`tmdb:603`, etc.) so items from different plugins representing the same
      work merge into one (enabling media-server availability and side-by-side
      wrapper + native migration).
    - **Parts:** a tree of plugin-defined depth (seasons/episodes,
      volumes/issues), with requests able to target specific parts or future
      seasons only.
    - **Variants:** named variants declared by a media type (`4k`, `ebook`,
      `audiobook`, language), selectable by name on a request.
    - **Aliases:** optional alternate and localised titles on items, searched
      and displayed in the user's language.
    - **Richer request statuses:** additive `partially_available`,
      `downloading` (with progress), and `failed`.
    - **Done** (`2c98d39`): added additive `v1` fields in `crates/sdk` (`external_ids` on
      `Item` & `CalendarEntry`, `TitleAlias`/`aliases`, `Variant`/`variants` on
      `MediaType`/`Item`/`ItemRef`, hierarchical `ItemPart`/`parts` on
      `Item`/`ItemRef`, `ItemSource`/`sources`, `RequestStatus::Downloading` /
      `PartiallyAvailable` / `Failed`, and `ItemStatus::progress` / `message`);
      implemented cross-plugin `external_ids` merging (`merge_by_external_ids`
      across `library`, `library/page`, and `library/summary`), alias search
      and merged plugin facets in `library_page.rs`, variant merging in
      `media_types`, and full `ItemRef`/progress/status support in
      `plugins/palantarr-requests` (backend + UI variant selector & progress badges);
      populated `external_ids`, `aliases`, `variants`, and `parts` across
      Radarr, Sonarr (`PartiallyAvailable` + season parts), Jellyfin, Plex,
      Comicarr, Lidarr, Seerr, Archive.org, Gutenberg, and demo plugins;
      surfaced backdrops, aliases, variants, external IDs, multi-source links,
      and parts trees in the web item inspector; covered by SDK unit tests and
      `crates/server/tests/artwork_and_merging.rs`.

## Requests, following, reports, removals & content limits

59. **Requests and content controls for many users, across every media
    type.**
    - **Granular permissions & delegation:** permissions per media type,
      variant, and action; per-media-type auto-approve; requesting on someone
      else's behalf.
    - **Quotas:** request limits per period, per media type and variant, with
      parts weighted as their plugin declares.
    - **Routing rules:** when multiple plugins can take a request, choose by
      variant, user, group, or item fields (genre, language).
    - **Following:** any user can follow an item (not only whoever requested
      it) and receive availability and new-episode events.
    - **Problem reports:** users report broken or wrong files against an item
      or part, tracked in palantarr and forwarded to plugins that accept them.
    - **Removal requests:** request deletion of an item (own request or any
      item, by permission), approved like any request and executed by its
      plugin.
    - **Background request refresh:** bring open requests up to date in the
      background for every user, not only when someone opens Requests.
    - **General content limits:** extend policy plugins beyond age (item 36) to
      hide whole media types per user and filter over arbitrary plugin-supplied
      fields (e.g. streaming service, genre).
    - **Done:** extended the `v1` SDK & server contract with
      `PolicyItem.fields` (forwarded from library/search/lookup items into
      `POST /v1/policy`) and `X-Palantarr-User-Group` (`Caller::group` across
      native HTTP and `wasm32-wasip2` runtimes, updating
      `docs/developing/plugins/reference.md`); upgraded `plugins/palantarr-requests`
      (`src/lib.rs`, `ui/requests.js`) with per-media-type/variant auto-approve
      and group-gated permissions, rolling-window quotas with plugin-declared
      part weights, approver delegation (`on_behalf_of` recording `owner` +
      `requested_by`), routing rules (by variant, user, group, or item fields),
      item following with `request.updated`/`request.available`/`follow.available`
      event emission, problem reports forwarded via the brokered
      `problem.report` capability, removal requests approved and executed via
      `media.remove`, and a background `refresh` scheduled job; extended
      `plugins/age-restriction` (`src/lib.rs`, `ui/limits.js`) with allow/deny
      `FieldRule` matching over arbitrary `PolicyItem.fields` alongside age and
      hidden media types; covered by `crates/server/tests/requests.rs` and
      `crates/server/tests/policy.rs`.

## Plugin event stream, SSE live updates, subscriptions & scheduled jobs

60. **Replace polling with a shared plugin event stream and add cluster-safe
    scheduled jobs.**
    - **Events & SSE:** plugins emit change events (`added`, `available`,
      `failed`, etc.; wrappers relay upstream webhooks); the core updates
      requests, notifies followers/requesters (item 53), and pushes live
      updates to the browser over SSE.
    - **Plugin subscriptions:** plugins subscribe to event kinds (e.g. own
      downloads completing, anything imported), delivered through the broker
      with retries.
    - **Scheduled jobs:** plugins declare interval or cron jobs; the core runs
      each once across the cluster and records run history beside the Doctor.
    - **Done:** added additive `v1` SDK types and trait hooks
      (`EmitEvent`, `PluginEvent`, `Manifest::subscriptions`,
      `ScheduledJob`, `JobOutcome`, `JobRunView`, `ScheduledJobView`,
      `JobsOverview`, zero-dependency 5-field UTC `cron` parser/matcher,
      `Plugin::on_event` / `POST /v1/events`, `Plugin::run_job` /
      `POST /v1/jobs/{id}`, and `Host::emit_event` across both native HTTP
      and `wasm32-wasip2` runtimes); added `EventBus` (`POST /api/v1/events`
      on plugin port with cache invalidation and bounded-retry subscriber
      delivery excluding the emitter; `GET /api/v1/events` SSE stream on UI
      port with `Last-Event-ID` replay, `X-Accel-Buffering: no`, and nginx
      unbuffered proxy location); added cluster-safe SQLite lease scheduling
      (`0012_broker_and_jobs.sql`, `crates/store/src/jobs.rs`,
      `crates/server/src/jobs.rs`) with `GET /api/v1/jobs` and admin manual
      trigger `POST /api/v1/jobs/{plugin}/{id}/run`; wired browser SSE
      (`subscribeEvents` dispatching `palantarr:event`) and Scheduled Jobs +
      Recent Job Runs beside the Doctor in `web/app.js`; covered by
      `crates/server/tests/broker_and_events.rs`. (Per-plugin webhook relays
      and notification dispatch build on this stream in items 53 and 59.)

## Generic capability broker & inter-plugin grants

61. **Open capability broker for plugin-to-plugin calls.**
    - Manifests declare capabilities a plugin `offers` and `needs` (for a media
      type or globally). The server brokers calls with fan-out timeouts and
      failure reporting across three dispatch modes: `merge` (combine answers),
      `one` (first by priority or tag), and `all` (broadcast). Payloads pass
      through unread with shapes defined in the SDK.
    - **Inter-plugin grants:** admin policy controlling whether each plugin's
      declared `needs` require explicit approval or are trusted automatically.
    - **Done:** added additive `v1` SDK types and hooks
      (`OfferedCapability`, `NeededCapability`, `DispatchMode`,
      `BrokerRequest`, `BrokerAnswer`, `BrokerResponse`,
      `InterPluginGrantPolicy`, `PluginGrantView`, `BrokerGrantsView`,
      `Plugin::handle_capability` / `POST /v1/capabilities/{capability}`,
      and `Host::call_capability` across both native HTTP and
      `wasm32-wasip2` runtimes); persisted explicit admin grant overrides in
      `0012_broker_and_jobs.sql` (`crates/store/src/broker_grants.rs`) and
      server policy (`inter_plugin_grant_policy`, lockable via
      `PALANTARR_INTER_PLUGIN_GRANTS`); implemented `crates/server/src/broker.rs`
      (`POST /api/v1/broker/call` on plugin port with `merge`/`one`/`all`,
      priority + tag + media-type routing, self-exclusion, failure reporting,
      optional user-grant forwarding, and OTel spans/metrics; admin
      `GET /api/v1/broker/grants`, `PUT /api/v1/broker/policy`, and
      `PUT /api/v1/broker/grants/{consumer}/{capability}` with audit logging);
      surfaced **Inter-plugin capabilities** policy & approvals in Settings
      and manifest declarations in the Plugin inspector; covered by
      `crates/server/tests/broker_and_events.rs`.

## Activity, History, Discovery & Retention

62. **Cross-plugin operational and browsing views.**
    - **Activity (`queue` capability):** one unified Activity view across every
      plugin showing active downloads, progress, and source plugin.
    - **History (`history` capability):** one unified History view of grabbed,
      imported, failed, and deleted items across every tool.
    - **Discovery (`discover` capability):** plugins expose named lists
      (trending, popular, upcoming, recommended), rendered as Home widgets and
      a Discover page.
    - **Retention:** rules to clean up watched, old, or space-heavy media,
      executed by media plugins using watched state from media-server plugins.
    - **Done:** shipped the standalone `palantarr-plugin-activity` plugin
      (`plugins/activity/`, native HTTP + `wasm32-wasip2`, listed in
      `registry/index.yaml`, wired into `docker-bake.hcl` and CI) providing
      unified **Activity** (`queue` + `download.remove` with live SSE refresh),
      **History** (`history` timeline with event-type and source filters),
      **Discover** (`discover` lists with `external_ids` deduplication +
      configurable `discover-list` and `active-downloads` Home widgets), and
      **Retention** (admin CRUD rules defaulting to `dry_run: true`, live
      preview against `media.watched`, and daily `03:00 UTC` `retention` job
      calling `media.remove` only when `dry_run == false`); implemented the
      corresponding brokered capability providers across `qbittorrent` (`queue`),
      `sabnzbd` (`queue`, `history`), `radarr` / `sonarr` / `lidarr` (`queue`,
      `history`, `media.remove`, `problem.report`), `chaptarr` (`queue`,
      `history`, `media.remove`), `seerr` (`discover`), and `jellyfin` /
      `plex` / `audiobookshelf` / `komga` (`discover`, `media.watched`) with
      unit and mock-HTTP tests.

## Shared plumbing plugins: indexers, download clients & shared media storage

63. **Shared acquisition and storage plumbing reused across every media type.**
    Extends item 35 (`palantarr-http-download`, `yt-dlp-integration`).
    - **Indexers (`indexer` capability):** query by text, categories, provider
      IDs, and free parameters; Prowlarr wrapper first, then native
      Newznab/Torznab.
    - **Download clients (`download` capability, dispatch `one` by tag or
      protocol):** qBittorrent and SABnzbd wrappers first, with unified
      **download health** done once for every media type (stalled detection,
      failure reason so owners blocklist and re-search, client cleanup when an
      item is deleted).
    - **Shared media storage:** a Helm/Compose convention mounting one media
      volume at the same path across download clients and media plugins so
      hardlinks and atomic moves work, a Doctor check confirming same-filesystem
      visibility, and a shared file-ops helper crate (move, hardlink, recycle,
      unpack, template rename).
    - **Done** (`a928ef0`, `925b364`, `2420feb`, Wave 7, [Shared media storage](administering/storage.md) ·
      [Sidecar metadata](../plugins/palantarr-nfo/docs/README.md)):
      `prowlarr-integration` and native `newznab-integration` offer brokered
      `indexer.search` (`tags: ["torrent", "usenet"]`); `qbittorrent-integration`,
      `sabnzbd-integration`, `palantarr-http-download`, and `yt-dlp-integration` offer
      brokered `download.{submit,queue,remove}` plus 60-second `download-health`
      monitoring (`download.completed`, `download.failed`, `download.stalled`);
      `crates/file-ops` (`palantarr-file-ops`), `compose.media.yaml`, Helm
      `mediaStorage`, and Doctor's `SameFilesystemCheck` (`crates/doctor`)
      provide shared media storage and hardlink diagnostics; and Wave 7 shipped
      `plugins/palantarr-nfo` offering brokered `metadata.write_sidecar`
      (`.nfo` XML) and `artwork.save_sidecar` (`poster.*`/`fanart.*`/`logo.*`/
      `thumb.*`) plus opt-in `media.added`/`media.available` event writes over
      `palantarr-file-ops`.

## More wrappers, shared `*arr` client, OPDS & `*arr`-to-native migration

64. **Done** (8fb892d). **Broaden wrapper coverage and smooth the path to native managers.**
    Extends item 41.
    - **Wrapper plugins:** Lidarr, Readarr API (Readarr and forks), Mylar3,
      Kapowarr, Questarr, Youtarr; media servers (Jellyfin, Plex, Kavita,
      Audiobookshelf) for availability, watched state, watch/read links, and
      artwork (item 23).
    - **Shared `*arr` client crate:** reusable library crate for `*arr` APIs
      and webhooks (depended on by wrapper plugins, never by `crates/server`).
    - **Metadata resilience:** plugins own and cache their metadata sources so
      an upstream metadata outage does not take the app down.
    - **Importing from a wrapped tool:** import its library, profiles and
      monitoring into a native manager, both running side by side (merged by
      `external_ids`, item 58); native managers for games, audiobooks/light
      novels, movies, and series.
    - **OPDS server plugin:** serve book and comic plugins' libraries directly
      to e-readers over OPDS.
    - **Progress:** wrapper plugins ship for `lidarr`, `jellyfin`, `plex`,
      `audiobookshelf`, `komga`, `kavita`, `suwayomi`, `grimmory`, `bazarr`,
      `seerr`, `navidrome`, `romm`, and `paperless` (with `kavita-integration`
      added in Wave 7 covering JWT auth, `book`/`comic`/`manga`, `discover`,
      `media.watched`, `artwork`, and Item 65 `assets`); the shared
      `palantarr-arr-client` crate (`crates/arr-client/`) is used across all six
      `*arr` integration plugins (`radarr`, `sonarr`, `lidarr`, `bazarr`,
      `prowlarr`, `chaptarr`); `plugins/palantarr-opds` ships an OPDS 1.2 Atom XML
      catalog server with OpenSearch and pagination; and Wave 8's
      `plugins/igdb-integration` ships store-backed TTL metadata caching with
      stale-entry fallback on upstream outages. The `*arr`-to-native
      migration shipped with item 41 (Radarr and Sonarr importers).
    - **Done** (adf2b2e, [Readarr](../plugins/readarr-integration/docs/README.md)):
      `readarr-integration`, one format an instance (`mediaType`, several
      instances by `PALANTARR_PLUGIN_ID`); library rows joined to their
      authors; requests look the work up (`work:<id>`) and add it with one
      edition monitored and the author unmonitored, as Readarr's add
      requires.
    - **Done** (5f14ad7, [Mylar3](../plugins/mylar3-integration/docs/README.md)):
      `mylar3-integration` on Mylar3's own API (enveloped and bare
      answers alike); series with their issues as parts, availability from
      the issues on hand, the calendar from issues' store dates, ComicVine
      search, adds, history and removal.
    - **Done** (8fb892d, [Kapowarr](../plugins/kapowarr-integration/docs/README.md)):
      `kapowarr-integration`: volumes with counts from the library list, a
      volume's issues through lookup, covers streamed with the key kept
      server-side, adds into a root folder, queue, history and removal.
      Mylar3's series now carry their ComicVine id, so the comics plugins
      merge.

## Client media downloads (web & desktop)

65. **Permission-gated downloading of owned media and all related assets from
    the web app and desktop client.** Owner, 2026-11-25.
    - **Complete media bundle:** downloading an item includes its primary
      file(s) plus all related sidecar assets supplied by its plugin (e.g.
      subtitles, artwork/covers, metadata/NFO files, or selected parts once
      item 58 lands) — streamed as a bundle (e.g. streaming `.zip` without
      buffering large files in RAM) or individual files, with resumable/range
      support for large downloads.
    - **Permission & policy gated:** controlled by a dedicated
      `download_media` permission (configurable per group, off for guests;
      extendable to per-media-type permissions under item 59). Active policies
      (item 36) are enforced server-side before streaming so restricted users
      cannot download hidden items.
    - **Media-agnostic contract (additive `v1`):** plugins opt in via a
      download/assets capability that lists an item's files (role such as
      primary, subtitle, artwork, metadata; filename, size, content type) and
      streams them through the server (with short-lived user grants) so the
      core never knows media formats or mounts user media directly. Works with
      file-backed native managers (item 41 / shared storage, item 63) and
      media-server integrations (Jellyfin, Plex, Kavita, Audiobookshelf, item
      64).
    - **UI:** exposed as an item action (`item.action`) only when the user has
      `download_media` and the item's plugin supports asset downloads.
    - **Done** (2420feb0, Wave 5, [Contract reference](developing/plugins/reference.md)):
      added additive `v1` `Capability::Assets` (`MediaAsset`, `AssetRole`,
      `AssetsResponse`, `AssetBytes`, native `/v1/assets/{media_type}/{item_id}`
      + `/v1/asset/{asset_id}` with `Range` passthrough and WASI `wasm.rs`
      support); added `Permission::DownloadMedia` (`download_media`, granted to
      `admin` and `user`, denied to `guest`); implemented
      `crates/server/src/downloads.rs` (`/api/v1/downloads/{plugin}/{media_type}/{item_id}/{assets,file/{asset_id},bundle}`)
      enforcing permission, fail-closed policy checks, custom-frontend scope,
      audit logging, sanitized `Content-Disposition` + `Range`/`206` streaming,
      and pure-Rust streaming STORE-mode `.zip` bundling; implemented asset
      providers in `jellyfin-integration`, `plex-integration`,
      `audiobookshelf-integration`, and `komga-integration`; wired the web &
      desktop item inspector **Download** panel (`web/app.js`, `web/lib/api.js`);
      covered by `crates/server/tests/downloads.rs` and per-plugin tests.

## Admin visibility of all users' requests

66. **Admins/approvers see all users' requests (with requester name); regular
    users see only their own.** Owner, 2026-11-25.
    - **Requests page (`plugins/palantarr-requests/ui/requests.js`):** currently `GET all`
      already returns every user's requests for approvers, but the UI filters it
      to `status === 'waiting'` only, hiding everyone else's approved,
      requested, available, and declined requests. Show all users' requests for
      admins/approvers (displaying `owner_name || owner` on each row), while
      regular users continue to see only their own requests.
    - **Home widget (`latest` fill in `plugins/palantarr-requests/src/lib.rs`):** for
      admins/approvers (`approve_requests`), show the latest requests across all
      users with the requester's name beside the status (e.g. `Latest requests`);
      for regular users, keep showing only their own requests (`Your latest
      requests`).
    - **Done** (`d68ff80`, [Requests](../plugins/palantarr-requests/docs/README.md)): updated
      `plugins/palantarr-requests/ui/requests.js` (and demo UI copy) so approvers see both
      the actionable **Waiting for approval** queue and **All requests** across
      every user and status with requester names (while keeping withdraw controls
      on their own requests); updated the `latest` Home fill in
      `plugins/palantarr-requests/src/lib.rs` to show all users' latest requests with
      requester names for approvers and only the caller's own requests for
      regular users; verified with unit tests and
      `crates/server/tests/requests.rs`.

## Whitelabeling (instance name & logo)

67. **Admin-controlled instance name and logo, falling back to `palantarr` and
    the palantarr logo, applied everywhere.** Owner, 2026-11-25.
    - **Admin settings & env override:** admins can set a custom instance name
      and upload/configure a custom logo (PNG/WebP/SVG, sanitised or rendered as
      `<img>` so no script executes) from an admin Branding section in Settings,
      with optional deployment overrides (`PALANTARR_APP_NAME`,
      `PALANTARR_APP_LOGO`) following env → stored → default (`palantarr` +
      built-in palantarr logo). Clearing either restores the default.
    - **Applied everywhere:** sidebar header and logo mark, browser `<title>`
      and favicon, desktop window title, Connect / error / empty-state copy,
      About dialog, notification/digest templates (item 53), and exposed on the
      plugin host API so plugin views can reference the instance name cleanly.
    - **Logo animation (items 12–14):** the admin Branding section also holds
      the instance-wide `logo_animation` setting (`always | hover | click |
      off`), shown and active **only when using the default palantarr logo**
      (hidden/disabled whenever a custom logo is configured).
    - **Fast boot delivery:** served via a lightweight instance-info endpoint
      (e.g. `GET /api/v1/branding` or `/api/v1/version`) so the shell swaps
      title, favicon, and logo immediately on load without flicker.
    - **Done:** added `BrandingView`, `BrandingUpdate`, and `LogoAnimation`
      (`always | hover | click | off`) in `crates/sdk`, persisted instance
      branding in `instance_settings` via `crates/server/src/branding.rs`
      (`GET /api/v1/branding`, `GET /api/v1/branding/logo` with cache headers
      and validated PNG/WebP/SVG rendered only as `<img>`, admin-only
      `PUT /api/v1/branding` with audit logging, and `PALANTARR_APP_NAME` /
      `PALANTARR_APP_LOGO` env overrides with lock flags); wired fast-boot
      branding swap across sidebar, `<title>`, favicon, Connect/About/error
      copy, `host.branding` (`web/lib/host.js`), Admin Branding settings
      (suppressing `logo_animation` whenever a custom logo is active), and
      Tauri window title sync (`desktop/src/main.rs`); covered by
      `crates/server/tests/branding.rs`.

## Custom frontends (portals) with plugin-provided premade defaults

68. **Dedicated, stripped-down frontends built on one generic mechanism — no
    custom one-off screen logic for single-purpose portals; plugins supply
    premade defaults.** Owner, 2026-11-25.
    - **Rule:** never build bespoke portal/kiosk logic per feature (e.g. a
      special hardcoded "requests-only mode" in the shell or a separate
      standalone requests screen). Every single-purpose or audience-scoped
      entry point uses the same **Custom frontends** system.
    - **What a custom frontend defines (stored in palantarr, admin-managed):**
      - **Route / host binding:** served on its own path (e.g. `/f/<slug>`) or
        hostname/Ingress (e.g. `requests.example.com`).
      - **Minimal shell chrome:** hides the full palantarr navigation (no
        Library/Calendar/Doctor/Plugins/Admin chrome) and renders only the
        frontend's configured views, widgets, or grid layout (reusing item 27's
        grid/views/fills machinery) plus branding and the user menu.
      - **Audience & lock-in:** allowed groups (or public access once item 25's
        public route lands), and an optional per-group lock so members of a
        group (e.g. `requesters`) land directly in that frontend and cannot
        browse the rest of the app.
      - **Server-enforced scope:** API access through a custom frontend is
        bounded by the frontend's declared capabilities/views in addition to
        the user's group permissions and active policies (item 36) — never
        hidden in CSS alone.
      - **Branding & theme overrides:** inherits the instance's whitelabel name
        and logo (item 67) and theme (item 29) by default, with optional
        per-frontend overrides.
    - **Premade defaults from plugins (additive `v1` manifest contribution):**
      plugins can declare premade frontend definitions (name, description,
      default slug, views/layout, required capabilities, default chrome
      options) that admins can enable in one click, customize, or clone —
      without the core knowing anything about what the portal is for:
      - `requests` ships a premade **"Requests"** frontend where users can
        search/discover, request media, and track their own requests — and do
        nothing else.
      - `dashboard` (item 25) ships a premade **"Dashboard"** frontend for
        Homepage/Homer-style service link pages.
      - Admins can also compose their own custom frontends from any installed
        plugins' views and widgets.
    - **Done:** added additive `v1` SDK types (`Manifest::frontends`,
      `PremadeFrontend`, `FrontendViewRef`, `FrontendWidgetRef`,
      `CustomFrontend`, `CustomFrontendUpdate`, `FrontendBrandingOverride`,
      `FrontendBootstrap`, `GroupFrontendLock`, `FRONTEND_HEADER`, updating
      `docs/developing/plugins/reference.md`); implemented
      `crates/server/src/frontends.rs` with persisted custom frontends &
      per-group lock-in (`instance_settings`), Admin CRUD + one-click premade
      enable/clone (`GET/POST/PUT/DELETE /api/v1/frontends`,
      `POST /api/v1/frontends/premade/{plugin}/{id}`,
      `PUT /api/v1/frontends/locks` with audit logging), runtime bootstrap
      (`GET /api/v1/frontends/{slug}/bootstrap`), `locked_frontend` on
      `GET /api/v1/me`, and server-enforced scope middleware refusing
      out-of-scope UI/plugin calls with `403`; added minimal-chrome `/f/<slug>`
      / `#f/<slug>` portal renderer, automatic locked-group redirect, and Admin
      **Custom frontends** builder in `web/`; declared the first premade
      **"Requests"** portal in `plugins/palantarr-requests/src/lib.rs`; covered by
      `crates/server/tests/frontends.rs`.

## Optional LLM plugin (multi-provider & in-browser)

69. **Optional LLM plugin supporting multiple backend connections and
    in-browser inference, exposing an `llm` capability for assisted tasks and
    natural-language media discovery.** Owner, 2026-11-26.
    - **Architecture (core stays zero-AI):** shipped as an optional plugin (not
      in core), exposing an `llm` capability through the capability broker
      (item 61) for structured JSON completions, text generation, and optional
      embeddings/reranking.
    - **Multiple connections & routing (rides on item 57 list settings):**
      - **Server-side connections:** any OpenAI-compatible endpoint (Ollama,
        llama.cpp, vLLM, LM Studio, OpenRouter, OpenAI, Anthropic, Gemini) with
        sealed API keys and per-entry connection tests. Required for unattended
        background tasks (import-time renaming, digests, scheduled triage).
      - **In-browser connections:** optional local browser inference (WebGPU /
        WebLLM or browser built-in AI APIs) for interactive UI tasks with zero
        server GPU cost (requires signed in-app plugin trust under items 20/22b
        or an explicit host bridge, since untrusted plugin iframes block
        network/model fetches).
      - **Task-based routing & fallback:** map task types (fast/cheap local
        model for filename parsing; stronger model for recommendations/search)
        with ordered fallbacks and rate/token budgets.
    - **Use cases:**
      - **File-renaming fallback, pattern spotting & verification (items 41,
        63):** deterministic parsers run first; the LLM only handles ambiguous
        filenames (fansubs, multi-part books, irregular packs), verifies batch
        consistency to flag mis-matched seasons/volumes before moving files, or
        infers rename templates from existing library layout. Strictly
        structured JSON + confidence threshold + dry-run review (never blindly
        deletes or overwrites).
      - **Natural-language & "tip of my tongue" search:** translate fuzzy
        queries (*"what movie has …"*, *"cozy sci-fi under 300 pages"*) into
        candidate titles/IDs, then resolve them through palantarr's real search
        and library plugins (showing `in_library` and Request actions).
      - **Personalized recommendations:** *"recommend me a movie"* grounded in
        the calling user's library, ratings, genres, and watch/read history
        (item 64) without exposing other users' data.
      - **Natural-language report builder:** turn plain-English questions into
        valid declarative `PluginReport` specs that users can preview and save.
      - **Metadata/duplicate triage, notification digests (item 53), and
        plain-English Doctor failure summaries** (with secrets strictly
        redacted).
    - **Plugin-contributed suggested prompts (additive `v1` contract):**
      keeping the core and LLM plugin media-agnostic, any plugin can declare
      suggested starter prompts in its manifest (e.g. `prompts` or an
      `llm.prompt` contribution: `id`, `label`, `prompt` template/starter text,
      optional `media_type` / item-context scope, and `needs` permission). For
      example, a book plugin contributes *"Suggest me a novel with …"*, a film
      plugin contributes *"What film has …"*, and a music plugin contributes
      *"Build a listening queue like …"*. When the LLM plugin is not installed
      those declarations sit unused (same pattern as plugin-contributed reports
      in item 42); when it is installed, its UI merges live plugins' prompts
      filtered by the user's permissions.
    - **Permissions & safety:** gated by a `use_llm` permission (per group) and
      per-task admin toggles; every media item returned passes through active
      policies (item 36, e.g. age limits); untrusted filenames/metadata are
      isolated against prompt injection; secrets never leave the server.

   **Started** (c9c550e, [Assistant](../plugins/llm/docs/README.md)): the
   optional `llm` plugin (native and `.wasm`), with server-side connections
   (OpenAI-compatible and Anthropic, a list setting with per-entry Test,
   sealed keys), task routing with ordered fallback, the `llm` capability
   offered through the broker, and **Ask** (natural-language search resolved
   through the merged search, so results are real and policy-filtered).
   Manifests gain `prompts`; the host gains `me()`. Access is a groups
   setting checked against the caller's group, not a core `use_llm`
   permission, so the core keeps no AI concept. Tested: request shapes,
   keys and fallback against fake model servers, and Ask end to end through
   a real server. **Then** (eaa625f): recommendations grounded in the
   library as the user sees it (fenced as data, owned titles left out,
   ideas resolved through search) and a `tasks` setting turning tasks on or
   off; tested through a real server. **And** (5dd0542): the report
   builder, in the reports plugin (it needs `llm` through the broker, drafts
   a spec from a description for the user to preview and save, and hides
   the box with no assistant); tested through a real server. **And**
   (a33604e): digests opened by a summary, in the notifications plugin
   (off by default; events fenced as data; a failure leaves the digest as
   it was); tested. **And** (e725f20): Doctor summaries (a `doctor.panel`
   shell slot and `host.doctor()`, generic; the assistant's panel explains
   failing checks, redacted of secrets, on request); tested through a real
   server. **And** (f0d956b): budgets (a daily token cap per
   connection, counted from the provider's usage, failing closed to the next
   connection; a daily question cap per user); tested through a real
   server. **And** (437c0ab, [TV](../plugins/palantarr-tv/docs/README.md)): the
   renaming fallback: files the TV parser can't place are asked of the
   assistant (fenced, the `rename` task), and only a confident answer about a
   file it was asked about becomes a proposal. Nothing moves until an admin
   accepts it, and every answer is recorded so no file is asked about twice.
   Tested through a real server. **And** (c62e1e0,
   [Security](administering/security.md)): the gate, decided by the user
   2026-11-28 (signed plugins' screens may reach the origins they declare):
   `Manifest::connect`, passed to the app only for signed or built-in
   plugins, becomes a framed screen's `connect-src`; an unsigned plugin's
   frame keeps no network; the plugin's page shows it. In-app screens were
   already the app's own. **And** (44c0856,
   [Assistant](../plugins/llm/docs/README.md#on-the-device)): the model in
   the browser: where it has one (the Prompt API), Ask runs the server's own
   prompt on it and sends back only the suggested titles, grounded by the
   plugins' search; the answer is untrusted input, capped like a
   connection's. **And** (24383b8,
   [Assistant](../plugins/llm/docs/README.md#on-the-device)): a downloaded
   model for browsers without one: `deviceModel` (off by default) names a
   WebLLM model, run on WebGPU; the runtime is vendored, served with the
   screen and loaded only when used (the host API's `module(path)`, in the
   app only). Not through the gate's declared origins: the weights redirect
   to a regional CDN, and a framed screen has no storage to keep them in, so
   it's offered only in the app.
   **Done** (c9c550e4, [Assistant](../plugins/llm/docs/README.md)): every
   bullet; WebLLM's place is 204's GX3.

## Review findings (2026-11-28)

From an independent review; each checked against the code.

70. **A plugin's signature is read, not proven.** `crates/server/src/signing.rs`
    checks the certificate's issuer and identity extensions and the
    signature under its key, but never chains the certificate to Sigstore's
    Fulcio root, checks a Rekor entry or signed timestamp, or that the
    signature fell in the certificate's validity: a self-signed certificate
    with the right extensions passes (the module's own test mints one). It
    gates both installs that require a signature (Wasm and Kubernetes) and
    screens running in the app rather than framed.
    - **Decision:** verify against Sigstore's trusted root with a maintained
      verifier, not by hand: the chain to Fulcio, the inclusion proof or
      timestamp, the time within the certificate. A forged certificate (the
      test's) is the first failing test.
    - **Done** (6872845, [Security](administering/security.md)): with
      `sigstore-verify` (sigstore/sigstore-rust); a classic `.sig` layer is
      verified as the v0.1 bundle it amounts to, as cosign does. The trusted
      root comes through TUF, refreshed daily, the built-in one as fallback.
      Real signatures (cosign's own images) and tampered copies are a corpus
      (`crates/server/tests/signatures`); self-signed certificates are
      refused.

71. **The library cache is per plugin, not per user.** `MediaCache::library`
    (`crates/server/src/media.rs`) keys by plugin and fetches with
    whichever user missed first; plugins are told the caller, so a plugin
    whose library differs by user would have one user's served to all. None
    does today (no `library()` reads the caller), so it's latent.
    - **Decision:** key it by plugin and user; policies already run per user
      after it.
    - **Done** (8aa8365): libraries and request statuses are keyed by
      plugin and user, each user's fetch coalesced on its own; storing one
      drops expired entries, since there are now one per user.

72. **Every cache hit copies the whole library.** `cached_library` clones the
    `Vec<Item>` out of its `Arc`, so the `Arc` saves nothing.
    - **Decision:** hand out the `Arc`, and copy only what a page returns.
    - **Done** (ebf473b): `MediaCache::library` returns the shared
      `Arc<Vec<Item>>`; policies, the merge by external IDs, facets and
      sorting work on borrowed items (`Cow`), owning only merged ones; a
      page copies its rows, the summary nothing, `/library` what it returns.

## Review findings (2026-11-30)

From a second independent review (at `3a7fe48`); each checked against the
code.

73. **Auto-grab can take another title's release.** Movies'
    `select_best_release` scores quality, codec and seeders but never checks
    the release is the film (`matches_movie_record` is used on import only):
    a search for "Dune 2021" can grab "Dune Part Two". TV's `rank_releases`
    never reads `WantedTarget::series_title`. Games submits the first result
    that has a URL.
    - **Decision:** a release must match the wanted title (and year or
      season, where known) before it's scored; failing cases from real
      indexer results first. The movie parser's corpus (about ten
      hand-written cases) grows from real feeds with it.
    - **Done** (750d701, [Movies](../plugins/palantarr-movies/docs/README.md)):
      titles compare through a shared crate (`crates/titles`: punctuation,
      case, accents and `&` aside). Movies matches by ID, else title and
      year; TV by title, its year where a release splits it off; Games reads
      scene and No-Intro names. Each plugin has a grab corpus
      (`tests/grab_corpus.json`) of real titles' tricky pairs. Left: cases
      from real indexer feeds, and the movie parser's corpus.

74. **The Compose install is open by default.** `compose.yaml` publishes the
    UI on every interface with no login, where the `default` user is an
    admin (`users.rs`) who can install Wasm plugins; the plugin token falls
    back to the known `local-dev-only`, and the observability profile
    publishes OTLP's 4318.
    - **Decision:** publish on 127.0.0.1 by default; no known token
      fallback; with auth off, refuse requests that didn't come from
      loopback unless the deployment says otherwise.
    - **Done** (96caef6, [Docker](administering/docker.md)): the UI,
      Grafana and OTLP publish on `127.0.0.1`; `PALANTARR_BIND` is the
      deployment saying otherwise (behind Compose's NAT the server never
      sees the visitor's address, so the binding is the check). With no
      `PALANTARR_PLUGIN_TOKEN`, the server makes one on first boot in
      `PALANTARR_PLUGIN_TOKEN_FILE`, a volume its container plugins mount
      read-only; the SDK reads it at each registration.

75. **Indexer and download payloads are guessed, not typed.** Movies, TV and
    Games read `results` or `items`, and `download_url`, `magnet` or `url`,
    from `indexer.search` answers; a mismatch drops releases silently.
    Principle 10 puts these shapes in the SDK.
    - **Decision:** typed `indexer.search` and `download.*` payloads in
      `crates/sdk`, additive to v1; the plugins use them.
    - **Done** (41fa29e, [Contract](developing/plugins/contract.md)):
      `IndexerSearchRequest`, `IndexerSearchResponse` (of `Release`s) and
      `DownloadSubmitRequest` in the SDK; Newznab and Prowlarr answer with
      them, qBittorrent, SABnzbd, HTTP download and yt-dlp take them, and
      Movies, TV and Games send and read them. The guesses hid two bugs: a
      magnet-only release was dropped (`magnet_url` read as `magnet`), and
      the release name never reached the client (`title` read as `name`).
      Nothing offered `download.add`; Movies and TV no longer ask for it.

76. **A failed indexer search is reported as nothing found.**
    `search_and_grab_movie` returns `Ok(false)` when the search itself fails
    (TV `continue`s), so the user never learns why nothing was grabbed.
    - **Decision:** record the failure in the item's history, shown in
      Activity.
    - **Done** (750d701, [Movies](../plugins/palantarr-movies/docs/README.md)):
      a failed search, an indexer that failed when none found it, or a
      hand-off no download client took is a `failed` history entry naming
      the indexer or client, once until something else happens to the item.
      TV also returns its seasons' failures in the grab summary; Games in the
      request's answer.

77. **Builds that aren't green everywhere.** On an `autocrlf` checkout the
    calendar's `its_module_carries_event_calendar_its_styles_and_the_view`
    sees `\r\n` (only `plugins/calendar/vendor/**` is `-text`);
    `plugin_host` and `kubernetes_prometheus` fail under a full parallel run
    and pass alone.
    - **Decision:** the module source is `eol=lf`; the two flaky tests get
      their own resources or run serially.
    - **Done** (61f0d25): neither was flaky. Every plugin's `ui/` is
      `eol=lf`. `desktop` turns on `palantarr-server/plugin-host`, so a
      workspace run ran the host tests against components only CI builds
      (and not all of them): they now build the six they load, once per run.
      The Kubernetes end-to-end test asked a seconds-old Prometheus for
      minute-step ranges; it now polls the plugin until its rates are live.

78. **PROJECT_STATUS claims more than it shows.** "Validated" mostly means
    unit tests exist, not use against real upstreams.
    - **Decision:** a maturity per plugin: prototype, tested against its
      upstream, in use.
    - **Done** (f0a68c7, [Project status](PROJECT_STATUS.md#plugin-maturity)):
      from what's been run against each plugin: an end-to-end test against
      its real upstream, `verify` for those with none, else prototype. *In
      use* only on the word of someone who runs it. "Validated" is now
      "Tests", and says the unit tests are mocked.

(Library paging between server and plugins is already under Other items.)

## Review findings (2026-12-01)

From an independent review at `f0a68c7`. Marked *(checked)* where the
reviewer checked the source; the rest are to confirm first. Each security
fix starts with a failing test.

79. **Re-registering hands over a plugin's key.** `registry.rs:256-258`
    returns the existing key to anyone registering the same id at the same
    URL with the shared plugin token: its secrets, storage and broker
    identity. *(checked)*
    - **Decision:** register never returns an existing key; a live id is
      taken over only with its key.
    - **Done** (b102496, [Security](administering/security.md#plugins)):
      `Registration.key` (additive); without it a live id at its own URL
      is refused with `403`. The SDK, built-ins and the wasm host present
      theirs. An expired id still goes to the next registration with the
      token, as security.md's known limitation says.

80. **With login off, any website acts as any user.** Permissive CORS
    (`main.rs:166-170`) plus user headers trusted without
    `PALANTARR_REQUIRE_AUTH` (`auth.rs:155-161`, `desktop/src/embedded.rs:182`).
    The docs say everyone is `default`. *(checked)*
    - **Decision:** without login, user headers are ignored; no CORS for
      Compose, only the Tauri origins for desktop.
    - **Done** (2b70075, [Security](administering/security.md#the-browser)):
      the `User` extractor is `default` without login, whatever the
      headers; `api::cors()` allows only `tauri://localhost` and
      `http://tauri.localhost`, on the server without login and on desktop.

81. **A framed plugin can escape its frame.** Each is checked:
    - `..` segments pass `segments()` (`web/lib/api.js:348`), so a frame's
      `call` reaches `/api/v1/users` or settings import;
    - the Home html widget's blocklist sanitizer lets `java&#9;script:` by
      (`web/lib/home.js:317-352`);
    - plugin SVGs are served on the app's origin with no CSP
      (`plugin_ui.rs:25-39`, the public route too).
    - **Decision:** reject empty, `.` and `..` segments in the browser and
      the server; an allowlist sanitizer with schemes checked by `URL`;
      SVG as an attachment under `default-src 'none'`, as artwork does.
    - **Done** (b102496, [Security](administering/security.md#plugins)):
      `web/lib/paths.js` and `web/lib/sanitize.js`, held by
      `node --test web/tests/*.test.mjs` (now in CI); the server already
      refused dot segments. Every proxied plugin file carries
      `default-src 'none'; …; sandbox`, and SVG goes out as an attachment.

82. **A plugin acting for a user has all their permissions.** An admin's
    grant reaches `host_install`, `forget_plugin`, `set_builtin` and the
    user list on the plugin port (`auth.rs:130-153`, `api.rs:237-252`). And
    `request_status_from` invents a `plugin:<id>` admin (`media.rs:860-868`,
    *checked*).
    - **Decision:** no admin routes on the plugin port; a plugin calling for
      itself has no user, never a made-up one.
    - **Done** (b102496, [Security](administering/security.md#plugins)):
      the routes stay (the plugin store, age restriction and requests use
      them) and a plugin's permissions are scoped instead: the everyday
      ones, and an admin's only when declared in `Manifest::acts_with`
      and approved (`acts-with.<permission>`, listed with the inter-plugin
      grants; built-ins approved). `request_status_from` without a grant
      calls the target as the server, with no user.
      Reads stay the user's: a dataset, report, view or fill gated by a
      permission is listed by the user's own group (`User::may_read`), since
      the plugin shows it to them; only acting is scoped.

83. **Signature checks can be skipped.** `:dev` tags and localhost skip
    even `Strict` (`signing.rs:104-111`, *checked*); `http(s)://` sources
    are never verified; the OCI ref is resolved twice and the fetched digest
    never compared (`plugin_host.rs:1189-1250`); `Auto` installs after a
    failed check (`:437-447`). Hosted wasm may reach loopback through
    `allowed_hosts` (`:894-915`).
    - **Decision:** `Strict` has no exceptions; verify what's fetched, by
      digest; a failed check never installs; `allowed_hosts` refuses `*`,
      loopback and private ranges.
    - **Done** (a85e254, [Security](administering/security.md#signing--supply-chain-verification)):
      `SignaturePolicy::check` (Verify, Skip or Refuse) for the wasm host
      and the Kubernetes installer; `pinned()` and `matches_digest()` for
      the fetch. Private ranges stay allowed: hosted integrations reach
      upstreams an admin configured on their LAN. Loopback needs an exact
      `host:port` (the bridge, or an admin's URL); a manifest's `*` and
      loopback rules are dropped.

84. **Turning login on publishes known secrets.** `compose.auth.yaml` has a
    fixed cookie and client secret, Dex's `admin@example.com` /
    `password`, and binds `0.0.0.0` (lines 42, 72-75;
    `deploy/docker/auth/dex.yaml:30-39`). *(checked)*
    - **Decision:** as item 74: secrets made on first boot, bound to
      `PALANTARR_BIND`; the seeded login only on the local stack.
    - **Done** (75e77dc, [Docker](administering/docker.md)): required
      in `.env` instead (`${VAR:?}`: only the overlay reads them), bound
      to `PALANTARR_BIND`; Dex's test accounts stay for trying it on this
      machine, with the overlay saying to use your own provider before
      opening it. `.github/scripts/check-compose.sh` holds this and 74, in CI.

85. **Import sends the stored upstream key anywhere.** Movies' and TV's
    import take the URL from the request but fall back to the stored key
    (`movies/src/radarr.rs:150-163`, `tv/src/sonarr.rs:206-213`), fail open
    with no caller, and the capability path checks nothing. *(checked)*
    - **Decision:** never send a stored key to a URL it wasn't stored
      for; see 90.
    - **Done** (9c57404): `upstream()` in `radarr.rs` and `sonarr.rs`
      pairs the stored key with the stored URL only; the import routes and
      capabilities need a caller with `manage_plugins`, and TV's
      `require_admin` fails closed. The move to the integrations stays 90.

86. **Secrets leak into errors and new URLs.** The SDK's errors carry the
    full URL, keys included (`sdk/src/http.rs:150,157`); `__keep_index`
    copies a kept secret into an entry whose URL changed, and `test_entry`
    sends it there (`plugin_settings.rs:199-216, 365-377`). `Debug` prints
    `Resolved`, `StoredSettings`, `Caller` and the CLI's login.
    - **Decision:** `without_url()`; keys in headers where upstreams take
      them; a kept secret only for an unchanged URL; a `Secret` type that
      never prints.
    - **Done** (f8a31a4, [Security](administering/security.md#secrets)):
      the SDK's errors name the URL without query or credentials;
      `merge_kept_entry_secrets` keeps a secret only while the entry's
      `Url` fields are unchanged; `Resolved`, `StoredSettings`, `Config`,
      both `Caller`s, the CLI's `Login` and `Cli` print secrets as
      `<set>` (hand-written `Debug` rather than a new type, which would
      change contract fields). Left: keys in headers. Newznab only takes
      `apikey` in the query; the rest need checking against their real
      upstreams first.

87. **Hardening.** Registration's SSRF guard blocks only literal link-local
    IPv4 (`registry.rs:111-122`); http-download and sidecar-metadata follow
    redirects to private addresses; frames send data out through
    `img-src` (`frame.js:17`, against `security.md`); no CSP,
    `X-Frame-Options` or `nosniff` in nginx; Tauri `csp: null`; pods without
    `seccompProfile` or with service-account tokens they don't need; any
    plugin's `shell.theme` CSS on the main origin; live events to every
    user, unfiltered by policy (`events.rs`).
    - **Decision:** each, with a test where one can hold it.
    - **Done** (6872845, [Security](administering/security.md)):
      registration refuses link-local however written or resolved, and
      never follows a redirect; the SDK's client refuses link-local,
      redirects included (`forbidden_ip`, shared); frames load images only
      from the app (`web/lib/frame-policy.js`); themes only from plugins
      trusted in-app (`web/lib/themes.js`); nginx's security headers
      (`check-web-headers.sh`); seccomp and no unused service-account
      tokens in both charts (`check-chart-pods.sh`); live events without
      their data. Left: a full `script-src`/`connect-src` policy for the
      app (in-app modules load from `blob:`, Ask fetches declared model
      origins), and Tauri's CSP and `withGlobalTauri`, which go with 91
      (both need the desktop app to test).

88. **Built-ins and the wasm host break principles 2 and 11.** The server
    depends on calendar, library, search and registry and lists them
    (`builtins.rs:54-61`); its tests test plugins (tv, llm, requests);
    `sdk/src/wasm.rs` is a second transport with hand-copied routing that
    has already drifted (`+` read as a space in paths, *checked*).
    - **Decision:** yours: keep them and say so in CLAUDE.md (and share
      one dispatcher between transports), or ship the built-ins as plugins
      and drop in-process hosting.
    - **Decided** (yours, 2026-12-01): the built-ins ship as separate
      plugins that a deployment installs by default, through the store
      like any other: signed, updatable, ready for plugins to move to their
      own repository as an app store (the registry's YAML is that
      design). The server stops depending on them; principle 2 stands, so
      CLAUDE.md is unchanged. The plugin-host tests stop running real
      plugins (89's remainder).
    - **Plan:** (1) the server's tests stop depending on plugin crates:
      tests of a real plugin move to that plugin or the e2e suite, the
      server's use fakes; (2) a deployment lists what to install on first
      start (`PALANTARR_DEFAULT_PLUGINS`, the chart's values), installed
      through the store like any plugin; (3) the registry (the store)
      ships as an ordinary plugin with every deployment and installs the
      rest; (4) `builtins.rs`, the server's plugin dependencies and the
      built-in toggles go (the table in a new migration).
    - **Decided** (yours, 2026-12-01): the desktop app bundles no plugins;
      it installs the defaults from the store on first start (a first start
      offline has none until it's online).
    - **Decided** (yours, 2026-12-02): no plugin gets special permissions.
      Every permission is declared and claimable, and refused until an
      admin approves it, Android-style. A plugin handles a refusal as one
      error from the SDK. The permissions are shown at install, each
      switchable, then and at any time. The core stays modular.
    - **Done** (3ee99d3, 8344316, da734e3, f6c6029, a1a209a, and this
      commit's docs): (1) the server's tests use fakes; real plugins
      through a real server live in `tests/stack` (the wasm-host ones
      behind its `plugin-host` feature). (2) `PALANTARR_DEFAULT_PLUGINS`
      installs from the index through the active installer, once each,
      retried until it can be, with a Doctor check; the index format is the
      SDK's (`index` feature). (3) The four ship as images and wasm
      components; the chart runs the store as a pod (and the defaults, when
      nothing can install them), Compose as a service; the desktop app
      installs them on first start. (4) `builtins.rs`, the server's plugin
      dependencies, the toggles and the table (migration `0002`) are gone,
      and with them every privilege a built-in had. (5) Permissions:
      refusals name what was refused (`ErrorBody.permission`,
      `PermissionDenied` in the SDK), the store shows a version's
      `permissions` as toggles at install (`HostInstallRequest.approve`),
      and plugin details switch them later.
      [Managing plugins](administering/plugins.md).
    - **Decided** (yours, 2026-12-02): `require_approval` is the only broker
      policy; `auto`, `PALANTARR_INTER_PLUGIN_GRANTS` and the policy API
      go. Every declared need waits for an admin, the defaults' own too.
    - **Done** (73d2a12; 2a6303e makes verify wait for every plugin
      it deploys before asserting): [Security](administering/security.md#plugins).

89. **The core names media types and outside tools.** Migration `0008`,
    SDK docs and tests (tmdb, imdb, "The Matrix"), about 176 server-test
    hits, the generic chart's values, the web shell; the core also reads
    capabilities (`artwork.rs:264-270`, `frontends.rs` special ids), and
    the `Capability` enum runs beside the broker.
    - **Decision:** made-up names in the core, SDK and their tests; whether
      the enum and broker converge is yours.
    - **Part done** (6cae3f1): the SDK's docs and tests, the server's
      unit tests and its artwork, broker and settings tests, and the plugin
      chart's values use made-up names (`filmref`, `titleref`, "Orbit
      Line", `films-integration`, `indexer-hub`). Left: `plugin_host.rs`'s
      tests run real plugins (88's decision), migration `0008` and the
      store's `plugin_renames` (92's squash), the core reading
      capabilities, and the enum and broker converging.
    - **Decided:** the enum and the broker don't converge in v1. The enum
      names the endpoints the server merges for the UI (calendar,
      library, search, artwork); the broker routes plugin-to-plugin calls
      it doesn't read. Merging them changes the contract: a v2.
    - **Part done** (0292f4d): artwork sources' default order is
      theirs to say (`Manifest::artwork_priority`, lower first, then id)
      rather than the server guessing from `Capability::Request`; Radarr's
      and Sonarr's integrations put themselves after media servers.
    - **Part done** (eb18f2a): a view says which of the server's merged
      endpoints its screen reads (`View::reads`), and a frontend may reach
      what its views read, not what the built-ins' ids imply. Left: the
      plugin-host tests running real plugins (88), migration `0008` and
      `plugin_renames` (92).
    - **Done** (acc8ef2): the server's tests use fakes, real
      plugins run in `tests/stack`, and the store's schema is one file with
      no renames kept.

90. **Movies and TV carry Radarr and Sonarr import.** `radarr.rs`,
    `sonarr.rs` and `arr-client` in native plugins.
    - **Decision:** import becomes a generic catalogue-export capability
      the integrations offer; fixes 85.
    - **Done** (787e948 and the six before it): a broker call can
      name its plugin; `catalogue.export` (SDK payloads) carries a
      library with parts for seasons and episodes; Radarr's and Sonarr's
      integrations offer it; movies and TV import through it
      (`import`, `movies.import`, `tv.import`) and no longer have
      `radarr.rs`, `sonarr.rs`, arr-client or a stored upstream key, which
      settles 85.

91. **The SDK holds the server's admin API.** Branding, frontends, host
    install, jobs and artwork-source views are contract types, so an admin
    change is a contract change; desktop calls a Tauri command
    (`set_window_title`, with a Tauri v1 fallback).
    - **Decision:** a server API crate for the UI's types; the title set
      over the web API.
    - **Done** (c00e62e and cfc4e54): `crates/api` holds the server's
      UI types, with their own generated page
      (`docs/developing/palantarr/server-api.md`); the desktop window takes
      its title from the page (`on_document_title_changed`), so there's no
      Tauri command, no `withGlobalTauri` (a server's page could reach
      Tauri's API) and the app's pages get a content security policy.

92. **Compatibility code with nothing to be compatible with.** Store
    migrations that create and then move a core requests table (0001, 0002,
    0007, *checked*) and carry renamed ids (0008, `plugin_renames`); serde
    aliases (`published_at`, `title`, *checked*; `require-approval`,
    `manual`); signature-mode spellings; local-store fallbacks in plugins
    that lose data silently; http-directory reporting "Available" on a
    broker error; silent defaults (a bad `PORT` is 8080, desktop data in
    temp, embedded server failures ignored).
    - **Decision:** remove them; squashing migrations breaks existing
      databases, so that one is yours.
    - **Decided** (yours, 2026-12-01): squash them; there are no users to
      carry, it's all development. `0008` and `plugin_renames` go with
      it (89's remainder).
    - **Done** (28c6861): one migration, `0001_init.sql`, the schema as
      it stands; `plugin_renames`, the server's re-sealing of secrets under
      former ids and the tests of migrating old databases are gone. A
      database made before this one is reset once (`./palantarr.sh down`
      then `up`; the desktop app's data folder).
    - **Part done** (022113e): http-directory's request is failed,
      with the downloader's or broker's reason, when either fails;
      "available" with a link only when nothing downloads over HTTP.
    - **Part done** (b772aa7 and the one before): one spelling each
      for `publish_date`, a download's `name` and the grant policy;
      `PALANTARR_VERIFY_SIGNATURES` is `auto`, `strict` or `false` and the
      server won't start with anything else (read elsewhere, a bad value
      is strict); a plugin won't start on a bad `PORT`; the desktop app
      won't keep its data in a temporary folder, and logs its embedded
      server stopping.
    - **Part done** (bceff6c): a store write or delete that fails is
      logged by the SDK (collection and key, never the value), so the
      plugins that drop the error no longer lose data without a word. The
      local maps are only used with no host at all, which is a plugin's
      own tests. Left: the migration squash (yours).

93. **Files.** `is_cross_device` matches errno 17 everywhere (EEXIST on
    Linux; `transfer.rs:224`, *checked*); `overwrite=false` races and
    overwrites, with no directory fsync (`:125-205`, *checked*);
    http-download overwrites (`:546`); file copies block async workers.
    - **Decision:** errno per platform; create-new semantics; fsync the
      directory; copies on `spawn_blocking`.
    - **Done** (2a45556): `is_cross_device` reads this platform's code
      only; `place()` puts a file in without overwrite by hard link (which
      fails if the name's taken), falling back to check-then-rename only
      where links fail, and syncs the directory on Unix; http-download
      refuses an existing name; movies, TV and games copy (and games'
      checksum read) on `spawn_blocking`.

94. **Plugins that can't do their job.** http-directory panics slicing
    UTF-8 at byte offsets (`lib.rs:413-419`, *checked*), fails whole on one
    source, marks every result in library; OPDS answers JSON, not Atom
    (*checked*); http-download and yt-dlp hold whole files in memory, never
    run queued jobs, and stay "downloading" after a restart; the yt-dlp
    image has no yt-dlp; `*arr` queues read page 1 only.
    - **Decision:** each fixed, with a corpus case or test that fails first.
    - **Part done** (b586f09): http-directory cuts rows at character
      boundaries (a corpus case of a row in Japanese) and skips a failing
      source, erring only when every source fails. Its results being in
      its library is right (its library is what its sources list), not a
      bug. Left: http-directory's crawl cache, OPDS, http-download and
      yt-dlp, the *arr queues' paging.
    - **Part done:** yt-dlp's image carries yt-dlp (5228f9e). http-download
      (132db52): `http::RequestBuilder::download_to` in the SDK streams
      to a file under a byte cap and a stall timeout;
      `file_ops::staging_for` / `finish_staged` put it in place without
      replacing; submit queues, a runner starts up to `maxConcurrent` in the
      background and requeues what a restart left downloading (the `queue`
      job). OPDS needs a decision: e-readers sign in with basic auth, which
      can't pass an OIDC login.
    - yt-dlp (71e3085): the same runner; jobs record the path yt-dlp
      prints (`--print after_move:filepath`), in the queue and the
      completion event. `runtime::spawn` in the SDK keeps a background
      task the plugin's own (its host), where several share a process.
      Left: OPDS (decision), the *arr queues' paging, http-directory's
      crawl cache.
    - *arr queues (564d533): `ArrClient::get_all_records` reads a paged
      list to its `totalRecords` or a short page, up to a cap; the five
      integrations' queues use it.
    - *arr history (1db3874): `ArrClient::get_matching_records` reads
      on, page by page, until it has the matches asked for (an event type,
      a media type) or has scanned a cap.
    - http-directory (efd99e6): a source's crawl is kept five minutes,
      by its URL, depth and user agent, so a request's lookup doesn't crawl
      again; a failed crawl isn't kept, and the health check always
      crawls. Left: OPDS, which needs a decision (e-readers sign in with
      basic auth, which can't pass an OIDC login).
    - **Decided** (owner, 2026-12-03): e-readers sign in at the deployment,
      not in palantarr (principle 5): the login proxy checks a username and
      password from a list the admin keeps (htpasswd in a Secret), on the
      OPDS paths only, and passes the user on as for a browser.
    - **Done** (a21eba6; [Users and login](administering/users-and-login.md#apps-that-sign-in-with-a-password)):
      `auth.basicAuth` (paths, htpasswd) has the ingress ask the web pod's
      nginx, which lets in a browser's session or a listed password,
      challenges otherwise, and passes on the user that was checked; for
      nginx and Traefik alike, without snippets. The paths include
      downloads and images, which the catalog links to.
      `check-basic-auth.sh` holds the check to its cases; verify signs in
      both ways on the local stack.

95. **Server limits.** Bundles over 4 GiB are corrupt (no Zip64) and skip
    failed assets silently; one 5-minute timeout cuts large files; artwork
    and the broker's `One` mode ask plugins in turn, 15 s each; the
    artwork cache is never pruned; plugin answers and wasm fetches are read
    unbounded; enums without `Unknown` (`DocSection`, `FillData`,
    `ImageSize`) fail a newer plugin's registration; relays drop unknown
    roles and manifest fields; public frontends' assets don't load at
    `/p/<slug>`.
    - **Decision:** each, test first; v1 enums get `Unknown`.
    - **Part done** (6561c88): a frontend's address (`/p/<slug>`,
      `/f/<slug>`) redirects to its trailing slash, and the web pod's nginx
      serves the app's files under it (checked by
      `.github/scripts/check-web-headers.sh`).
    - **Part done** (025306f): `DocSection` and `ImageSize` read an
      unknown value as their default (a doc is still listed; a size is a
      hint), `FillData` gets `Unknown`. Relays reading an unknown artwork
      role as `Unknown` is by design: the web ships with the server, so a
      role the server doesn't know is one the web can't draw.
    - **Part done** (a49be84): bundles write Zip64 descriptors,
      extras and end records once a size, offset or count needs them (small
      bundles are unchanged); an asset that can't be fetched is named in
      `MISSING.txt`; downloads time the plugin's answer (60 s) and each
      chunk (60 s), not the whole file (`Who::stream_to`).
    - **Part done** (91ee4f4): artwork sources are asked at once for
      what the cache lacks and their answers taken in source order (one
      `resolve` for the library and the calendar). `One` mode asking in
      turn is by design: it picks one provider for a call that may act (a
      download submitted), so the next is asked only if one fails.
    - **Part done** (b4e82f0): the artwork reference cache holds at
      most 50,000; when full, expired entries go, then the oldest down to
      nine tenths.
    - **Done** (612d6cf): `crate::body` reads another service's answer
      under a limit, refused at its `Content-Length` or as it passes: plugin
      answers 64 MiB, UI files 16 MiB, wasm modules and OCI blobs 128 MiB,
      manifests, tokens and signature payloads 4 MiB. A wasm guest's own
      fetches were already held by its memory cap.

96. **Duplication and drift.** Five `*arr` integrations share
    byte-identical helpers; movies, tv and games share `record_failure` and
    more; age-rating mappings in three places, drifted; `doctor` duplicates
    the SDK's report and file-ops; `web/app.js` routes portals outside
    `ROUTES` and answers demo calls inline; multi-instance differs by
    integration; upstream timeouts vary.
    - **Decision:** shared code into `arr-client` and crates (principle
      11); one ratings crate with a corpus; one multi-instance model.
    - **Part done** (3eaa091): `arr_client::queue` has the queue
      status, error, time-left and history-event mappings, held to a
      corpus of the states the *arr APIs report (`queue_cases.json`); the
      five integrations' copies are gone (their history special cases
      were already covered by the general rule).
    - **Part done** (6a8e10d): `crates/ratings` reads a certification
      as an age, held to a corpus (`certifications.json`); Radarr, Sonarr,
      TV, Jellyfin and Plex use it (Plex lacked `E` and `TV-Y7-FV`,
      Jellyfin `TV-Y7-FV`), and arr-client no longer carries it.
    - **Part done** (0e57934): `crates/manager` has the native
      managers' history (`History`, `HistoryRecord`), catalogue lookup and
      item mapping, and event emission, each given the media type; movies,
      TV and games use it.
    - **Part done** (2acd291): `file_ops::files_under` walks a folder
      to a depth; TV and games use it in place of their copies.
    - **Part done** (7ae978f): the doctor's same-filesystem check (a
      copy of file-ops, used by nothing: the managers check their storage
      themselves) is gone. Its report keeps typed `Health` and `Severity`
      for the server; a test holds its JSON to the SDK's `DoctorReport`,
      what plugins read.
    - **Part done** (7010d92): in the demo, `api.js` keeps the
      visitor's settings in this browser (from the recorded ones), so
      `app.js` lost its own demo copies of the theme, folded groups, type
      icons and saved filters. Frontends stay outside `ROUTES` by design
      (each is the whole page, not a view in the shell); their two copies
      of loading and failing are one `showFrontend`.
    - **Part done** (e63dd67): `http::UPSTREAM_TIMEOUT` (12 s, under
      the server's 15 s for a plugin) is the SDK client's and arr-client's
      default, and `http::PROBE_TIMEOUT` (4 s) the status checks'; the
      integrations' own 8–30 s overrides are gone. File transfers keep
      theirs (100). **Decided** (yours): a copy of the plugin per upstream.
    - **Done** (96c518b): Radarr's `instances` list and its loops over
      upstreams are gone: one Radarr a copy, with an optional `variant`
      setting its films carry, so two copies' films merge as variants;
      ids are plain TMDB ids again. `runtime::instance_id` is the id a copy
      runs as, so Radarr, Sonarr, Lidarr, Chaptarr and Readarr recognise
      calls addressed to a renamed copy. The plugins guide says how to run
      several of one service.

97. **CI, tests and docs.** CI keeps the plugin list in four places;
    desktop isn't built on PRs; `oras` is fetched unchecked; actions are
    pinned by tag; no integration has an upstream-answer corpus; the
    reference leaves out five artwork and signer types; `Manifest::problems`
    misses prompts, duplicate offers and `api_version`. Docs: the README
    calls shipped apps planned; stale `docs/operating/` paths;
    configuration.md misses about seven variables and has a wrong default;
    security.md describes the no-login and frame behaviour 80 and 87 fix;
    backlog numbers in code comments; "cluster-safe" jobs on per-process
    state.
    - **Decision:** one plugin list CI reads; the docs corrected as each
      item lands, and now where they're simply wrong.
    - **Part done** (ef84ebc): the README says what ships (the demo,
      the standalone and portable desktop app, the Android build); the
      `docs/operating/` paths point at `docs/administering/`;
      configuration.md has the web proxy's real default and the missing
      variables (signatures, allowed hosts, in-app plugins, the Kubernetes
      installer, logs and OpenTelemetry, desktop). security.md's no-login
      and frame text was fixed with 80, 81 and 87. Left: the CI plugin
      list, `oras`, action pinning, an upstream-answer corpus, the
      reference's missing types, `Manifest::problems`, backlog numbers in
      code comments.
    - **Part done** (e95cbe5): code comments no longer cite backlog
      numbers (they drift as the backlog moves); they say what the code
      is.
    - **Part done** (f93a2e6): every action is pinned to the commit
      of a release at least two weeks old, its version beside it, and
      `.github/scripts/check-action-pins.sh` refuses one that isn't;
      `oras` is checked against its release's SHA-256 before it's
      unpacked.
    - **Part done** (c50609c): CI reads which plugins to build from
      the tree (`.github/scripts/plugins.sh`: a `cdylib` crate is a wasm
      component, a Dockerfile an image); the image matrix comes from a
      job that asks it. `docker-bake.hcl` keeps its `PLUGINS` for local
      builds, checked against the tree.
    - **Part done** (4d9378b and the one before): `Manifest::problems`
      checks prompts, one capability offered twice for a media type, and
      the contract version; the reference has the artwork resolver's and
      sources' types, `ImageSize` and `ExpectedSigner`. Left: an
      upstream-answer corpus.
    - **Decided** (yours, 2026-12-01): the e2e suite's real containers
      (Radarr, Sonarr, Lidarr, Chaptarr, Prowlarr) are given some data
      through their APIs and their answers recorded; each plugin's unit
      tests serve those recordings as its mock upstream.
    - **Done** (eb3f89e, 31a41a8, [Writing a plugin in Rust](developing/plugins/rust.md#testing-against-what-the-upstream-really-sends)):
      each of the five keeps `tests/upstream/`: answers recorded from a
      seeded container and cases held to them, served back by
      `palantarr_arr_client::corpus`; `tools/record-upstream.sh` seeds
      and records them again.
    - **Found** while recording: Radarr 7's `movie/lookup/tmdb` has no
      `id` for a film it has, so requesting one it has posted it again (and
      failed) instead of answering "already in Radarr" (**fixed**, 3409370);
      Chaptarr refused the plugin's `book/import` body, `monitorExisting`
      being a string (**fixed**, d582c0f). Chaptarr's calendar picks books by their
      work's first release date (`Books.ReleaseDate`, which its API doesn't
      show; 1600-01-01 when unknown) but answers with the monitored
      edition's, so most books never showed; Chaptarr's own calendar has the
      same mismatch (**fixed**, 92a683f, from the library by edition date, setting
      `calendarFromLibrary` on by default).

98. **One server replica, said so.** The server keeps SQLite (WAL, whose
    shared memory works on one host only) on a ReadWriteOnce volume, and
    its registry, grants and live events in memory. Yet `jobs.rs` calls its
    runner "cluster-safe" across replicas, and `server.yaml` works around
    an upgrade from an earlier release that never existed (`RollingUpdate`,
    `maxSurge: 0`).
    - **Decision:** single replica, deliberately, said in the chart and
      kubernetes.md in one line (SQLite and in-memory plugin state); the
      leases described as guarding overlapping runs and restarts; plain
      `Recreate`. High availability is a roadmap outcome.
    - **Done** (f8a31a4, [Kubernetes](administering/kubernetes.md)):
      `server.yaml` and kubernetes.md say why; the job runner, its store
      and tests speak of one runner per slot, not replicas.

99. **Plugin cards list what a plugin provides as loose text.** The Plugins
    page shows "policy  Age limits (view)", comma lists of capabilities and
    "2 widgets", so cards vary in height; store entries already show media
    types as chips.
    - **Decision:** one chip per kind a manifest declares (capabilities,
      media types, views, widgets, reports, policy), styled as the store's,
      with a count where there are several ("widgets ×5"); names and the
      full list only when the card is expanded. From the manifest's
      generic kinds, never a list of plugins (principle 1); demo fixtures
      follow if their shape changes.
    - **Done** (4e10946): the registry plugin's `Provided` is `{kind,
      label, details, media_type}`, a chip per media type and per kind
      (capabilities, views, widgets, datasets, reports); the store shows
      them as tags, and clicking them expands the card to the names. The
      demo's fixture and copy of `store.js` follow.

100. **A plugin serves a file from memory.** `runtime::AssetBytes` holds the
    whole file, so Jellyfin, Plex, Komga and Audiobookshelf read a film or
    book into memory before sending it, and give up after 60 s however it
    is going. The server streams (a49be84); the plugin side doesn't.
    - **Proposed:** a streamed body in the SDK (a chunk stream
      beside `bytes`, each chunk under a stall timeout) keeps the wire
      contract as it is.
    - **Done** (fbf1b28 and 147e941): `Plugin::asset_stream` (native)
      answers a head and a channel of chunks the runtime sends on as they
      come; `AssetSource` is an answer in hand or a request to fetch,
      read whole (wasm, 60 s) or streamed (a stall ends it); Jellyfin,
      Plex, Komga and Audiobookshelf stream.

101. **The reports screen doesn't look like the rest of the app.** Framed,
    its buttons, inputs and selects are the browser's, group counts run
    into their labels ("Built in7"), and in any mode a stray "null" sits
    under "+ New report". A framed screen gets the theme's tokens but none
    of the app's styles, so every framed plugin screen is the same.
    - **Decision:** a framed screen is written with the app's stylesheets
      (`styles.css`, `linear.css`), the shell's page layout reset; the
      reports list leaves out what it hasn't.
    - **Done** (b9ef04c): `lib/frame-styles.js` gives a frame the app's
      two stylesheets' rules and resets the shell's page layout, ahead of
      the theme's tokens and the plugin's own styles; the reports list
      leaves out the assistant box it doesn't have.

From a twelve-factor review (items 102 to 109); what it found meeting a
factor, or a recorded decision (SQLite, one replica in 98, auth at the
deployment, sealed secrets), isn't listed.

102. **Health is shallow, and mostly unprobed.** `/healthz` answers "ok"
    whatever the store's state (`api.rs`, the plugin runtime, nginx), and
    only readiness probes exist: no liveness on the server, plugins or web.
    Compose has no healthchecks and `depends_on` has no condition; distroless
    has no shell to run one.
    - **Decision:** the server's `/healthz` does a `SELECT 1` through the
      pool; plugins and web stay shallow. Liveness and readiness on all
      three charts. `--healthcheck` on the server and the SDK runtime so
      compose can use `healthcheck:` and `condition: service_healthy`.
    - Size: S.
    - **Done** (828e967, [Kubernetes](administering/kubernetes.md#health),
      [Docker](administering/docker.md#storage-and-upgrades)): the healthcheck is
      each image's `HEALTHCHECK`, so compose needs none of its own.

103. **SIGTERM may wait on open event streams.** Graceful shutdown waits for
    connections, and `/api/v1/events` (SSE) never closes, so with a browser
    open the server may only exit when Kubernetes kills it, about 30s on
    every restart and `Recreate`. Plugin asset streams are the same.
    Unverified: from reading the code.
    - **Decision:** time `kubectl delete pod` with a browser open first.
      If it holds, the shutdown signal ends the event streams (a shared
      cancellation the stream loops select on) and the serve is bounded by
      a timeout; a test connects an SSE client, stops the server and
      asserts it exits promptly.
    - Size: S.
    - **Done** (6d31df3, [Kubernetes](administering/kubernetes.md#health)):
      measured first, 32s to delete the server pod with one stream open.
      Closing the event bus ends its streams; the server and the plugin
      runtime drain other requests for at most 10s.

104. **No safe backup, or restore.** The advice is to copy `/data`, a live
    WAL database (`-wal`, `-shm`), which can come out inconsistent; only a
    per-user settings export exists. There is no way to check a new image
    against the live data before switching to it.
    - **Decision:** `palantarr-server backup <dir>` (SQLite's online backup
      plus the sealing key) and `restore`, documented in place of the file
      copy; a `check` that migrates a copy and exits. An optional chart
      CronJob (or exec Job: the volume is ReadWriteOnce) once the commands
      exist.
    - Size: M.
    - **Done** (4df6967, [Kubernetes](administering/kubernetes.md#storage-and-upgrades),
      [Docker](administering/docker.md#storage-and-upgrades)): `backup` and
      `restore` take `-` for stdin/stdout, so they work through `kubectl exec`
      on the shell-less image; a restore is staged and applied at the next
      start. The key isn't in the backup: since 108 it's kept apart. Not done:
      the chart CronJob, which needs somewhere off the volume to write to.

105. **Releases are a moving `main`, bases float.** Compose and `bake`
    default to the tag `main`, the chart's `appVersion` is `0.1.0`, base
    images (`distroless`, `nginx-unprivileged`, `rust`, `otel-lgtm`) are tags
    not digests, `cargo install cargo-chef` is unpinned, and signed images
    carry no SBOM or provenance.
    - **Decision:** compose and the chart default to a released version;
      bases pinned by digest and bumped by a bot; `cargo-chef` pinned; SBOM
      and provenance published beside the signature. Check whether
      `admission-policy.yaml` enforces the cosign signature, and say so in
      the docs if it doesn't.
    - Size: M.
    - **Done** (5a1bf1a, [Security](administering/security.md)):
      shipped and deployed bases pinned by index digest (the Rust builder
      stays on rust-toolchain.toml's version: a build stage, not shipped),
      Dependabot bumps them, `cargo-chef` pinned, SBOM and provenance in CI.
      The admission policy is opt-in and covered only plugin pods: it now
      covers every palantarr image, and the docs say it's off by default.
      The release default was already there: a version tag publishes the
      chart with that `appVersion` and attaches a `compose.yaml` defaulting
      to it (`ci.yml`); only the repository's copies follow `main`, for
      development. No release has been cut yet.

106. **What a second replica of a plugin does isn't said.** Each replica
    registers the one Service URL with its own key; the registry keys by
    plugin id, so replicas overwrite each other's key and settings state.
    - **Decision:** "one replica per plugin" in the plugin chart and
      docs (like 98 for the server), until registration is keyed per
      instance.
    - Size: S to say, M to make safe.
    - **Done** (2389d1f, [Managing plugins](administering/plugins.md#several-of-one-service)):
      said in both charts and the docs. During a rolling update two pods
      briefly overlap; the old one's calls fail and it re-registers until it
      goes, which is harmless.

107. **Compose isn't asserted like the chart.** The default dev stack
    (compose, in-process plugins on the `server-wasm` image) differs from
    the default production one (chart, lean server, container plugins), and
    `verify` runs only against Kubernetes.
    - **Decision:** run `verify`'s HTTP assertions against the compose
      stack in CI too (first check `e2e-integration.yml` for what it
      already covers).
    - Size: M.
    - **Done** (dad6a96, [Docker](administering/docker.md)): `e2e-integration.yml`
      runs plugins against real upstream apps, not the stack. CI's
      `compose-stack` job starts Compose on the commit's images (in-process
      host, demo plugins as containers) and asserts health, registration,
      the calendar, the Doctor, settings across a restart, `backup` and
      `check` (`.github/scripts/check-compose-stack.sh`; runs locally after
      `./palantarr.sh build`).

108. **The sealing key lives beside the database.** The generated
    `/data/.secret-key` is on the volume it protects, so a backup holds the
    key and the ciphertext together; the chart doesn't make an external key
    by default.
    - **Decision:** the chart's secret bootstrap makes the key in its own
      Secret; the Doctor warns when it comes from the data directory.
    - Size: S.
    - **Done** (e2c2a37, [Kubernetes](administering/kubernetes.md#storage-and-upgrades)):
      the chart makes it on a live install or upgrade (not under `helm
      template`, where it would change every render: there the bootstrap
      Job does). A server given a key while `.secret-key` remains seals
      stored secrets again under it and removes the file.

109. **Small twelve-factor leftovers.**
    - Web runs one replica with no PodDisruptionBudget, though it is
      stateless (S).
    - The server's ports are hard-coded in the chart (`8080`, `8081`), not
      values (S, optional).
    - The reaper and scheduler loops are dropped, not awaited, at shutdown;
      a job mid-run is cut off, which leases cover (S).
    - The Doctor runs only inside the server; no CLI diagnoses a data
      directory (M, with 104's `check`).
    - `PALANTARR_REQUIRE_AUTH` defaults off, so a deployment that forgets it
      runs open: the chart sets it and compose binds loopback; a Doctor
      warning when a non-loopback bind has no login would close it (S).
    - Structured (JSON) logs are opt-in; text stays the default (none).
    - **Done** (828e967, [Kubernetes](administering/kubernetes.md#health),
      [Configuration](administering/configuration.md)): `web.replicas`, with a
      PodDisruptionBudget above 1; a stopping server starts no job and
      waits for running ones within its drain; `check` also tries the stored
      secrets with the key; the Doctor's `login` check warns with no login
      and `PALANTARR_PUBLISHED_ON` (set by Compose and the chart) beyond
      this machine. The ports stay fixed: they are the containers' own, and
      `PORT` / `PLUGIN_PORT` already move them.

110. **Installing a plugin doesn't lead to its settings.** Owner,
    2026-12-02. A one-click install shows a toast and the plugin turns up
    unconfigured; a Helm or Compose install shows only commands. The
    settings form is reached only from the plugin's details or a small
    "Settings" link on its card, and it shows a default only as a
    placeholder (a Bool's not at all).
    - **Decision:** installing leads straight into the admin's existing
      settings form, not a second one: after a one-click install, once the
      plugin registers; for a manual install, from the store once it has.
      Required settings still missing are marked; declared defaults are the
      starting values (stored only if changed). A cog on every running
      plugin's card opens the same form.
    - **Done** (9776abb, [Managing plugins](administering/plugins.md#the-plugins-page)):
      the host's `showPlugin(id, { settings: true })` puts the settings
      first and focuses the first missing one, and answers whether the
      plugin is registered; the store waits for a one-click install to
      register, then calls it.

112. **The admin commands fail on the chart.** Twelve-factor review,
    2026-12-02. `backup -`, `restore -` and `check` write scratch files to
    the temp directory, but the chart's server has a read-only root and
    mounts only `/data`; `verify` never runs them, and Compose (where CI
    does) isn't read-only.
    - **Decision:** scratch files under the data directory; `verify` runs
      `backup -` and `check` through `kubectl exec`.
    - Size: S.
    - **Done** (f8a31a4, [Kubernetes](administering/kubernetes.md)):
      reproduced on the deployed pod ("Read-only file system"); scratch
      files are dot-files in the data directory, removed after; the stack
      checks run `backup -` and `check` in the server's pod.

113. **`backup -` can corrupt through a terminal.** Twelve-factor review,
    2026-12-02. docker.md's `docker compose exec server … backup -` has no
    `-T`; with a pseudo-TTY, LF becomes CRLF in the database.
    - **Decision:** `-T` in the docs, and `backup -` refuses a terminal.
    - Size: S.
    - **Done** (33517a8, [Docker](administering/docker.md)).

114. **No rollback past a migration.** Twelve-factor review, 2026-12-02. An
    older image refuses a database a newer one migrated, and nothing keeps
    a copy from before; the "check with the new image" step has no recipe
    on a ReadWriteOnce volume with `Recreate`.
    - **Decision:** `Store::open` with pending migrations first writes
      `palantarr.db.before-<version>`; rollback is the previous image plus
      `restore` of that file, documented.
    - Size: S-M.
    - **Done** (4df6967, [Kubernetes](administering/kubernetes.md#storage-and-upgrades),
      [Docker](administering/docker.md)): the copy is staged while the newer
      server runs, since an older one can't open migrated data.

115. **Compose keeps the sealing key beside the data.** Twelve-factor
    review, 2026-12-02. 108 moved it out for the chart only.
    - **Decision:** `PALANTARR_SECRET_KEY_FILE`, made on first boot like
      `PALANTARR_PLUGIN_TOKEN_FILE`, on its own Compose volume.
    - Size: S.
    - **Done** (d3c933b, [Docker](administering/docker.md)): an older
      stack's `/data/.secret-key` moves to the file, so its secrets still
      open; the volume is apart from the plugin token's, which plugins mount.

116. **Plugins take up to 30s to come back after a server restart.**
    Twelve-factor review, 2026-12-02. `register_loop` retries on the fixed
    30s tick.
    - **Decision:** a failed registration backs off from 1s.
    - Size: S.
    - **Done** (3af0465): from 1s, doubling to the heartbeat; a plugin
      whose heartbeat falls in the restart is back within seconds of it.

117. **Released versions by tag, not digest; the chart's appVersion names
    an unreleased image.** Twelve-factor review, 2026-12-02. Nits.
    - Size: S.
    - **Done** (d3c933b, [Docker](administering/docker.md)): a
      release's `compose.yaml` pins each image by digest
      (`.github/scripts/pin-digests.mjs`); the charts in the repository
      name `main`'s images. Left: a released chart still names its images
      by tag.

118. **The movies plugin swallows store errors.** Repo review, 2026-12-02.
    `list_movies` pages with `while let Ok(page)`, so a store error returns
    a partial list as if whole; without a host, records quietly fall back to
    memory.
    - **Decision:** an error ends the call as an error; no host is a startup
      failure, not a silent mode.
    - Size: S.
    - **Done** (3ab9a8f, [Rust](developing/plugins/rust.md#testing-against-a-server)):
      a store error is the call's error, and without a server the films
      aren't kept anywhere else; its tests run against the SDK's
      `FakeServer` (141's test fake). **Done** (01dca0de): every
      manager's records and `History` are kept only in the server's
      store (`palantarr_manager::Collection`).

119. **Inter-plugin payloads are read loosely.** Repo review, 2026-12-02.
    Consumers read indexer results from `results` or `items` and a download
    from `download_url`, `magnet` or `url`.
    - **Decision:** typed request and answer structs in `crates/sdk` for the
      shared capabilities (indexer search, download add), used by both sides;
      the server still passes them through unread (principle 10).
    - Research, 2026-12-02: the untyped ones are copied plugin by plugin:
      `queue` (6 copies, under three names), `history` and
      `media.remove` (7), `discover` (6), `media.watched` (5),
      `problem.report` and `dashboard.tiles` (3), `catalogue.search`
      and `catalogue.lookup` (2, and the managers read the answer field
      by field). Each typed, held to a corpus, its local copies deleted.
    - Progress: `queue` typed (`QueueRequest`, answered with
      `DownloadQueue`; the *arrs' entries read once, in `arr-client`)
      (f25a748); `history` (`HistoryRequest`, `HistoryPage`; managers
      answer from their kept history, the *arrs read records in
      `arr-client`) (04a8224); `media.remove` (`MediaRemoveRequest`;
      the managers took a forwarded removal's own id for the title's)
      (e5fa904); `discover` (`DiscoverRequest`, `Discovered`; an `Item`
      converts) (999ee9f); `media.watched` (`Watched`) (e04c2a1);
      `problem.report` (`ProblemReportRequest`, `ProblemHandled`; the
      wrappers' unheard `media.problem_reported` event dropped)
      (a32ce09); `dashboard.tiles` (`DashboardTiles`) (389e291);
      `catalogue.search` and `catalogue.lookup` (`CatalogueTitle`, the
      two providers' own copies and the managers' three searches gone)
      (737910d); `media.remove`'s answer (`TitleRemoved`), and files kept
      unless asked, everywhere (fd98b42). The *arr wrappers' recorded
      corpora hold `media.remove` and `problem.report` too; the recorder
      records writes.
    - **Done** (36ea7c9, [Contract](developing/plugins/contract.md)).
      Left: 153.
    - Size: M.

120. **The movie release parser's corpus is thin.** Repo review,
    2026-12-02. 10 cases against the parser; principle 8 asks for cases from
    real feeds.
    - **Decision:** grow it from real, reviewed release names (with 97's
      recorded answers), plus a property test and a fuzz target.
    - **Done** (750d701, [Movies](../plugins/palantarr-movies/docs/README.md)):
      19 names from a recorded Internet Archive feed (Prowlarr's corpus),
      labelled; a year in a group with other words, a year joined by a
      hyphen and a quoted title now parse. Property tests: a generated
      name's year, title and quality, whatever joins it; any text parses
      without panicking. The fuzz target (42f4488): `fuzz/run.sh` fuzzes
      `parse_movie_filename` on nightly in a container; 791,582 runs, no
      crash.
    - Size: M.

121. **The registry calls every plugin available.** Repo review, 2026-12-02.
    All 57 entries are `status: available`, demos and shallow managers
    included, though Project status grades each plugin's maturity.
    - **Decision:** the index's status follows the maturity grades
      (prototype, tested upstream, tested deployed, in use), shown on the
      Plugins page.
    - Size: S-M.
    - **Done** (a7ce83d, [Plugin maturity](PROJECT_STATUS.md#plugin-maturity)):
      `in-use`, `tested-upstream`, `tested-deployed` and `prototype` replace
      `available`; each store card shows it; PROJECT_STATUS's table is
      written from the index.

122. **The live e2e tests stop at the first failure and assert little.**
    Repo review, 2026-12-02. The workflow runs without `--no-fail-fast`, so
    one failing suite hides the rest, and some suites assert no failures
    rather than data.
    - **Decision:** `--no-fail-fast`; each suite seeds its upstream and
      asserts what comes back.
    - Progress: `--no-fail-fast`; the corpora's seeds are the harness's
      (`tests/e2e-integration/src/seed.rs`), and the Radarr, Sonarr,
      Prowlarr, Lidarr, Chaptarr, Jellyfin, Komga, Audiobookshelf and Seerr
      suites assert what they seeded (2af510c); Navidrome (39b20ff);
      qBittorrent (c5dc998); Paperless (d2f75b9); MeTube (47e12d8);
      Suwayomi (7b0f34f); Bazarr (a film with a file and no subtitles,
      wanted in English) (e9e8fee).
    - **Done** (ae9b17b): Comicarr (a manga from MangaDex: comics need
      a ComicVine key), Grimmory (two EPUBs) and RomM (two ROMs, scanned
      over its socket) seed and assert theirs; MariaDB is one seed.
    - Size: M.

123. **Plugin assets are held whole in memory.** Repo review, 2026-12-02.
    `AssetBytes` is a `Vec<u8>`, which won't do for audiobooks or video.
    - **Decision:** stream assets through the contract (a v1-additive body
      stream), with range requests.
    - Size: M-L.
    - **Done** (2b95aa0, [The plugin contract](developing/plugins/contract.md#endpoints)):
      the contract streamed `GET /v1/asset/{id}` with ranges already, and
      the server passes it on; Kavita, the last media plugin reading files
      whole, streams; the endpoints are in the contract. In-process
      WebAssembly plugins still answer whole.

124. **Outside tools named in core test fixtures; stale generation notes.**
    Repo review, 2026-12-02. Server and SDK test fixtures use real tool
    names (principle 1 asks for made-up ones), and a "Wave 9" doc comment
    remains.
    - **Done** (6cae3f1 and 3ee99d3 made the fixtures up; aa691e7 the
      notes, [Rust plugins](developing/plugins/rust.md)): no generation or backlog
      notes left in code.
    - Size: S.

125. **The movies plugin can't recover from a bad release.** Repo review,
    2026-12-02. A grab that fails or turns out wrong stays failed: no
    blocklist, no noticing a failed download, no retry with the next
    release.
    - **Decision:** a per-movie blocklist of releases; a failed or stalled
      download (from the download capability's status) blocklists its
      release and searches again; a user can blocklist one by hand.
    - Size: M.
    - **Done** (a992052, [Movies](../plugins/palantarr-movies/docs/README.md)).
      **Done** (3c24eb56): games and TV blocklist a failed or stalled
      download's release. **Done** (db60c179): blocklisting by hand is
      every manager's (`POST blocklist`, shared), with a button on the
      Releases screen.

126. **Compose has no network boundary (security, high).** Security review, 2026-12-02 (notes: `security-review.md` in the review's notes, not in the repo). Any
    plugin container reaches `server:8080` or `web` and sends
    `X-Auth-Request-Email` to be any user; plugins trust
    `X-Palantarr-User`/`-Permissions` from any caller, so one plugin can
    forge a user to another.
    - **Decision:** internal networks in Compose (plugins reach only the
      plugin port); server-to-plugin calls authenticated, so a plugin acts
      only on headers the server sent.
    - Size: M.
    - **Done** (ebf7551, [Security model](administering/security.md)):
      Compose's `ui` and `plugins` networks meet only at the server, whose
      UI port listens on `ui` alone (`PALANTARR_UI_HOST`); every call the
      server makes to a plugin shows the plugin's key (`X-Palantarr-Key`),
      and the SDK refuses calls without it.

127. **The Wasm host's outbound allowlist checks names, not addresses
    (security, high).** A declared host resolving to loopback reaches the
    server's own UI port (claiming any user), metadata addresses, or other
    plugins' bridges.
    - **Decision:** resolve, refuse loopback, link-local and private
      addresses, then connect to the vetted address.
    - Size: S-M.
    - **Done** (ebf7551, [Security model](administering/security.md)):
      `palantarr_sdk::outbound`: a resolver that vets every address a name
      leads to, inside the HTTP client, so the connection goes to those.
      The host's requests go through it: a host the manifest names, public
      only; an admin's URL or the bridge, anywhere but link-local (private
      ranges are where upstreams live).

128. **DNS rebinding against a no-login install (security, high).** Neither
    nginx nor the server checks `Host`, so a rebound page is same-origin
    and is the default user.
    - **Decision:** a `Host` allowlist (the published name and loopback) in
      nginx and the server.
    - Size: S.
    - **Done** (ebf7551, [Security model](administering/security.md)):
      without login the server answers only by an IP address, `localhost` or
      a name in `PALANTARR_PUBLISHED_ON` (now a list; the chart adds
      `server.publishedOn`), else `421`. nginx passes `Host` through, so the
      server's check covers it.

129. **Script through a plugin's docs (security, high).** The markdown
    renderer lets `java<TAB>script:` links through, and a link climbing out
    with `..` gets no click handler; one admin click on any plugin's doc
    runs script on the app's origin.
    - **Decision:** link schemes allowlisted after `new URL()`; unhandled
      hrefs dropped; a `script-src` CSP on the app.
    - Size: S.
    - **Done** (dbce103 and cd63c50, [Security model](administering/security.md)):
      doc URLs through the Home widget's `cleanAttribute`; a doc link
      that climbs out of the repository loses its href; `script-src 'self'
      blob:` on the app (nginx, desktop). Framed screens, whose `srcdoc`
      would have inherited it, load `frame.html` and get their screen by
      message, imported from a blob: URL.

130. **Broker and request-status calls rebuild the user's permissions
    (security, medium).** `broker::call` and `request_status_from` recompute
    from the group, skipping a grant's plugin scope and the anonymous
    principal.
    - **Decision:** pass the caller's resolved permissions through as given.
    - Size: S.
    - **Done** (ebf7551, [Security model](administering/security.md)):
      both take the plugin port's `User` (the grant's plugin scope, the
      anonymous principal) and pass it on as given.

131. **Cross-site requests in no-login mode (security, medium).** A
    `text/plain` form body is forwarded as JSON to plugin apps; Doctor fixes
    and job runs take no body.
    - **Decision:** refuse cross-site requests (`Sec-Fetch-Site`/`Origin`) on
      state changes; require a JSON content type.
    - Size: S.
    - **Done** (de25618, [Security model](administering/security.md#the-browser)):
      the app's API takes writes only from its own pages and the apps, and
      a write's body only as JSON.

132. **"Signed" trusts any signer (security, medium).** A signature counts
    whoever the registry names as signer, and signed plugins default to
    in-app.
    - **Decision:** only signers the deployment trusts get the in-app
      default.
    - Size: S-M.
    - **Done** (ebf7551, [Security model](administering/security.md)):
      a signature counts (the in-app default, a framed screen's origins)
      only from palantarr's registry signer or `PALANTARR_TRUSTED_SIGNERS`;
      one rule (`trust`) where there were four copies.

133. **The SDK's outbound guard checks literal addresses only (security,
    medium).** Names resolving to metadata or private addresses pass.
    - **Decision:** a resolving filter, shared with 127.
    - Size: S-M.
    - **Done** (126618b6, with 127): the SDK's `Client` resolves through it; the
      registry's registration check is the same `outbound::resolve`.

134. **A plugin id can be taken over once it expires (security, medium).**
    Any token holder registers an expired id, gets a new key, and reads that
    id's opened secrets.
    - **Decision:** the binding of an id to its key persists; re-registering
      an id needs its key.
    - Size: M.
    - **Done** (d1da9ea, [Security model](administering/security.md#plugins)):
      bound to its URL instead of its key, persisted (`known_plugins`): a
      plugin keeps its key in memory, so a restarted one couldn't show it.
      From another URL, an admin forgets it first (the Doctor's fix, now the
      one forget path with the API's and the uninstalls').

135. **Security lows and notes.** From the same review: the forbidden-IP
    list misses some metadata addresses and NAT64; the server's client to
    plugins follows redirects; registration checks DNS once; framed screens
    can navigate themselves out; token comparisons aren't constant-time;
    the client-error log can be forged; the admission policy covers only
    palantarr's images; the index fetch has no size cap; a stored secret
    follows a repointed URL setting; the e2e workflow interpolates inputs
    into shell; the installer's Role amounts to the namespace; guests see
    plugin URLs; the image proxy passes `Cache-Control` through.
    - Size: M, in pieces.
    - **Done** (b0ad245, 856bba6, 95f401a, [Security](administering/security.md)): every
      piece. Metadata addresses (Alibaba, Oracle, AWS IPv6) and NAT64
      forbidden; the plugin client follows no redirect and vets every
      connection's DNS (registration's one check no longer stands alone);
      a frame that navigates itself is closed; `same_secret` compares
      tokens; client-error logs are one escaped line with a checked trace
      id; `admissionPolicy.trusted` lists signers and refuses uncovered
      images; the index fetch is capped (4 MiB); a URL setting changed
      without its secrets clears them; the e2e input goes through `env`;
      a `ValidatingAdmissionPolicy` holds the installer to plugin pods
      (checked live by `verify`); plugin URLs and trust only for plugin
      admins; `Cache-Control` kept `private`.

136. **The live-events stream reaches every signed-in user (security).**
    General review, 2026-12-02. `/api/v1/events` sends every plugin event, payload included, to
    every user, past the policies (an age limit) and a frontend's scope.
    - **Decision:** events carry who may see them; the stream filters per
      user through the same policies as the views. Test first.
    - Size: M.
    - **Done** (d2c8581, [Plugin API](developing/plugins/plugin-api-and-policies.md)):
      `EmitEvent.users`; the stream asks the policies about an item
      event's item (`media::may_see`, shared with requests) and honours a
      frontend lock. The payload had already gone from the stream.

137. **Line endings follow the checkout, not the repo.** Owner, 2026-12-02:
    "the project always uses LF". `.gitattributes` has `* text=auto` with no
    `eol`, so a Windows checkout is CRLF, and a test asserting `\n` fails
    there (calendar's module test) while Linux CI passes.
    - **Decision:** `* text=auto eol=lf` (the per-pattern LF lines go), an
      `.editorconfig`, a renormalized index, and a CI check refusing CRLF;
      the Windows CI job runs `cargo test`.
    - Size: S.
    - **Done** (2badc94, [The dev loop](developing/palantarr/dev-loop.md)):
      the index was already LF; 223 working-tree files weren't.
      `check-lf.sh` runs in CI's web job and a new Windows job, which also
      runs `cargo test`.

138. **The desktop app starts its own copy of the server.** General review, 2026-12-02. Its
    embedded startup has no jobs loop (plugin jobs never run there), another
    key file name (`secret.key`), and no plugin token.
    - **Decision:** one `palantarr_server` start (background loops and
      `serve`) both binaries call. Test first: a job runs under the
      embedded server.
    - Size: M.
    - **Done** (5b964d3, [Desktop](administering/desktop.md)):
      `start::run` is both binaries' start; the app's key moves to
      `.secret-key`, and its plugin port takes a token.

139. **Plugins are listed by hand in four places.** General review, 2026-12-02. `docker-bake.hcl`,
    Compose's 25 integration services, and three default sets that
    already disagree (desktop, Compose, values.yaml).
    - **Decision:** derived from `plugins/*`: a Compose fragment per plugin
      and one default set.
    - Size: M.
    - **Done** (bca9ae7): Compose's plugin services are generated from
      each plugin's manifest, and the default set is the registry index's
      `default: true`, written into Compose, `.env.example`, the chart and
      the desktop app ([Settings](developing/plugins/settings-and-storage.md#settings)).
      `docker-bake.hcl` was already checked against `plugins/*`.

140. **Demo copies drift from what they copy.** General review, 2026-12-02. The demo's requests
    UI and docs lag their plugins, `plugins.json` and `me.json` miss fields,
    and `web/lib/api.js` re-implements the reports engine.
    - **Decision:** generated from the source, with a `--check` in CI.
    - Size: M.
    - **Done** (5624534): the demo's UI files and docs are what each
      plugin serves (its binary's `--ui-file`, `--doc-file`); the reports
      templates and their results are what the reports engine makes of the
      demo's library and calendar (its binary's `evaluate`), and `api.js`
      no longer runs reports itself (another spec needs a server);
      `.github/scripts/demo-files.mjs --check` in CI. The server's answers'
      fixtures are held to the server's fields by a test
      (`crates/server/tests/demo_fixtures.rs`).

141. **Plugin code repeated across crates.** General review, 2026-12-02. Duplication threshold:
    two copies is a finding (owner, 2026-12-02).
    - movies, tv and games each have their own store, scan and import
      layers; movies and tv name quality profiles differently;
    - the *arr helpers (`pick`, `get_all`, emit), radarr's and sonarr's
      `variant`;
    - about 25 copies of `fn upstream`, and 3 each of `percent_encode` and
      `encode_segment` in the server;
    - 23 hand-rolled HTTP test fakes: one in the SDK's testing module.
    - Research, 2026-12-02: the managers' settings reading (library,
      downloads and recycle roots), `LocalStore`, `ScanSummary` and
      quality scoring; the media servers' discover, watched and assets
      code; http-download's and yt-dlp's job runner (to the SDK); six
      hand-written store pagers (an SDK `list_all`); the SDK's two
      transports' routing; `el()` in 17 plugin screens (`web/lib/dom.js`);
      reports' page and widget.
    - **Decision:** shared crates (principle 11), moved under their tests.
    - Progress: `PluginError::upstream` in the SDK for the 27 copies of
      `fn upstream` (5117bcd); `http::encode_component` for the server's
      three `encode_segment`s and three plugins' `percent_encode`
      (5f65757); arr-client's `pick` and `Named` for four *arr wrappers'
      (1a58dfe); its paging limits, for five wrappers' `get_all` and
      `get_matching` (1e4c25f); the SDK's `announce` for ten copies of
      emitting `media.removed` and answering `media.remove` (e124ee5); the
      store's `list_all` for sixteen hand-written pagers (8fedfcb); the host
      API's `el` for seventeen screens' copies (e562c90); reports' page and
      widget share `draw.js`, through `module(path)`, now in frames too
      (665d808); the SDK's `downloads::JobQueue` for http-download's and
      yt-dlp's job records, store and runner (7d09441); the SDK's
      `testing::Upstream` for every integration's raw-socket fake upstream
      (5ccf2ac, 7f481f6); the manager crate's `Collection` for movies',
      TV's and games' stores, each kept on its server only (01dca0d); its
      `indexer_search`, `submit` and `joined` for their searches and
      hand-offs (caa014f); the SDK's `CalendarQuery::day` and
      `CalendarEntry::all_day` for nine plugins' dated entries (02391fe);
      the SDK's `Resolved::text`, `url`, `need` and `need_url` for every
      plugin's settings reading (46e25bb); `testing::TempDir` for the
      plugins' tests' folders (3f7f17e), and the core's, the CLI's and the
      stack tests' (1186112); one `Caller` for both transports, with `may`
      and `runtime::require` for every plugin's permission checks, and the
      manager crate's `check_storage` and `slug` (30a27d3); removing a
      title, its files recycled and the removal recorded and announced, is
      the manager crate's `recycle` and `History::removed` (0aa84f5);
      placing an imported file is the manager crate's `place` (ac496c9);
      searching for wanted titles is its `search_each` (3ba29fc); mapping
      another manager's profile names is its `map_profile_name` (823b438);
      asking for a library to import is its `fetch_export` (2e6b926); a
      manager's library, search and item lookups are its `Title` records'
      `Collection` (a4e95b2); which files are video is the titles crate's
      `is_video_file` (9d0cc5a); the server API both runtimes ask, `Host`'s
      calls and the `PluginStore`, is one module, each runtime only
      carrying a call (e0be812).
    - **Done** (bec7f37): the discover providers read their lists and
      limit with `DiscoverRequest`'s `wants_list`, `wants_media` and
      `limit_or`; the managers' folders are the manager crate's `Folders`,
      and their profiles settings its `profile_entries`. Movies' and TV's
      quality ranks stay apart: labels against parsed resolution and source.
    - Size: L, in pieces.

142. **Settings examples disagree across values.yaml, Compose and
    `.env.example`.** General review, 2026-12-02.
    - **Decision:** generated from each manifest's settings.
    - Size: M.
    - **Done** (bca9ae7): a setting may declare an `example`; Compose,
      `.env.example` and each values file's `env` are generated from the
      settings (`.github/scripts/plugin-files.mjs`, checked in CI)
      ([Settings](developing/plugins/settings-and-storage.md#settings)).

143. **Images recompile the workspace each.** General review, 2026-12-02. 58 full builds and 59
    CI cache scopes; a docs edit rebuilds every image.
    - **Decision:** one workspace build; each image copies its binary; a
      tighter `.dockerignore`.
    - Size: M.
    - **Done** (80931e5, [Architecture](developing/palantarr/architecture.md#images)):
      `workspace-build` compiles every binary once, with its own ignore
      file; images copy theirs; CI builds it in one job, into a cache the
      image jobs read.

144. **Writes whose failure is ignored.** General review, 2026-12-02. The requests plugin's
    rollback and final write, the plugin host's trust record and
    `meta.json`, recorded job runs. (118 is the movies plugin's.)
    - **Decision:** each failure surfaces as an error; tests first.
    - Size: S-M.
    - **Done** (dfbdd69, [Requests](../plugins/palantarr-requests/docs/README.md),
      [Plugins](administering/plugins.md)): an approval or request sent but
      not recorded, or refused and not put back, is an error; a hosted
      plugin is saved and its signature recorded before it runs, or isn't
      installed; a job run that isn't recorded is logged as an error.

145. **Principle 1 says what a generic plugin may name.** General review,
    2026-12-02. `notifications` carries chat, push and webhook formats;
    `llm` two model APIs. Each adapter is small and has no dependency
    of its own; splitting them out would be about eight plugins of
    boilerplate for little code.
    - **Decision (owner):** keep the grouping; principle 1's second
      paragraph says an integration plugin names a tool it manages or
      reads from, and a generic plugin may carry small, dependency-free
      adapters for outside delivery formats as choices in a setting. An
      adapter that needs state, its own lifecycle, or other plugins
      becomes its own `<tool>-integration`. The core rule is unchanged.
    - **Done** (321cdca, [CLAUDE.md](../CLAUDE.md)).
    - Size: S.

146. **Smaller findings from the general review.** Audiobookshelf stops at
    500 items; tests that pin wall-clock timing (to paused time or a
    barrier); two server tests flaky under the full parallel run
    (`plugin_host`, `kubernetes_prometheus`); docs with hand-kept lists and
    counts. The rest, ranked, are in the review's notes. Two ways to
    write an item's sidecar on import: a manager's `writeSidecars` and
    sidecar-metadata's `autoWriteOnEvents` (147); one should go.
    - Size: M, in pieces.
    - **Part done** (e95be5a, 1d317de, [Audiobookshelf](../plugins/audiobookshelf-integration/docs/README.md)):
      Audiobookshelf reads a library a page at a time; the server goes by
      a clock its tests move on (`AppState::clock`), so the registry's
      expiry and the caches' TTLs are tested without waiting. Left:
      the two flaky tests, the hand-kept lists, and which sidecar writer
      goes (the owner's call).
    - **Part done** (7613e0b, [Project status](PROJECT_STATUS.md#tests)):
      Tests says where each layer of tests is, not a list of what each
      covers. `plugin_host` passed five full server runs in a row and has
      no timing in it; `kubernetes_prometheus` already waits on the answer
      it checks. Neither is reproduced: left until one fails again.
    - **Done** (ec1d1db, [Palantarr NFO](../plugins/palantarr-nfo/docs/README.md)):
      one way to write a title's `.nfo` and artwork on import: sidecar-metadata,
      from the `media.available` a manager announces, which now carries the
      title's artwork and each file's own title. The managers'
      `writeSidecars` and sidecar-metadata's `autoWriteOnEvents` are gone:
      installing it is the switch.
    - **Done** (3008ab7, [Roadmap](ROADMAP.md)): the Roadmap's and
      Project status's hand-kept lists of which tools a feature covers say
      what the plugins offer instead (`assets`, `artwork`, the activity
      services), and the integrations are the registry's.
    - **Done** (61f0d25): the two "flaky" tests weren't flaky. The host's
      tests ran against components only CI built, and the Kubernetes test
      asked a new Prometheus for rates it didn't have yet; both fixed
      there (Review findings, 2026-12-01).

147. **Events nobody sends, and fields nobody fills.** Research,
    2026-12-02. notifications formats `request.created`, `-.approved`
    and `-.declined`; requests emits `request.updated` and
    `-.available`, and its `problem.*` and `removal.*` have no
    subscriber. notifications and sidecar-metadata wait for
    `media.added`, which nothing emits (the managers emit
    `media.available`); sidecar-metadata reads `dir`, the managers send
    `file_path`.
    - **Decision:** event names and payloads as SDK constants and types,
      used by sender and subscriber. Test first: an event a manager emits
      reaches notifications and sidecar-metadata.
    - Size: M.
    - **Done** (f7ef0fb, [Plugin API reference](developing/plugins/reference.md#mediaavailable)):
      the SDK's `events` names the shared kinds and their payloads
      (`MediaAvailable`, `RequestUpdated`, `FollowAvailable`,
      `ProblemUpdated`, `RemovalUpdated`, `MediaRemoved`); the managers
      send an item's folder, sidecar-metadata writes from it,
      notifications says what became of a request (once, to its owner),
      a report's and a removal's outcome, and a followed item to its
      followers only. `request.available` is gone (`request.updated`
      says it).

148. **Movies and Games miss a finished download, and show no progress.**
    Research, 2026-12-02. They ignore `download.completed`'s
    `content_path` (TV reads it), so an import waits for the scan; their
    `queue` answers say progress 0.
    - **Decision:** one completion and progress mapping the managers share
      (141). Test first, movies first.
    - Size: S.
    - **Done** (41fa29e, [Contract](developing/plugins/contract.md)):
      the SDK's `Download` is every client's queue row and completion
      event, carrying the submitter's item where the client can keep it;
      movies, games and TV read both through `palantarr-manager`.
      **Done** (3c24eb56, dd1af41f): a finished folder imported by every
      manager; `download.stalled` typed as `Download`; one `queue`.

149. **TV never upgrades.** Research, 2026-12-02. Its cutoff only adds
    score, and `search-missing` looks only at missing episodes.
    - **Decision:** with 141's shared scoring, a file below the cutoff is
      searched again until it's met. Test first.
    - Size: S.
    - **Done** (08b4c60, [TV](../plugins/palantarr-tv/docs/README.md)): an
      episode below the cutoff is searched again, for a better release
      only; an upgrade in TV or movies recycles the file it replaces
      (`palantarr-file-ops`'s `recycle_replaced`). Movies ranks through
      `release.score` (7f1152ab); **Done** (774ebb0b): TV's cutoff and
      upgrades are its profile's verdict, its own scale gone.

150. **Docs and metadata that say what the code doesn't.** Research,
    2026-12-02. The TMDB and IGDB docs and `values.yaml` name
    `PALANTARR_SETTING_*`, which the SDK never reads
    (`PALANTARR_<PLUGIN>_<SETTING>`); gutenberg's `Cargo.toml` says
    Gutendex, and it uses archive.org.
    - Size: S.
    - **Done** (9f8ca8e, [TMDB](../plugins/tmdb-integration/docs/README.md)):
      the TMDB and IGDB docs and values name the variables the SDK reads;
      gutenberg says archive.org. 142 generates the examples, so they
      can't drift again.

151. **Two plugins for one API.** Research, 2026-12-02.
    `chaptarr-integration` and `readarr-integration` both serve
    `Readarr.Api.V1`, nearly line for line.
    - **Decision:** one plugin with a flavour setting; the other id moves
      to it by a store migration.
    - Size: M.
    - **Done** (8968438): `readarr-integration` has a `flavour`
      (`readarr` or `chaptarr`), and with `chaptarr` its ebook and
      audiobook settings; Chaptarr's recorded answers are in its corpus.
      Unreleased, so no store migration. See
      [readarr-integration](../plugins/readarr-integration/docs/README.md).

152. **The managers stop partway through the loop.** Research, 2026-12-02.
    No RSS sync, no interactive search with a manual grab, no media-server
    refresh after import (125 covers failed downloads and a blocklist);
    Games has no profiles or scheduled search. The model has whole-number
    parts only (`ItemPart.number`), no files on items (packs, add-ons),
    and no availability per variant.
    - **Decision:** movies first (depth before breadth), on 141's shared
      crate; the model changes additive, in `v1`.
    - Size: L, in pieces.
    - **Part done** (7906aff): Jellyfin and Plex refresh on
      `media.available`: with `mediaRoot`, only the title's folder. See
      [jellyfin-integration](../plugins/jellyfin-integration/docs/README.md),
      [plex-integration](../plugins/plex-integration/docs/README.md).
      (0158212): movies' interactive search, a film's **Releases**,
      each release with its verdict, and **Grab** on any. See
      [movies](../plugins/palantarr-movies/docs/README.md).
      (415a243): movies' RSS sync, from the indexers' feed (an
      `indexer.search` with no terms, which newznab and prowlarr answer).
      (9bb4315): Games' release preferences (regions, refused terms)
      and a scheduled search for wanted games. See
      [games](../plugins/palantarr-games/docs/README.md).
    - **Done** (28d28a7): the model: `ItemPart.position` for a part
      between whole numbers (`ItemPart::numbered`), `Item.files` (packs,
      add-ons, the parts each holds) and `Item.available_variants`; the
      server keeps them in a merge, the inspector shows them, and movies,
      games, Kapowarr and Mylar fill them. TV's RSS sync moves to 158. See
      [reference](developing/plugins/reference.md#itemfile).

153. **Typed payloads' other providers aren't held to recorded answers.**
    From 119, 2026-12-02. The *arr wrappers are (`arr-client`'s corpus,
    `tools/record-upstream.sh`); the media servers (`media.watched`,
    `discover`), catalogues (`catalogue.search`, `catalogue.lookup`),
    download clients (`queue`, `history`) and tile sources
    (`dashboard.tiles`) map hand-written answers.
    - **Decision:** the corpus and recorder move out of `arr-client` into a
      crate any plugin takes; each upstream that runs in a container is
      seeded and recorded like the *arrs. Those needing an account or key
      record from the owner's.
    - Progress: `palantarr-corpus`, a crate of its own; it passes requests
      on as they came, so any way of signing in records (cfbc8c9).
      qBittorrent recorded (download submit, queue, remove; a session
      cookie kept without its value; its public address hidden)
      (4d551ed). Jellyfin recorded (`media.watched`, `discover`, from
      generated videos matched to the catalogue) (ec769e7). Komga
      recorded (the same, from generated CBZs) (7d58d17).
      Audiobookshelf recorded (from generated recordings) (4aa0768).
      Seerr recorded (`discover`, signed in through a Jellyfin) (b81e194).
      Homepage reads a file, not an API: its YAML tests are its corpus.
      Kavita recorded (the Komga CBZs; a request's secret recorded as the
      replay's, a session sent on live and kept hidden) (2ecb432). The
      Docker and Kubernetes tile sources recorded, from an engine
      (`docker:dind`) and a cluster (k3s) of their own (f4ef048).
    - TMDB recorded (`catalogue.search`, `catalogue.lookup`, `discover`,
      the calendar), from the owner's key (7af364c). Plex recorded
      (the library, search, `discover`), from the owner's server, with what
      names the account, the server and its files hidden (58b4d2e).
      `tools/record-upstream.sh tmdb plex` records them again from the
      plugins' own variables.
    - **Done** (66d1531): IGDB recorded (`catalogue.search`,
      `catalogue.lookup`, `discover`, the calendar), from the owner's Twitch
      app. Recording found the plugin sent its query where IGDB doesn't read
      it: fixed, with popular by rating count and a game once a day.
    - Size: L, in pieces.

## Plugins as building blocks (2026-12-03)

Owner review of how plugins connect. The aim: basic, granular pieces
anyone can write in any language and combine like lego, dogfooded by our
own plugins. What works today: named services (offers and needs, routed
without the server reading them), events, policies and UI slots; a new
service name needs no core or SDK change.

154. **Two systems where there should be one.** Calendar, library, search,
    request, lookup, policy, artwork and assets are a fixed list
    (`Capability`) with endpoints the core knows; indexers, downloads,
    queue and history are named services. A plugin can't add a merged view
    without a core change, and nothing can need a library the way it needs
    an indexer.
    - **Decision:** everything is a named service with a dispatch mode.
      The core's merged pages are the core needing `library`,
      `calendar`, `search` in merge mode, through the policies. A
      plugin may declare a merged view of its own service.
    - Also 155's roles: derived from the services a plugin offers, the
      declared `uses` gone.
    - Size: L.
    - **Part done** (0464307, [Contract](developing/plugins/contract.md#endpoints)):
      the fixed list is gone; calendar, library, search, request, lookup,
      policy, artwork and assets are offers, found by one rule
      (`Manifest::offer`; an offer of no media types is for the plugin's
      own). **Then** (e66886d): they're answered at
      `POST /v1/capabilities/{service}` (`plugin::answer`), their own
      endpoints gone; the core asks with `media::call`, and a plugin can
      need `library` through the broker. **And** (15e3bdd,
      [Plugin API](developing/plugins/plugin-api-and-policies.md)): a
      plugin's own merged view is its view needing the service in
      `merge` mode, written down.
    - **Decided** (owner, 2026-12-03): roles stay declared (`uses`). Offers
      don't tell a manager from a source or a media server (comicarr and
      gutenberg offer the same four services), and the views,
      notifications, requests and tools plugins offer nothing; what a
      plugin is for is its author's to say. **Done.**

155. **Names that assume a medium.** `media.watched` ("watch history")
    is watched, read or listened; `movies.import` and `tv.import` are
    one thing twice; `queue` and `download.queue` overlap;
    `metadata.write_sidecar` and `artwork.save_sidecar` are one job; the
    plugin roles (`Use`: Manager, MediaServer, …) are declared labels.
    - **Decision:** `progress` (how far a user got, partial included),
      `library.import`, one `queue`, `sidecar.write`, each scoped by
      media type; roles derived from what a plugin offers. `history`
      (activity) stays.
    - Size: M.
    - **Part done** (7fdb3a7, dd1af41, [Contract](developing/plugins/contract.md)):
      one `queue`; managers declare it (`palantarr_manager::downloads_need`).
      First, the broker skips every plugin answering further up a call
      (`X-Palantarr-Chain`), so a manager asking `queue` can't loop.
      (21aeeb0): `library.import`; `sidecar.write` (one call, details
      and artwork, `SidecarWriteRequest`); `progress` (`Progress`,
      `ProgressItem.position` for partway, filled by Jellyfin, Plex,
      Audiobookshelf, Komga and Kavita). Movies' and TV's import payloads
      stay their own until 158's library.
    - **Roles moved to 154:** sources, managers and media servers offer
      the same fixed capabilities, and several plugins offer no named
      service at all, so there's nothing yet to derive a role from. Once
      every capability is a named service, roles follow from them.
    - **Done** (4ac80c2, [Contract](developing/plugins/contract.md#endpoints)):
      `library.import` is the SDK's `LibraryImportRequest` and
      `LibraryImportReport` for any medium, run by the manager crate's
      `Collection::import` (`Importable`); movies and TV keep only their
      record mapping and id rule, and an unchanged re-import is unchanged in
      both.

156. **Providers pick their own priority.** An offer's `priority` is set
    by the plugin offering it; only artwork sources have an order an
    admin sets.
    - **Decision:** per service, an admin's ordered list of providers,
      best first, each switchable on or off; the offer's priority is only
      the default order. Artwork's order becomes one case of it.
    - Size: M.
    - **Done** (5d6abe1, [Plugins](administering/plugins.md#providers)):
      `/api/v1/providers/{service}` and Settings → Providers; the broker
      and the core's pages ask in that order, leaving out those switched
      off; artwork's `artwork_priority` is its offer's `priority`.

157. **Needs say too little.** A need doesn't say whether it's required or
    optional, or whether the plugin wants one answer or every answer;
    nothing reports a need nobody offers.
    - **Decision:** needs carry required/optional and one/all; the Doctor
      reports an unmet required need by name.
    - Size: S.
    - **Done** (f4da6e5, [Plugins](administering/plugins.md#health-checks-doctor)):
      `NeededCapability` has `required` and `mode`; the broker
      dispatches by the need's mode, so calls no longer say it; the
      Doctor's `need:<id>:<capability>` check.

158. **No generic library.** Movies, TV and games each keep their own
    wanted list, search loop and grab; nothing keeps a wishlist for
    other media, so an open directory's files can't be fetched when they
    appear. `palantarr-http-directory` is indexer and library in one and offers no
    `indexer.search`.
    - **Decision:** one library plugin with a configurable media type and
      an optional catalogue: wanted entries and subscriptions (a match
      rule that stays open: a series, a podcast, a channel, any new
      release of a file), feed polling, hand-off by protocol, a calendar.
      Movies, TV and games become it plus their own parsing and quality
      rules (141's shared crate). `palantarr-http-directory` becomes an indexer
      (`indexer.search`, its feed included). Downloaders' protocol tags
      are a written convention (`http`, `https`, `magnet`,
      `torrent`, `nzb`). TV gets RSS sync on the way.
    - **Part done** (50e1c05, [Contract](developing/plugins/contract.md)):
      the protocol tags are the SDK's `protocol`, and a release's is
      `Release::protocol_tag` (a magnet link is `magnet`, an unnamed file
      its URL's scheme); Usenet clients and indexers are tagged `nzb`,
      qBittorrent also `magnet`, the HTTP downloader also `https`.
    - **Part done** (b12620d, [HTTP directory](../plugins/palantarr-http-directory/docs/README.md)):
      `palantarr-http-directory` answers `indexer.search`, its feed newest first,
      and hands a request off by the link's scheme.
    - **Part done** (15ae8ce, [TV](../plugins/palantarr-tv/docs/README.md)): TV's
      `rss-sync` job grabs from the feed; movies and TV share the manager
      crate's `rss_sync`.
    - **Part done** (f603fdb, [Wanted](../plugins/palantarr-wanted/docs/README.md)):
      the `wanted` plugin keeps wishes and subscriptions for any media
      type and grabs them from the feed by protocol, its grabs on the
      calendar.
    - **Part done** (33e4a1e, [Wanted](../plugins/palantarr-wanted/docs/README.md#wishes)):
      a catalogue's titles can be wished for, by name.
    - **Done** (8207dfb, [Wanted](../plugins/palantarr-wanted/docs/README.md)): the
      wanted list's search loop, feed and hand-off are the manager crate's
      (`search_each`, `rss_sync`, `hand_off`); movies, TV, games and
      `wanted` are it plus their own records, parsing and quality rules.
    - Size: L, in pieces.

159. **Any language, in practice.** Every plugin is Rust. The contract is
    JSON over HTTP, but there's no published schema, no way to check a
    plugin against the contract, and the Rust runtime quietly does
    registration, heartbeat, settings, sealed secrets, permissions and
    events that another language must rewrite.
    - **Decision:** the contract's JSON Schema published from the SDK's
      types; a conformance check that runs against any plugin's URL;
      what the runtime does written down as the contract; one small
      plugin in a second language, built and tested in CI.
    - Size: L.
    - **Done** (1793fb8, [Other languages](developing/plugins/rust.md#other-languages)):
      `contract.schema.json` generated beside the reference;
      `palantarr-conformance <url>`; the runtime's duties in the contract
      ([Besides answering](developing/plugins/contract.md#besides-answering));
      `examples/python-plugin`, tested and held to the contract in CI.

160. **A plugin folder can't move out unchanged.** Plugins inherit
    versions and dependencies from the workspace and build on this
    repository's Docker bases; the SDK and the helper crates
    (`arr-client`, `file-ops`, `titles`, `manager`, `ratings`,
    `corpus`) aren't published.
    - **Decision:** keep the monorepo while the contract changes weekly.
      Make the move mechanical: the SDK and helpers versioned and
      publishable, a plugin's Dockerfile self-contained, a script that
      lifts a plugin into its own repository. With 143.
    - Size: M.
    - **Done** (80931e5, [Rust plugins](developing/plugins/rust.md#container-image)):
      the helpers a plugin uses are publishable, and
      `tools/lift-plugin.mjs` lifts a plugin, checked to compile against
      them. Publishing them to crates.io is the owner's call.

161. **The Plugins page is one long table.** Owner, 2026-12-03.
    - **Decision:** plugins grouped by type under headings, each group
      collapsible (`<details>`/`<summary>`). The types are 155's roles.
    - Size: S.
    - **Done** (6bbd8d6, [Plugins](administering/plugins.md#the-plugins-page)):
      the store groups listings by their first use (`Shown::group`), each
      group collapsible; the roles are still declared, until 154 derives
      them.

162. **The native managers' names don't say they're palantarr's.** Owner,
    2026-12-03. Movies, TV, Games and Wanted read as generic features, not
    palantarr's own managers.
    - **Decision:** their display names take the prefix: Palantarr Movies,
      Palantarr TV, Palantarr Games, Palantarr Wanted, and any native
      manager after them. Ids and images stay (`movies`,
      `palantarr-plugin-palantarr-movies`); no badge.
    - Size: S.
    - **Done** (4bd8a57, [Palantarr Movies](../plugins/palantarr-movies/docs/README.md)):
      the four display names, their docs' titles and the registry's.

## Code health (2026-12-03)

163. **Big files, a default-only lint set, no coverage.** Owner, 2026-12-03.
    Approved by the owner, 2026-12-06, every piece in its order. Measured
    at a23eb8a:
    - 22 Rust files over 1,000 lines: `sdk/src/lib.rs` 3.5k;
      kubernetes-integration, TV, requests, games and movies 1.7k-2.3k.
      Agents and readers take them in part and miss context.
    - CI's clippy runs the default set only; there is no
      `[workspace.lints]`. With pedantic, nursery and `unwrap_used`,
      `expect_used`, `panic`: about 3.8k hits, mostly docs noise. Worth
      having: `unwrap_used` 271 outside tests (most in test-support
      crates; then `server/src/registry.rs`, `sdk/src/runtime.rs`),
      `too_many_lines` 42 (TV 5), `needless_pass_by_value` 18,
      `items_after_statements` 18, `redundant_clone` 7.
    - No coverage is measured. `bash .github/scripts/crap.sh` (7d7c6bc)
      ranks functions by CRAP, complexity² × (1 − coverage)³ + complexity,
      from `cargo test` coverage: 3,753 functions, 82 over 30, 16 over 100,
      565 never run by a test. Real: plugins' `app` routers with untested
      routes (activity, notifications, movies, TV, dashboard, registry);
      `signing.rs`'s `fetch_oci_token` and `verify_referrer_manifest`
      at 0%; sonarr's and radarr's `request_with`; TV's `run_job`;
      `request_status` copied in movies, games and wanted, untested. Not
      real: the server's `main` (`verify` covers it), lookup tables like
      tmdb's `genre_name`.
    - **Decision (proposed):** five pieces, in this order.
      1. **Lints.** A `[workspace.lints]` table; each lint turned on with
         its hits fixed: `needless_pass_by_value`,
         `items_after_statements`, `redundant_clone`, `too_many_lines`
         (threshold in `clippy.toml`), `unwrap_used` outside tests
         (`allow-unwrap-in-tests`). Single lints, not whole groups. S-M.
      2. **CRAP.** Tests for the real high scorers, signing first; then a
         CI ratchet: a checked-in baseline, no function's score rises,
         new functions stay under 30. M.
      3. **Split files**, after 141 and 154 settle so code moves once.
         By responsibility (routes, jobs, import, quality), highest CRAP
         first: TV, games, movies, the SDK's `lib.rs`. No behaviour
         change; tests stay green. L, in pieces.
      4. **Order within a file**, done as each file is split or touched,
         never as a sweep: module docs; imports in three groups (std,
         external, `crate`/`super`); consts; each type with its trait
         impls and one inherent `impl` (constructors, then public methods
         by responsibility, then private helpers); private types and
         free functions; tests last. `// --- Group ---` in long sections;
         no items inside function bodies (the lint). Written into
         CLAUDE.md's conventions when approved. No tool and no CI check
         for order.
      5. **Copy-paste detection.** jscpd over Rust and `web/`'s JS, tests
         and fixtures excluded: CI runs it by `npx`, locally in a
         throwaway node container. A checked-in baseline and a ratchet: no
         new clone over about 50-70 tokens, and the baseline only shrinks.
         Clones are fixed with generics, traits, factories or generated
         code. Overlaps 170. S.
    - Not doing: reordering every file in one pass; a custom reordering
      tool; pedantic or nursery whole.
    - Size: L, in pieces.
    - **Done** in part ([The dev loop](developing/palantarr/dev-loop.md)):
      1. Lints (ca8e2be8): the five in `[workspace.lints]`, every crate
         on them, clippy for wasm and the end-to-end crate in CI. A test
         file or test-support crate may unwrap by one allow at its top.
         Locks go through `palantarr_sdk::sync`.
      2. CRAP (377cae5e): tests for the high scorers, 65 functions over
         30 down to 16 (mains, lookup tables, complex but covered);
         `crap.sh --check` against `.github/crap.json`, in `ci.sh`: run by
         `./palantarr.sh check` (dd6ce1b0) while CI can't start (187).
      3. Splits: the SDK's `lib.rs` from 3.9k to 145. Open:
         `palantarr-http-directory`'s, `audiobookshelf-integration`'s and
         `newznab-integration`'s `lib.rs` are past 1,000 lines (204's
         GC11), and six test files, to about 2,100. The three **Done**
         (ce2d7090; `audiobookshelf-integration`'s was split before it).
      4. Order within a file: CLAUDE.md's conventions.
      5. Copy-paste (15e721bc): jscpd over every file, whatever its
         size; 339 clones down to 5 (6916de2a). Shared code went to the
         SDK, `crates/manager`, `crates/arr-client` and new crates
         (`palantarr-media-server`, `-catalogue`, `-downloader`,
         `-comic-series`, `-identify-hints`, `-demo-catalogue`).
      - Found on the way: a plugin screen's PUT was sent as GET, so
        Notifications' preferences and Activity's retention rules never
        saved (c83eb078: refused now, and both use POST).
      - To review with the owner: the behaviour changes and oddities
        in "Other items", 2026-12-06.

## Reviews (2026-12-03)

Five reviews of `main` at a21eba6 and 8ed2135: security, twelve-factor, a
general DRY/KISS/TDD sweep, the managers' research, and a repo review
agreed with the owner. Each finding names
its place; a behaviour fix starts as a failing test (principle 8).

164. **The in-app plugin host trusts what a plugin declares.** Security
     review. All in `crates/server/src/plugin_host.rs`:
     - A plugin's own setting *defaults* count as admin-configured outbound
       hosts (:1071-1099): a default of `http://127.0.0.1:8080` reaches the
       app port and claims any user with `X-Auth-Request-Email`.
     - `Resolved::from_env` runs in the server and hands the guest what it
       finds (:1071, sdk `settings.rs:246`): a plugin `secret` with setting
       `key` gets `PALANTARR_SECRET_KEY`; `plugin`/`token` gets the plugin
       token.
     - Loopback and IP checks parse with `str::parse::<IpAddr>` (:269,
       :974), so `2130706433` or `127.1` pass and reqwest connects to them
       unvetted.
     - **Decision:** only Env and Stored sources are admin-configured; the
       guest's environment namespace can't meet palantarr's own, and ids
       that would are refused; hosts are judged as `url::Host`, vetted in
       one connector.
     - **Done** (962c84f; [Security](administering/security.md)):
       admin hosts come from stored values only (`admin_hosts`); a hosted
       plugin resolves from stored values and defaults, never the server's
       environment (`guest_settings`; principle 6: it has none of its
       own); hosts are canonicalised and judged by `url::Host` in the
       rules, the loopback check and `reach`. Each a test that failed on
       the old code.
     - **Also done** (8b0e0a5), from 181: the bridge answers only the
       server, no proxy from the environment, the fuller deny-list.

165. **Security mediums.** Security review; each with the fix it proposes.
     - Forgetting a plugin (`known_plugins.rs:66-69`, and a hosted
       uninstall, `plugin_host.rs:742`) deletes only its row: the next
       registrant of the id gets its approvals, opened secrets and
       storage. Delete grants, settings and data with it, in one
       transaction.
     - The trusted signer `ci.yml@refs/*` (`registry/index.yaml:32`,
       values.yaml, `main.rs:188-193`) accepts branch and same-repo
       pull-request builds, which hold `id-token: write`. Pin to
       `refs/heads/main` and `refs/tags/v*`; the PR build in a job without
       id-token or packages: write.
     - A framed unsigned screen can navigate its own frame away with what
       it read (`frame.js`; the app CSP has no `frame-src`), or use WebRTC.
       `frame-src 'self'` (nginx and Tauri), messages bound to the first
       document by a nonce, the doc corrected.
     - Dataset reads check the user's whole group (`contributions.rs:264`,
       `may_read`), past acts-with scoping: the scoped `may`.
     - `host_install` stores any `approve` list (`api.rs:567-586`), so
       manage_plugins grants every admin permission: refuse it from the
       plugin side, or intersect with the manifest and the caller's own.
     - `compose.auth.yaml` accepts unverified emails for any provider
       (:90), with `admin@example.com` the default admin (:29): off but for
       Dex, and no default admin.
     - Wasm: `StoreLimits` caps memory size only (`plugin_host.rs:1178`):
       set instances, memories, tables, elements, trap on grow failure, and
       a per-plugin limit. No wall-clock deadline (:1208), body cap (:1211)
       or outbound timeouts (:898, `RequestOptions` dropped :956).
     - `server.requireAuth` behind the chart's nginx Ingress without chart
       auth strips no user headers (ingress.yaml:20-26): strip whenever
       requireAuth, and in the web pod's nginx unless the login set them.
     - Signed trust is written for an id before its pod registers
       (`k8s_installer.rs:197-204`), and every pod shares the token
       (suspected race): bind the trust row to the expected Service URL or
       digest.
     - Plugin docs inject attributes through nested image-in-link markdown
       (`markdown.js:57-64`; `safeUrl` returns the raw URL; the docs pane
       uses `innerHTML`): `style` passes, so UI redress from any plugin,
       stored XSS where the app runs without its CSP. One pass with
       placeholders or DOM nodes; `safeUrl` re-escapes.
     - `cargo audit`: no vulnerabilities; `instant` and `proc-macro-error`
       unmaintained, glib 0.18.5 unsound (desktop only), pin-project-lite
       0.2.18 yanked.
     - **Done** (a499c93; [Security](administering/security.md)), but
       the Compose bullet (Order step 8), each with a test that failed first:
       - Forgetting a plugin deletes its approvals, settings, secrets, data,
         trust and job history in one transaction.
       - palantarr's signer is `ci.yml@refs/{heads/main,tags/v*}`
         (identities take `{a,b}`; the admission regex the same); images
         and Wasm components build in `images.yml`, called with no write
         rights for a pull request.
       - The app frames only its own documents (`frame-src 'self'`, nginx and
         Tauri); frame messages carry a nonce. WebRTC isn't covered by any
         policy, documented.
       - A plugin acting for a user reads with its scoped permissions
         (`may_read` is gone; Reports asks for `acts-with.manage_plugins`
         to show admins theirs); an approver approves only an `acts-with`
         they hold, at install and after.
       - Wasm: instances, tables, memories and elements capped, trap on grow
         failure; a 60 s wall-clock deadline per call (`504`), 16 calls at
         once per plugin, answers capped at 128 MiB, a 10 s connect timeout
         and the guest's first-byte timeout honoured.
       - nginx clears user headers when no login sets them (the chart's or an
         `auth-url` of the operator's).
       - The installer binds an id to its pod's Service URL at install.
       - Markdown holds rendered HTML aside; `safeUrl` re-escapes.
       - pin-project-lite 0.2.19. `instant` (wstd's futures-lite 1, latest
         wstd) and `proc-macro-error`/glib (Tauri's GTK 0.18, Linux desktop)
         wait on upstream; transitive, so not ours to ignore.
     - **Done** (c674f87): `compose.auth.yaml` trusts only verified emails
       (Dex marks its own accounts verified) and names no admin: the first
       to sign in is, unless `PALANTARR_ADMINS` says.

166. **Twelve-factor, third pass** (8ed2135). 102-113 and 115 hold.
     - 114 is marked Done without a snapshot before migrating, a rollback
       in the docs, or a copy of the database a restore replaces. **Won't
       do** (owner, 2026-12-04): greenfield, nothing is released, no
       migrations or rollback machinery.
     - A released `compose.yaml` is pinned by digest, so the documented
       `docker compose pull && up -d` never upgrades it.
     - `pin-digests.mjs` drops `PALANTARR_SERVER_IMAGE` (from 117): a
       released Compose can't run the lean server.
     - Releases attach no `compose.auth.yaml`, `compose.media.yaml` or
       their config files: released Compose has no login.
     - `backup -` and `restore -` hold the whole database in memory, inside
       the server's limit (256Mi since every plugin together took it past 128Mi; unverified).
     - A release doesn't wait for compose-stack; CI doesn't assert the
       chart; the two stack checks assert different things; neither
       restores.
     - 116 is partial: a plugin can be missing for 30 s after a server
       restart, and merged views don't report it.
     - The released chart names images by tag, not digest.
     - Admin docs: no pre-upgrade check on Kubernetes; kubectl lines
       hard-code the release name; no backup for the secret-key volume.
     - **Done** (c674f87), the released-Compose bullets: a release
       ships `palantarr-compose.tar.gz` (`compose.yaml` and `.env.example`
       pinned, both overlays, their config), after `compose-stack` passes;
       an upgrade unpacks the next release's ([Docker](administering/docker.md)).
       The pinned server image stays a choice (`PALANTARR_SERVER_IMAGE`, its
       default pinned), and `.env.example`'s lean image is pinned too.
       `compose-stack` restores a backup, and its health check no longer
       reads "unhealthy" as healthy: the plugin store's image never was (its
       binary refused `--healthcheck`), fixed.
     - **Done** (4c4509b, 0eea568, 20f0435, 78f2678, 078639a), the rest:
       `backup -` and `restore -` stream; the store keeps each known
       plugin's last manifest, merged views list one that isn't registered,
       and a starting server asks known plugins to register
       (`POST /v1/registration`, keyless, at most once a second); a
       release's charts hold their images' digests (`image.digests`, used
       while `tag` is unset); CI's `chart-stack` runs `verify` on the
       commit's images before a release, and `verify` restores a backup
       as compose-stack does (the two still differ in scope: one stack has
       more plugins); the Kubernetes docs find the server by release
       label, back up its key Secret, and check a backup with the new image.
       [Kubernetes](administering/kubernetes.md#storage-and-upgrades)

167. **The managers miss events.** Managers' research.
     - palantarr-movies never recovers or blocklists: `on_event_with`
       routes `download.failed`/`stalled` to `recover()` (`lib.rs:1241`),
       but the manifest subscribes only to `download.completed` (:771) and
       the server delivers only what's subscribed (`events.rs:145`). The
       test calls the handler directly (`integration.rs:627`). TV and Games
       have no failure handling.
     - **Decision** (from the managers' gap assessment): a plugin's event
       handling is tested by delivering events through a server (the
       in-memory one, or `tests/stack`), so the manifest's subscriptions
       are part of what's tested; a test that calls a handler directly
       can't mark an item Done.
     - Movies and Games skip a download that finishes as a folder
       (`is_file()`, movies :1247, games :1385) until the 15-minute scan;
       TV handles folders.
     - palantarr-wanted: a subscription removed from settings keeps
       grabbing (`lib.rs:229-235`); a wish can't be removed; a failed
       download leaves it "downloading"; a subscription of the same title
       overwrites a wish (one slug id, :70).
     - Nothing subscribes to `problem.reported` (requests :1225).
     - `rss_sync` drops indexer failures (`crates/manager/src/lib.rs:518`,
       principle 3).
     - sabnzbd builds `download.stalled` by hand (:687): it has no typed
       payload. `Release::protocol_tag` never yields the yt-dlp tag and
       falls back to the URL scheme (sdk `payloads.rs:139-151`).
     - radarr, sonarr and lidarr's docs name `media.problem_reported`,
       which nothing emits; qBittorrent's list the old payload.
       `payloads.rs:241` says `queue.remove` for `download.remove`, missing
       from the payload table.
     - CLAUDE.md principles 2 and 9 cite `Capability::Unknown` and
       `Capability::Artwork`, removed in 0464307.
     - The conformance check runs in CI against the Python example only,
       without `--key`, covering calendar, library and search.
     - **Done** (3c24eb5, 1ba05cb), tested through a server
       (`tests/managers/tests/managers_recover.rs`, `managers_import.rs`): Movies,
       TV and Games subscribe to failed and stalled downloads, blocklist the
       release and search again (`Grabs`, `Collection::went_wrong` in
       `crates/manager`); a download that finishes as a folder is imported
       (`downloaded`, shared with TV). palantarr-wanted: a failed download
       makes a wish wanted again (`tests/managers/tests/wanted.rs`), a wish can
       be removed (`media.remove`), a subscription out of the settings is
       forgotten; wishes and subscriptions already kept apart by id. The
       docs and CLAUDE.md corrected (e72e8d7). Notifications sends a
       reported problem to admins (`tests/stack/tests/notifications.rs`);
       `RssSyncSummary` keeps the indexers' failures; sabnzbd's stalled event
       is a `Download`; `protocol_tag` keeps a named protocol;
       `DownloadRemoveRequest` in the table; conformance checks the brokered
       services' shapes and runs keyed against the real plugins
       (`tests/stack/tests/contract.rs`). A manager built to wasm recovers
       from a failed download too; only imports need the filesystem.

168. **Failures that read as success.** General review (TDD).
     - prowlarr reads indexer status with `unwrap_or_default()`, so a
       failure reads "All healthy" (`lib.rs:318,334,368`).
     - The SDK's `JobQueue` ignores failed saves and deletes
       (`downloads.rs:181,194`): removed jobs return, progress regresses.
     - TV and Games drop import errors (tv `lib.rs:1470`, :1075, :2028;
       games :1408); Movies propagates them.
     - Manager history ids `{millis}-{slug}` collide within a millisecond
       (`crates/manager/src/lib.rs:98,109`); tests hide it with sleeps.
     - llm: a failed usage read resets the day's token budget (:245-247).
     - notifications: a failed digest put counts as queued (:331), a failed
       delete resends (:419), a failed preference list routes nobody
       (:299).
     - The k8s installer drops `record_plugin_signature`
       (`k8s_installer.rs:197-204`); uninstall ignores a failed wasm
       `remove_file` (`plugin_host.rs:742-747`), so it returns on restart.
     - dashboard `.ok()`s a tile's broker failure instead of reporting it
       (:276, principle 3); the requests UI shows a failed load as empty
       (`requests.js:77-85`).
     - `the_store_refuses_what_it_cant_take` (`tests/plugin_store.rs:160`)
       failed once in a full run on Windows: sending a 2 MiB body the
       server refuses with 413 before reading it can end in a connection
       reset, so `send().unwrap()` panics; alone it passes.
     - `artwork_sources_are_asked_at_once` asserts wall-clock time
       (`artwork_and_merging.rs:462,481`): use a barrier.
     - palantarr-requests' `VIEW_ROUTE` still says `plugin=requests`
       (:46): its Home links are dead; demo fixtures use the old id, and
       `demoGet` answers `{}` for a missing fixture (`api.js:141,152`).
     - The demo fixtures test compares no item-level fields; `api.js`
       answers six demo calls inline.
     - **Done** (e5bd475, b5bc265): prowlarr fails on an unread indexer
       status; `JobQueue::save` and `delete` return errors, a job kept when
       its delete fails; TV and Games return an event's import error, and
       every manager's scan lists the downloads that matched and failed
       (`ScanSummary::failures`); history ids are unique within a
       millisecond; llm's `spend` never writes over a count it couldn't
       read; notifications fails on unread preferences or an unqueued
       digest, and a flush says what it sent and couldn't clear. The SDK's
       `FakeServer::fail_store_writes` tests it. The k8s installer
       fails when it can't record a signature (untested: the store has no
       failure hook); a wasm uninstall says what it left, which returns on
       restart (`tests/stack/tests/wasm_host.rs`); dashboard reports the
       broker's failure beside the board; the requests UI says what didn't
       load. The store refuses an oversized body by its declared size
       (tower-http's limit), so its test sends none; the artwork test meets
       at a barrier. Requests' view route and its demo fixtures use its id;
       the demo fails for a missing fixture, its six inline answers are
       fixtures, and its fixtures test holds item-level fields.
     - **Reopened** (general review, 2026-12-04): P3, the demo fixtures in 188.

169. **The contract, unevenly kept.** General review.
     - palantarr-movies and -tv lack `problem.report`, which radarr and
       sonarr offer (principle 11); readarr lacks it and `lookup`.
     - readarr, komga and kavita carry no `external_ids`; scheme names
       ("comicvine") are bare literals in three plugins: SDK constants.
     - yt-dlp and youtube share one routing tag; download clients spell
       protocol tags as literals.
     - `frontends.rs:655-670` grants API access by plugin id ("search",
       "reports"): grant by `View::reads` only.
     - palantarr-movies takes any all-digit catalogue id for TMDB
       (:987-988); reason strings name TMDB and IGDB.
     - Outside tools named in the core: desktop `embedded.rs:277-285`
       seals `radarr:apiKey`; `library_page.rs:339,418` and sdk
       `events.rs:249` use real titles. In generic plugins: requests'
       `radarr-hd` (:1834-1901), dashboard's "e.g. Jellyfin" (:298),
       activity/notifications/opds tests, llm `redact.rs`. A CI check
       holds both.
     - web `home.js` and `api.js` hard-code the `reports` plugin: a
       contract field for widget parameter options. The main chart
       (`plugins.yaml:9,60-64`) and desktop (`embedded.rs:37`) name the
       `registry` plugin and inject its setting.
     - **Done** (76224fb): Movies and TV offer `problem.report` through one
       `crates/manager` helper (search again; TV the reported season),
       Readarr `problem.report` and `lookup` (library titles). Readarr
       (Goodreads, Hardcover), Komga (its links) and Kavita carry
       `external_ids`; SDK `scheme` and `protocol` constants replace the
       literals, and `media-page` tags the page downloaders. Movies takes
       no bare digits for a catalogue id. Frontend grants were already
       `View::reads` (eb18f2a). Fixtures say made-up names, and
       `outside-names.mjs` (CI) holds the core and generic plugins to it.
       `WidgetParam::options_from` and `required`, `ParamOption::group`
       replace Home's reports special case, and demo POSTs answer from
       recorded calls. The store is `always: true` in the index, written
       into the chart's `plugins.run` and the desktop's `ALWAYS`; the
       chart's `plugins.env` sets any plugin's environment by id.
     - **Reopened** (general review, 2026-12-04): X1, X5, X6 in 188.

170. **Two copies.** General review (DRY).
     - desktop `embedded.rs:183-190` builds the server's state itself: no
       trusted signers, `recall_plugin_urls` or `check_startup`. One
       `start::state_from_env`.
     - The plugin pod is written three times (`k8s_installer.rs:303-366`,
       the plugin chart, the main chart's `plugins.yaml`); the installer's
       lacks probes, NetworkPolicy, OTel and resources.
     - `compose.media.yaml` mounts `/media` into API-only wrappers and
       leaves out movies, tv, games, http-download and nfo;
       `PALANTARR_MEDIA_DIR` is read by nothing. Generate it from
       `mediaStorage`.
     - qbittorrent's and sabnzbd's health loops have diverged.
     - Media-server asset code five times (komga, abs, jellyfin, plex,
       kavita); plex and kavita skip the id-segment check.
     - web `mySettings` read-modify-write six times, losing updates.
     - `registry.live().find(id)` 17 times in the server;
       `all_plugin_trust().unwrap_or_default()` four.
     - radarr's and sonarr's `artwork_resolve_with` are one function; the
       media-type check six times beside SDK `wants`/`wants_media`.
     - Dead code (app.js `fetchCalendar`/`RANGES`, tv `recycled_files`,
       demo licence fields); three byte formatters, two write probes, six
       hex encoders, the external-id order three times.
     - palantarr.sh keeps three plugin lists and four per-tool wiring
       blocks; Cargo.toml's `members` and `default-members` are two hand
       lists.
     - app.js `checkServer` fetches past `api.js`.
     - Plugin README settings tables are hand copies of the manifests:
       generate them. Two scripts write the demo plugin docs.
     - `request_status` asked per item in wanted, movies and games: list
       once, shared (closes 163's copy).
     - The managers' remaining copies: catalogue merge, `queue_from`, the
       request handler and profile lookup (Movies :91-101, TV :119-127),
       into `crates/manager`.
     - 20 integrations repeat the same `self.x_with(&Config::now()?, …)`
       delegation and `check` match: an SDK helper. 47 hand-written
       `Field { … }` literals beside the SDK's builder.
     - `percent_decode` and `hex_val` in http-directory and http-download
       (the encoder was unified in 5f65757); http-directory's `request_on`
       rebuilds `manager::hand_off` with raw JSON (:852-879).
     - Two `Upstream` test servers: `crates/corpus` (hand-parsed HTTP/1, no
       chunked bodies) and sdk `testing.rs` (axum).
     - **Done** (398dd0e, 9016823, 2e5e7fd, 5406e13, 7326e8d, 573b569,
       4c865ab, e878019, 17ff75d, f2e0f3c, 2173dee, cc7c8a7), every bullet.
       The demo licences are shown, not deleted; the per-call
       `self.x_with(&Config::now()?, …)` lines stay (one line each, the
       settings read per call), only the `check` arm is shared; the three
       external-id orders differ by purpose and stay three.
     - **Reopened** (general review, 2026-12-04): D6, X3, X4 in 188.

171. **Docs that drift.** General review.
     - ROADMAP Now/Next and this Order cited Done items: a check.
     - configuration.md lacks `PALANTARR_UI_HOST`, `APP_NAME`/`APP_LOGO`,
       `PLUGIN_ID`/`NAME`: a test that every variable read is documented.
       Env tables restated in docker.md and monitoring.md; the login table
       lacks five OIDC variables.
     - architecture.md's repo layout is stale: generate and check it.
     - plugin-api-and-policies.md misses five plugin-port routes: a test
       against `plugin_router`.
     - The doc-links check misses docs absent from the README index.
     - dev-loop.md:104-112 says the desktop app has no embedded server.
     - "Settings → Artwork" is now Providers (also in server-api.md).
     - Heartbeat intervals in three docs; PROJECT_STATUS repeats plugin
       docs with counts that go stale; `crap.sh` undocumented.
     - **Done** (3fa008f, 3ba5d9f, cf6b4c3, 449d711, abef48b), every
       bullet, each drift a CI check in `.github/scripts`:
       `check-config-docs` (every variable read, by component),
       `check-plugin-api-docs` (every plugin-port route), the link check's
       README index, `check-planning` (no done item in the Order or the
       Roadmap's Now and Later) and `repo-layout --check` (the layout,
       generated from the crates' descriptions). Telemetry variables are
       [Configuration](administering/configuration.md)'s alone; the
       heartbeat's timings the plugin overview's; PROJECT_STATUS had no
       counts left.
     - **Reopened** (general review, 2026-12-04): D7 in 188.

172. **Slow paths.** General review.
     - plex, jellyfin, radarr and sonarr read the whole library per artwork
       request, cached 60 s: one map per call, a longer TTL.
     - tmdb resolves artwork per item, `/find` uncached, seasons one at a
       time (:914-937, 616-620): a cold page passes the 15 s timeout. Its
       discover lists run one after another, and one failure drops all.
     - The Doctor runs every check, upstream pings included, per 45 s poll
       per tab; Home asks twice. Boot asks `/settings` ~7 times and `/me`
       up to 6. Cache and coalesce.
     - radarr, sonarr and lidarr fetch the library to find one title: use
       `?tmdbId=`/`?tvdbId=`/`?mbId=`.
     - dashboard pings tiles one by one at 12 s each (:215-243). plex asks
       its machine id every call.
     - games hand-writes CRC32/SHA1 and reads whole ROMs with blocking
       `std::fs`: stream through crc32fast/sha1 in `spawn_blocking`.
     - CI: no concurrency cancel or docs-only filter; the wasm server image
       recompiles wasmtime (chef cook lacks `--features plugin-host`);
       ~60 per-component cache scopes evict workspace-deps.
     - **Done** (6811533, c0d4ba9, 0cedfb2, 64e5599, 974c456, a99a22c,
       4044662), every bullet: Games streams crc32fast/sha1 in
       `spawn_blocking`; the SDK's `ByExternalId` makes an artwork lookup
       one map read, and references last 15 minutes (a source's event drops
       its own); TMDB asks up to eight at once, remembers `find`, and a
       failing discover list leaves the others; plugins' own Doctor checks
       answer once a minute (`?fresh=true` asks again), the settings store
       keeps what it read and the same GET under way is shared (boot: one
       `/settings`, one `/me`, from six each); Radarr, Sonarr and Lidarr
       ask `?tmdbId=`/`?tvdbId=`/`?mbId=` (corpora re-recorded); the
       dashboard pings at once and Plex keeps its machine id; CI cancels
       superseded runs, skips the Rust for docs-only changes, cooks the
       plugin host's dependencies, and drops the per-component cache scopes.
       [Plugin checks](developing/plugins/settings-and-storage.md#checks)

173. **Simpler and safer by removal.** General review (KISS).
     - The chart makes no plugin token by default; Compose always has one.
       Generate it by lookup, like the sealing key.
     - Compose lacks `read_only`, `cap_drop`, `no-new-privileges` and
       limits; the web image has no HEALTHCHECK.
     - Key-file migration shims (desktop `OLD_KEY_FILE`,
       `KeyOrigin::MovedFromData`): greenfield, delete.
     - `OTEL_SERVICE_NAME` overrides break the dashboard query (the plugin
       chart uses the release name): drop them.
     - **Done** (c674f87), the Compose bullet: every container is
       read-only, drops every capability, gains no privileges and has the
       chart's memory limit (`check-compose.sh` asserts it of every service
       and overlay), the login proxy on the web app's unprivileged nginx; the
       web image has a HEALTHCHECK, and every image is held to having one.
     - **Done** (88462c1, f14f3c6), every bullet: the chart makes the
       plugin token by lookup and keeps it (secretBootstrap or
       `existingSecret` under `helm template`, where the references are
       optional); no chart or Compose file sets `OTEL_SERVICE_NAME`; the
       desktop's old key name and the key file's move from beside the data
       are gone (`adopt_key` re-seals from a key beside the data whenever
       one is given). [Kubernetes](administering/kubernetes.md)

174. **Release quality is written twice.** Repo review, agreed by the owner. `plugins/movies/src/quality.rs`
     and `plugins/tv/src/quality.rs` each have their own profiles, profile
     setting parser, quality ranking and release scoring, and they already
     differ (one ranks a label, the other a parsed quality). Two copies is
     duplication.
     - **Decision:** a `quality` capability plugin: profiles configured
       there (allowed qualities, cutoff, preferred and rejected words,
       per-media-type extras such as season packs), and scoring, ranking
       and cutoff answered over the broker. `movies`, `tv` and `games` ask
       it and keep none of their own. Its rules are a corpus (a parsed
       release, a profile, the expected score or rejection), shared by
       every caller.
     - **Done** (91b879d): `palantarr-quality` offers `release.score`
       (`ReleaseScoreRequest` → `ReleaseScores`): profiles (HD, Ultra HD,
       Games, Any by default) found by id, name or what another manager's
       name suggests; each release accepted or refused with its score and
       reasons, a season pack judged by the parts it brings, and whether
       what's on hand meets the cutoff. Its rules are
       `plugins/palantarr-quality/tests/cases.json`. A release's quality
       is `palantarr-titles`' (`quality.rs`). Movies, TV and Games ask it
       through `palantarr_manager::Judge` and keep no profiles, ranking or
       preferences of their own (Games' regions and refused terms are its
       `games` profile); `palantarr_manager::testing` stands in for it in
       their tests, and the stack tests run the real one.

175. **The library fan-out at scale.** Repo review, agreed by the owner. Builds on the "Library paging in the
     contract" note (Other items): the server needs whole libraries to merge
     by `external_ids`, apply policies and count facets, so plugin pages
     stay out. What's left is the cost and the resilience of fetching them.
     - **Decision:** measure first, with a large generated library fixture
       (tens of thousands of items across several plugins) in the server's
       tests. Then: conditional fetches (`ETag` / `If-None-Match`, a 304 for
       an unchanged library); stale-while-revalidate, so a lapsed entry is
       served while it refreshes; the last good library served, marked
       stale beside the results, when a plugin times out or fails, instead
       of the plugin dropping out of the page; and a cache lifetime a plugin
       can declare for a library that changes rarely. 71 and 72 first.
     - **Done** (8ba5052): measured (`crates/server/tests/library_at_scale.rs`):
       25,000 items merged from 40,000 across four plugins took 0.28 s
       for the summary with the fetches, then 0.38 s for the library and
       0.15 s for a page from the cache (debug build), so merging stays
       as it is. A capability answer carries an `ETag` (both runtimes),
       and a kept library is refreshed with `If-None-Match` (`304` keeps
       it). Past its lifetime it is served while it refreshes behind;
       while its plugin fails, as its last good answer for `STALE_FOR`,
       the `Failure` marked `stale` (the library page says so). An
       offer's `cache_secs` sets the lifetime, for request statuses too.

176. **Native managers read every record to answer anything.** Repo review, agreed by the owner. Plugin
     storage is SQLite (`plugin_data`, one row per document, the document
     as JSON), but the store API only gets a key or lists a collection in
     pages, so `tv`'s `list_series` reads every series into memory on each
     call and filters there; `movies` and `games` likewise.
     - **Decision:** additive `v1` queries on plugin storage: filter and
       sort on JSON fields (SQLite's JSON functions), count, and project
       fields, with indexes a plugin declares on a collection (expression
       indexes over `json_extract`). Managers move their listings and
       lookups onto queries.
     - **Done** (63b44fb): `POST` on a collection is a query (`DocQuery` →
       `QueryPage`): `all` and `any` filters (`eq`, `ne`, `lt`…`gte`,
       `in`, `has`, `contains`) on dotted fields, sorts, `fields`,
       `offset` and `limit` (0 counts), in SQLite's JSON functions. A
       manifest's `store_indexes` become partial expression indexes when
       the plugin registers. `palantarr_sdk::store_query` says the same in
       Rust: the test server answers with it, and the store is held to it
       over a corpus. Movies, TV and Games query for what's wanted, coming,
       monitored, dated, fetching a release or matching a search, and count
       instead of listing; a full read is left where every record is the
       answer (the library-scan and import matching, the dashboards'
       totals, the TV series listing).

177. **The default Compose file serves two audiences.** Repo review, agreed by the owner. `compose.yaml` is
     meant for a homelab, but carries development defaults: the plugin
     token falls back to `local-dev-only`, images follow `:main`, login is
     a separate overlay (`compose.auth.yaml`), and without it the one
     `default` user is admin with the web port published on every
     interface.
     - **Decision:** `compose.yaml` is the homelab install: the plugin token
       required (`${PALANTARR_PLUGIN_TOKEN:?}`), a release tag, and login on
       by default (the overlay folded in), or, without login, the port
       published on `127.0.0.1` only. Development defaults move to a
       `compose.dev.yaml` overlay. `.env.example` and
       [Docker](administering/docker.md) follow.
     - **Done** (c674f87, Order step 8): the token was already made on first
       boot and shared with plugins (96caef6), never a known value, and
       without login everything listens on `127.0.0.1` (the decision's
       second branch). Images follow no tag by default: `PALANTARR_TAG` is
       required (`.env.example` sets `main`), and a release's files name
       digests. `compose.dev.yaml` holds the local Grafana (`otel-lgtm`,
       the `observability` profile before).

178. **No wording that ranks palantarr over other tools.** Repo review, agreed by the owner. palantarr is an
     experimental alternative, and its integrations exist because the tools
     they wrap are what people rely on. Today some text reads as replacing
     them: this file's "This is how the *arr apps are replaced", "wrap then
     replace", "nothing to unseat" and the "Migration off `*arr` apps"
     heading (items 41 and 64; 41 also names an assistant memory note); `plugins/tv/docs/README.md`'s "move off Sonarr"; "portal-grade"
     and "parity" in [Project status](PROJECT_STATUS.md), the
     [Roadmap](ROADMAP.md) and item 59; and the README's "each one rebuilds
     the same basics".
     - **Decision:** describe what palantarr does and how, never as better
       than or replacing another tool; importers are described as importing.
       [Scope](SCOPE.md)'s tone (the *arr apps are "the reference for how
       each media type behaves") is the model. Shipped text is reworded,
       this file included; decisions keep their substance.
     - **Done** (4c059e4): the README, [Roadmap](ROADMAP.md), [Project
       status](PROJECT_STATUS.md) and this file reworded.

179. **Project status claims more than it shows, and goes stale.** Repo review, agreed by the owner.
     [Project status](PROJECT_STATUS.md) lists features as "what works
     today" with counts and lists of upstream tools that drift, while main's
     CI and some live-container tests fail and nothing has run against a
     large real library.
     - **Decision:** say what each feature is and how it is checked, not how
       good it is: link each to its tests (unit, corpus, the server's merge
       tests, live-container tests, `verify`), so its state is read from CI
       and never written down. No counts, no lists of tools that the
       registry already holds, no grading adjectives. A short note says
       palantarr is experimental and has not been run against large real
       libraries.
     - **Done** (4c059e4; [Project status](PROJECT_STATUS.md)): each
       feature links its tests; the counts and grading went.

180. **The managers' loop and the contract, still open.** Managers'
     research; proposals, not yet decided but the first two.
     - **Decision** (owner, 2026-12-04): the first two are written once in
       `crates/manager`, for every manager, as part of 167. **Done** (3c24eb5, 1ba05cb, as 167).
     - Failed downloads handled in `crates/manager` for every manager
       (subscribed, tested through the server), a blocklist per item, a
       search again, a hand-blocklist action; `download.stalled` typed.
       Movies' part is 167. **Done** (3c24eb5, 1ba05cb, 167's note): `Collection::went_wrong`, tested through a server; the hand blocklist is `POST blocklist` (its e2e still `fixme`).
     - Folder imports on the event, one function in `crates/manager` (167). **Done** (3c24eb5, 1ba05cb): `downloaded`, shared.
     - Manual grab in TV and Games, from Movies' `releases`/`grab`.
     - **Done** (bd1466a), the manual grab bullet: one implementation in
       `crates/manager` (`releases`), screen included; TV picks a season
       or an episode. ([TV](../plugins/palantarr-tv/docs/README.md#picking-a-release))
     - Two copies left by it: Games' automatic search hands off and
       records history itself, and TV's season search runs its own loop;
       both through `releases`' grab.
     - **Done** (b9dae84), the two copies bullet: Movies', Games' and
       TV's searches and feeds grab through `releases` (`grab_best`), as
       a pick does; a grab's history reads the same in each.
     - Manual import of unmatched files.
     - **Done** (5b83768, 8f0f0a2), the manual import bullet: the
       Inbox lists an unsorted folder's files with every identifier's
       candidates and their evidence; a person picks one, handed to that
       manager's `download.import` as `identified`, which Movies, TV and
       Comics file as picked. ([Inbox](../plugins/inbox/docs/README.md))
       **Done** (f268f80c), a manager's own unmatched files: a scan's new
       file read below 60 or as another title waits in the Inbox, asked
       once while unchanged (`palantarr_manager::scan_files`).
       **Done** (1852258), TV's placement review: the assistant's
       confident placings wait in the Inbox, its pick filed there.
       **Done** (42b6afb6), a title picked that isn't among the
       candidates: the Inbox searches a catalogue for any type something
       imports, and a result is imported as picked.
     - User-defined profiles: custom formats (terms, scores), release and
       delay profiles, language; remote path mappings, seed goals.
     - **Done** (073b330, 57ee1c5, 2a12f1a, 47b3374), the profiles bullet
       but its last two: Palantarr Quality's custom formats (terms: words,
       patterns, parsed fields), scored per profile with a minimum and an
       upgrade-until score (`release.score`'s `have_release`, sent by
       `crates/manager`); required and rejected terms; wanted languages;
       a delay after a release is published, judged in the verdict.
       ([Quality](../plugins/palantarr-quality/docs/README.md#custom-formats))
     - **Done** (8cdefc6f, [Storage](administering/storage.md#seed-goals)):
       seed goals, the indexer's (Torznab's) else the managers'
       `seedRatio`/`seedMinutes`, set by qBittorrent on add.
       **Done** (5a9d37f0, [Storage](administering/storage.md)): remote
       path mappings, `remotePathMappings` read once in `crates/manager`
       where a finished download's path is first read. **Done** (a57dc41f, [Quality](../plugins/palantarr-quality/docs/README.md)):
       delay per protocol (and a preferred protocol), and global release
       terms.
     - Games' loop: RSS sync, cutoff, `library.import`.
     - **Done** (7f1152a, 00ff89b), the Games' loop bullet: as Movies',
       through `crates/manager` (`Graded`, `Collection::rss_sync`,
       `import_asked`), Movies and TV moved onto it.
       ([Games](../plugins/palantarr-games/docs/README.md#importing-another-managers-games))
     - Readers refresh on `media.available`: Kavita, Komga,
       Audiobookshelf, Navidrome.
     - **Done** (27159b0), the readers bullet: each rescans the library
       holding the title (`mediaRoot`), or every one of its type;
       Navidrome scans everything, its API having no narrower scan. The
       glue is the SDK's (`PluginEvent::arrived`,
       `events::libraries_holding`). ([Komga](../plugins/komga-integration/docs/README.md#new-titles))
     - The contract: release provenance on `ItemFile`; `available_variants`
       filled by managers and wrappers, `files` by TV, file kinds by Games;
       `llm` typed.
     - **Done** (a7637cfb, edfb4bfe, 4f98d93f, df8aedbb, e82a808d), the
       contract bullet: `ItemFile.release` (`FileRelease`: name, indexer,
       quality, grabbed and imported times), kept by the native managers
       from grab to import and read from Radarr's file; Radarr's files
       carry their variant and fill `available_variants`; TV lists each
       file with its episodes; a game's file says patch, update, DLC or
       manual; `LlmRequest` / `LlmAnswer`, held by conformance.
       ([Contract](developing/plugins/contract.md#items-and-fields))
       Left: `available_variants` for the native managers (they declare
       no variants; which profile is which variant is undecided); files
       and provenance from the other wrappers. **Done** (a7637cfb, provenance in
       the UI): an item's Files list says each file's release.
       **Done** (8a3c96d4, 281f0d3d, [Movies](../plugins/palantarr-movies/docs/README.md)),
       the native managers' variants: assumed as Radarr's, an instance's
       `variant` setting (`palantarr_sdk::variant`, Radarr on it too)
       tagging every title, on hand when the title is; another variant
       refused; a second variant is a second copy of the plugin. Without
       the setting a request's variant keeps its old meaning (a profile,
       Games' platform); with it, it names the instance only.
       **Done** (34749d16, 703070cf, 060b0182, dac7b1dd, 7c79dd6a, 66448652),
       the wrappers' files: Sonarr (episode files, as `s1e3`), Lidarr,
       Readarr and Kapowarr, through `palantarr_arr_client::files`, Radarr
       on it; release from the file's own scene name, not history (as
       Radarr). In a looked-up item only, not the library (a call per
       title each refresh). Not Mylar3 or Comicarr: their APIs give no
       file. Left: the recorded corpora show no files (the seeds import
       none; a seeded episode file as Bazarr's seed does for Radarr).
       **Done** (c61d165a, 20bb90fa): a looked-up Sonarr series' seasons
       hold their episodes (`s1e3`, as its files name them), built by
       `palantarr_titles::episode`'s helpers, which TV uses too; specials
       show as Season 0.
       **Done** (0612a02c, 2e506209): Sonarr, Lidarr and Chaptarr seeded
       with a file each (generated video, silence, the seed's epub), their
       corpora re-recorded with it. Found by it, open:
       - Sonarr's and Lidarr's item views say a title in the library isn't
         on hand (`series/lookup` answers zero statistics), and a request
         for it says "Already wanted" not "Already in Sonarr".
       - Lidarr calls an artist available with one track of 108 (Sonarr
         says partially), its check written twice (`lib.rs` ~351, ~395).
       - Chaptarr's ebook file is named by its whole path: the author's
         folder is the audiobooks root.
       **Done**, every bullet (4e237ce7, ef14547e, b2f4e164): a title held
       is read as its library has it (`as_held`); `held_status` is
       Sonarr's and Lidarr's one rule; a file is named within the deepest
       of its title's folders (Chaptarr's ebook and audiobook folders).
       Their search results took `available` from the lookup's zeroed
       statistics too: **Done** (a9a15c18 and the next, as held).
     - Wanted hands what it grabbed to whatever imports that media type, or
       says nothing will.
     - **Done** (87e4f22), the Wanted bullet: a finished download it
       started goes once to the `download.import` offerer for its type
       (Movies, TV, Games); managers leave another's download alone on its
       event. With none, the wish and a Doctor check say the file stays
       put. ([Wanted](../plugins/palantarr-wanted/docs/README.md#imports))
     - Conformance against every plugin in CI, with the key, every core
       service (167's last point).
     - **Done** (9b27055), the conformance bullet: every plugin that ships
       (`plugins.sh images`), built, registered with the stand-in and
       checked keyed (`.github/scripts/conformance.sh`, in CI); a wrong
       key refused too; request, request.status, lookup, policy, artwork,
       assets, an event per subscription, `llm` with an empty prompt (its
       shape waits on `llm` typed).
       ([Rust plugins](developing/plugins/rust.md#other-languages))
     - Two lists of plugins: the stack's conformance test
       (`tests/stack/tests/contract.rs`) keeps 13 by hand; drive it
       from `plugins.sh`. And run keyed against a live deployment, the
       check's request and events (an unknown item, empty payloads) could
       act: a notifier might send one.
     - **Done** (1fbdf68, 0ce6c51), the two-lists bullet: the stack's
       test checks every plugin folder with an image but the integrations,
       and fails naming one it doesn't; the request and events are sent
       only with `--writes`, which CI's stand-in runs pass.
       ([Rust plugins](developing/plugins/rust.md#other-languages))
     - Breadth: native managers and catalogues exist for films, TV and
       games only; books, audiobooks, comics and manga are wrapped. After
       a Movies proven in use (the Roadmap's "Now").

181. **Security lows.** Security review (a21eba6); each with its fix.
     **Done**, every bullet (0b9dede to 7797a10;
     [Security](administering/security.md)). Decided along the way: a
     framed screen's app calls come through the shell, so a plugin app
     refuses another site's GET; the Rust base's digest sits beside the
     toolchain in `rust-toolchain.toml`, and no `# syntax` frontend is
     fetched; a 32-character key is hashed (SHA-256) into the key; a
     custom stylesheet's outside fonts are refused by the app's policy.
     - `request_status_from` without a grant skips broker approval
       (`media.rs:820-839`): require an approved need.
     - Registration probes internal hosts and echoes the error
       (`registry.rs:138-172`, `api.rs:496`): a port scanner. Default
       allowlists, a generic error.
     - **Done** (8b0e0a5; [Security](administering/security.md)): the
       in-process Wasm bridge checks `X-Palantarr-Key` (the key the plugin
       was issued, by the SDK's own rule, `sent_by_the_server`, rather than
       a second per-bridge secret).
     - An SDK plugin without `PALANTARR_SERVER_URL` serves every route
       unauthenticated and trusts permission headers (sdk
       `runtime.rs:559-564`, :734): refuse to start, or loopback only.
     - **Done** (8b0e0a5): `HTTP(S)_PROXY` bypassed the address guard
       (confirmed by a test); the guarded client sets `.no_proxy()`.
     - Plugin proxy errors show plugins' internal URLs to users
       (`artwork.rs:188,234`, `plugin_ui.rs:79,169,201`): `without_url()`.
       Also the registry's index errors (security review's L8; 135 capped
       only the size): the store's fallback note names the whole index URL
       (`plugins/registry/src/lib.rs:280`), query and credentials included.
     - Registry icons: any `://…svg` is fetched as an upstream (a blind
       internal GET), a remote index's `file://…svg` is served back
       (`plugins/registry/src/lib.rs:300-324`); sdk `Response::read` is
       unbounded. Icons relative to the index's origin, capped reads.
     - A doc's `needs` gate matches the path byte for byte
       (`plugin_ui.rs:142-147`, suspected): normalise, or enforce in the
       plugin.
     - A kept secret follows a repointed endpoint declared as Text
       (`plugin_settings.rs:244-246`, :362-380): compare every non-secret
       field.
     - Unauthenticated log injection via a registering URL (`api.rs:470`,
       suspected): `one_line`.
     - Without login, any site can fire GETs at plugin apps as the default
       admin (`sites.rs:57-59`, `hosts.rs:53`, `plugin_ui.rs:179-198`;
       suspected, needs side-effecting GETs): refuse cross-site on
       `/plugins/*/app/*`; the contract says app GETs change nothing.
     - The CSRF Origin fallback compares the host only (`sites.rs:34-38`):
       the full origin.
     - Signature reads have no size cap (`signing.rs:321,328`).
     - The installer's pod-spec guard (`rbac.yaml:77-84`) allows secret
       refs, added capabilities, root, host ports and Unconfined seccomp
       (after a server compromise only).
     - The admission policy misses `ephemeralContainers`; its default trust
       list blocks the chart's own oauth2-proxy, Dex and kubectl images.
     - The builder base and `# syntax` frontends aren't pinned by digest,
       against security.md.
     - Info worth acting on: the app CSP has no `default-src`, `style-src`
       or `img-src`; a live plugin's key is compared with
       `!=` (`registry.rs:288`); a 32-character secret key is used without
       a KDF; an existing key file's mode isn't checked; an admin URL
       without a port allows every port; WASI sockets aren't turned off
       explicitly; the ingress namespace (kube-system on k3s) reaches the
       web pod. The e-reader sign-in now treats any 2xx from the login as
       the session (0656422).
     - **Done** (8b0e0a5): `0.0.0.0/8` and `64:ff9b:1::/48` are
       forbidden; `198.18/15` and `240/4` are never public.

182. **Network policies cover ingress only, and nothing tests them.** Chart
     review, agreed by the owner 2026-12-04.
     - No egress rules: every NetworkPolicy is `policyTypes: [Ingress]`
       (both charts), so any pod reaches the whole cluster, other
       namespaces, the LAN and 169.254.169.254. In-process, 164's host
       vetting is the only guard.
     - No namespace default-deny: only pods the chart labels are
       protected; the secret-bootstrap Job, or anything added later, is
       open both ways.
     - Untested: `palantarr.sh` starts minikube on its default CNI unless
       `PALANTARR_MINIKUBE_CNI` is set, which doesn't enforce
       NetworkPolicy; `verify` deploys the policies but never shows they
       hold.
     - 8081 is open to any pod labelled `component: plugin`, which anyone
       who can create pods in the namespace can add: fine if the namespace
       is the trust boundary, documented as one. Also documented: the
       SQLite file on the server's claim is readable by whoever can mount
       it (RBAC, not the chart), and only plugin secrets are sealed;
       encryption at rest is the storage class's.
     - **Decision:**
       - Plugins talk to each other only through the server's broker (8081),
         and plugin ingress admits only the server, so egress limits only a
         plugin's upstreams.
       - Plugin egress, deny by default: DNS, the server's 8081, and the
         public internet (`0.0.0.0/0` and `::/0` minus private,
         link-local and metadata ranges). One optional
         `networkPolicy.upstreams` list (CIDRs or namespace/pod selectors)
         for LAN or in-cluster upstreams. NetworkPolicy can't match
         hostnames, so public-minus-private is the zero-config default.
       - Server egress: DNS, plugin pods, the Kubernetes API when the
         installer is on, the OTLP endpoint, and the public internet for
         registry indexes.
       - A namespace default-deny (both ways), per-component allows on top.
       - Written once, after 170 makes the plugin pod one definition (the
         plugin chart, the main chart's `plugins.yaml`, `k8s_installer.rs`,
         whose copy has no NetworkPolicy today), so installer-made pods get
         the same policy. A registry entry can say its upstream is usually
         local; the store's install snippet then includes `upstreams` with
         a placeholder.
       - In-process mode needs none of this: 164's admin-allowed hosts.
       - Tested: `verify` runs on a CNI that enforces policies (Calico or
         Cilium) and asserts both directions: a fake plugin is refused on
         8080 and can't reach a private address it wasn't given. The
         assertions first, failing on today's chart.
     - **Done** (6676f64, [Kubernetes](administering/kubernetes.md#network-policies)):
       a namespace default-deny, and each component's way out. Plugins
       (the one plugin pod, so installer-made ones too): the server's
       8081, DNS, the public internet, `networkPolicy.upstreams`. The
       server: plugins, DNS, the public internet, `upstreams`, and with
       the installer the Kubernetes API, its addresses looked up at
       install (`networkPolicy.kubernetesApi` where that can't). Web: the
       server (and the login's checks); the login: Dex or its provider;
       the secret bootstrap: the API. The dev collector has its own
       policy and is every release's upstream; an upstream given by
       address is let through. `verify` on Calico asserts both
       directions (a plugin can't reach another namespace or the API, an
       unlabelled pod nothing); they failed on the old chart first. The
       namespace as the trust boundary, the SQLite file and at-rest
       encryption are in [Security](administering/security.md).
       **Done** (cc6648e3): a manifest's `upstream: local`, carried by the
       registry, adds a `networkPolicy.upstreams` placeholder to the
       store's Helm snippet.

183. **Identify, when the media type is known.** Designed with the owner,
     2026-12-04 (review session).
     - Managers offer `identify` (owner: the manager is the library, and
       its librarian); no identifier plugins. The core routes it through
       the broker and never reads it; media types are strings inside it.
     - The type usually comes from the file's history: the request behind
       the grab, the indexer or download-client category, the library
       folder. The call goes to that type's manager, `one` dispatch.
     - Evidence beyond the name, each a small deterministic test, together
       a confidence: the .nfo (IMDb/TVDB links), ffprobe duration against
       the catalogue's runtime, streams (resolution, codec, audio
       languages), folder and siblings, size and bitrate, MKV title tags,
       the OpenSubtitles hash, srrDB, and at search time the indexer's
       attributes (tvdbid, imdbid). Above a threshold the match stands;
       below it `llm` is asked; below that a person reviews it
       (generalising TV's renameAssist and placement review).
     - A known type is strong evidence, not absolute: a mismatch is
       reported ("grabbed as a film, probes as a 22-minute episode"),
       which also checks grabs.
     - Answers are candidates: a media type, an item (external ids), a
       confidence and its evidence; nothing for "not mine". With only a
       filename, "a film, titled from its filename, no catalogue id, low
       confidence" is a valid answer (owner).
     - Identify and import are separate calls on the same manager.
       Identify is pure (cacheable, a data-only corpus); import places
       (naming, upgrade or duplicate, side effects). Identification then
       also serves checking grabs, tagging a media server's files, scans
       and previews.
     - Probing and hashing in a shared crate; a shared facts service only
       if full checksums prove common. ffprobe and the OpenSubtitles hash
       read headers or 64 KB, not the file.
     - Batch calls: many items per call.
     - The corpus format is in the SDK: each manager a per-type corpus
       ("these facts, this claim"); confirmed reviews and LLM answers
       export as cases.
     - Agreed concerns: catalogue rate limits in large scans (batching and
       a catalogue cache from the start); privacy: hashes and filenames
       sent to OpenSubtitles, srrDB or an LLM API are opt-in per signal;
       every payload field optional and additive within v1; it absorbs
       Movies' and TV's parsers (`palantarr-titles`) and must not become
       a third: it builds on that crate's release parsing and the parsed
       release's shape (91b879d), not one of its own.
     - Open (owner: "we'll see"): what is identified, a file or a group
       (season packs, multi-episode files, a film with extras, albums). **Deferred** (assumed): the owner's question, until a group needs it.
     - Movies first, then TV. A capability on existing managers, not a new
       plugin; before the real-library run, so it exercises the final shape.
     - **Done so far:** one parser in `palantarr-titles` (8c5eaee); the
       SDK's `identify` and `IdentifyCase` corpus, Movies (734a299) and
       TV with parts (1389d6c); `.nfo` ids (49761c8); the catalogue,
       asked once per title a call (802f944); `palantarr-probe`, running
       time against the catalogue's (f1ab2aa) and a file's own title
       (9b37f5f). [Movies](../plugins/palantarr-movies/docs/README.md#identifying-files).
     - Imports report what a file disagrees with, in history (assumed:
       reported, not refused). **Done** (2531242f): each disagreement on the import's history entry (`disagrees`), a year read otherwise among them; a type mismatch only where the catalogue has a runtime.
     - At search time an indexer's ids decide, where they share a
       catalogue with the title. Movies' scan identifies new files, TV's new series. **Done** (2531242f): `releases::by_ids`, the indexer's ids before the name's, Movies and TV; scans already identified new files and series.
     - **Then** (5a2064c, 753e7b8, [Movies](../plugins/palantarr-movies/docs/README.md#identifying-files)):
       below 60 `llm` is asked, once a call, its answer held to the
       catalogue (the Archive's `TheGreatTrainRobbery_512kb.mp4`: no year,
       a shared title); the network signals are `identify.hints` (SDK
       `IdentifyHints`, an optional need, so approving it opts in), srrDB
       the first (`srrdb-integration`, recorded).
     - **Done** (67c450a, 37e8b13), the hash lookup bullet:
       OpenSubtitles.org's XML-RPC API is discontinued; the hint uses
       OpenSubtitles.com's REST API (owner supplied a key, 2026-12-04).
       Managers send each readable file's `moviehash` with its name;
       recorded. [OpenSubtitles](../plugins/opensubtitles-integration/docs/README.md).
     - **Done** (b2da1557, f268f80c, 1852258e, [Inbox](../plugins/inbox/docs/README.md)):
       a person below the assistant: what the assistant leaves below 60,
       and TV's placings, wait in the Inbox; its picks export as cases
       (`GET cases`).
     - **Done** in part (1da86e5, [Movies](../plugins/palantarr-movies/docs/README.md#identifying-files)):
       the library scans and imports identify through `identify`'s own
       path, once for all their files (`identify_files`, `doubts`), hints
       and assistant included; an import says the title a file reads as
       when that's another. TV's import weighs only the files it places.
     - Every datapoint, for every media type (owner, 2026-12-05): the
       whole path (each parent directory, not the name and its folder
       alone), names inside archives (a CBZ's folder), embedded metadata
       (ComicInfo, tags), probes, sizes and hashes; shared, in
       `palantarr-titles`, `palantarr-probe` and `crates/manager`.
     - **Done** (62373dd), the datapoints bullet: each folder above a
       file, weighed by nearness, roots excluded (`palantarr_manager::path`,
       Movies, TV and Games); a zip's or cbz's entries and ComicInfo.xml,
       and an MP4's own title, in `palantarr-probe`; Games matches zipped
       ROMs by their inner CRC; identify items carry their size.
       [Movies](../plugins/palantarr-movies/docs/README.md#identifying-files).
     - **Done** (c137d23, [Games](../plugins/palantarr-games/docs/README.md#identifying-files)):
       a RAR's (RAR4, RAR5, cbr) and a 7z's (cb7) entries from their
       headers, and their ComicInfo.xml (a RAR's only when stored: no
       unrar), wherever a zip's are read (Games' ROMs by CRC,
       `palantarr_manager::path`); an audio file's own tags (ID3, Vorbis
       comments, MP4 atoms) and running time, as `palantarr-probe`'s
       `Probe::tags`.
       **Done** (542f3949): ComicInfo read by Comics. Left: audio tags weighed
       by a manager that identifies audio (none yet); a compressed RAR's
       ComicInfo (unrar's licence: the owner's call). **Left as is**
       (2026-12-08, the owner asked for an alternative): only a compressed
       `.cbr`'s ComicInfo is missed; its entries, page count and hash are
       still read. A clean-room, pure-Rust decoder exists: `compcol` (MIT,
       no unsafe, no_std, so Wasm too; RAR5 from public descriptions and
       libarchive's and The Unarchiver's readers). Not `unrar-rs` or
       `weaver-unrar`: ports of RARLAB's code, under its licence.
       **Done** (b42d412f, [Comics](../plugins/palantarr-comics/docs/README.md#identifying-files)):
       a RAR 2.x to 5 ComicInfo unpacked when small; in a solid archive
       when it and everything before it are small. RAR 1.5 isn't (compcol
       has no 1.x decoder). Fixtures made by rar 6.23 in a throwaway
       container, as the earlier ones by rar 6.00: owner to confirm.
     - Games' import identifies nothing (2026-12-07): a download with no
       game of its own is named by its release or file name alone, never
       held to the DATs or matched to a game kept, and no doubt is weighed,
       held for a person or reported, unlike Movies', TV's and Comics'.
       **Done** (f003dda6, f6c7081d, [Games](../plugins/palantarr-games/docs/README.md#identifying-files)):
       a person's pick, else identify's candidate at 60 or more (a DAT
       entry first), else a kept game by hash, id or title and platform,
       else its name; every import weighed and a doubted one held, as
       Movies' and Comics' (`weigh_import`, shared). Assumed: the
       platform is the one identify reads, since a candidate carries none.

184. **Blind identification.** Designed with the owner, 2026-12-04 (review
     session); 183's shape, for files with no history (a manual drop, an
     old library, an unsorted directory).
     - The extension and file type narrow the types cheaply (flac, epub,
       cbz have one each; video is the ambiguous one); the few candidates
       left are asked with `merge`. **Done** (5b83768, 13157976): by extension, then content.
     - A cross-type corpus at the caller ("these facts, this winner"), and
       confidences calibrated across plugins (only blind identification
       compares them); then `llm`, then a person. **Done** (8f0f0a2, 6a70a8bc).
     - With 180's manual import of unmatched files, after Movies is proven
       (depth before breadth).
     - **Done** in part (5b83768, 8f0f0a2, [Inbox](../plugins/inbox/docs/README.md)):
       `identify` offers are tagged with the extensions their manager
       reads; the Inbox asks those of a file's kind (`merge`), ranks every
       candidate together and settles at 60 with no other type within 15,
       else a person; the cross-type corpus runs against the real
       managers. A name and year alone score 55 at a manager, a catalogue
       agreeing 70: a person confirms what no catalogue knows.
       Left: a file's type by its content, not its extension: **Done**
       (13157976, `palantarr_probe::kinds`, its first bytes over a name that
       disagrees); Games
       offering `identify`: **Done** (92434706, a DAT hash first; an
       Inbox pick imported as picked, on its file's platform); `llm` asked across types at the caller: **Done**
       (6a70a8bc, the Inbox asks it to choose among an unsettled file's
       candidates). **Deferred** (assumed): the corpus grown from real
       libraries and the Inbox's exported cases, as they come.

185. **Local, reproducible end-to-end media.** Agreed by the owner,
     2026-12-04 (review session): everything testable locally, without
     stubs. The e2e seeds (`tests/e2e-integration/src/seed.rs`) keep
     pairing real catalogue entries with generated files; real bytes only
     where a test needs them (hashes, fingerprints, streams, downloads),
     and then public-domain or CC.
     - Films: the Blender open movies (CC-BY, on TMDB and IMDb) in their
       official resolutions up to 4K (upgrade paths), Sintel's subtitle
       tracks, their torrents. Public-domain films that share a title
       with a remake, for 183's year disambiguation: Nosferatu (1922),
       A Star Is Born (1937), The Little Shop of Horrors (1960), Night of
       the Living Dead (1968); Metropolis (1927)'s restorations as
       editions. **Done** in part (70bf4dc0): Sintel's trailer in Blender's
       480p, 720p and 1080p files (the films run to hundreds of MB a
       resolution, most now zipped), from a local listing: requested in
       an SD profile, the 480p fetched and imported; the profile raised,
       the 1080p taken in its place, the 480p recycled. Sintel's 1080p
       MKV's ten subtitle tracks probed with their languages from its
       first MiB (`fixtures::Head`) (`open_movies`). Found on the way,
       fixed (541b2e29, 1db60034, 251c779c): Matroska's default language (English) was read as
       none; `sintel_trailer-1080p` kept `-1080p` in its title; a
       download named by its folder's resolved path (Windows' `\\?\`, a
       link followed) was outside `downloadsRoot`. **Done** (bcc0bb90): the
       4K by its headers (4096x1744, read as 2160p), out of Blender's zip;
       the 1080p's pin moved to the Archive's copy, Blender having taken
       its own down. Open: the films whole, and their torrents (0.7 to 5 GB
       each); a real `.srt` tests nothing a written one doesn't.
       Movies shows no subtitle tracks or sidecars (its assets are its
       file alone): **Done** (0c44a508,
       [Movies](../plugins/palantarr-movies/docs/README.md#subtitles)): its
       tracks' languages are its `subtitles` field; sidecars named after it
       are its files and assets, in their name's language, brought with it
       on import (they were left behind), recycled with the file they were
       for (`palantarr-manager`'s `subtitles`). A scanned film is unmonitored, with no way to
       monitor it, so only a requested one is upgraded: **Done** (776cd84c,
       [Movies](administering/managers.md#picking-a-release)):
       Monitor or Unmonitor beside a title's Releases, in every native
       manager; one below its cutoff, monitored, is the wanted search's.
     - TV: Pioneer One (CC, scene-style release names; check TVDB);
       series with only some episodes in the public domain for partial
       seasons. Absolute numbering, daily shows, specials and titles like
       "1923", "9-1-1", "24", "Doctor Who 2005" stay metadata-only.
       **Done** in part (4d5acb2c): Pioneer One's season 1 from TVDB (through
       a Sonarr), its first two episodes on disk, shown 2/6 with the
       other four wanted; the search, from a local listing of VODO's six
       releases (each its file's first MiB, `fixtures::Head`), fetches
       and files only the four (`partial_season`). Found on the way,
       fixed: a season's search, once it had grabbed every missing
       episode, went on to grab those on hand (the missing episodes'
       air dates were still wanted); a grab wrote its own copy of the
       series over imports made meanwhile; episodes imported side by
       side wrote over each other (`Collection::held` now). Series with only
       some episodes in the public domain: **done** (52387e68, a7944b1a,
       [The dev loop](developing/palantarr/dev-loop.md#real-media)): *The
       Lone Ranger*'s first, requested alone, on the dev stack and in the
       films and TV scenario.
     - Music: real audio for AcoustID/MusicBrainz (Ghosts I–IV and The
       Slip, CC; Musopen's public-domain recordings; CC artists).
     - Books: Standard Ebooks beside Gutenberg; LibriVox audiobooks.
       Comics: Digital Comic Museum's public-domain issues (on ComicVine).
       Comics left (2026-12-05): Comics (196) is there to test; a scan
       needs fetching and pinning by SHA-256, and DCM's downloads need
       an account (an Archive mirror may do). **Done** (d9064559): the
       Archive's Exciting Comics #10 (Nedor, 1941, public domain), named
       by Comics from the folder its pages are in
       (`public_domain_comics`).
       Manga stays metadata-only.
     - Games: real bytes matched to IGDB and No-Intro (open-source Game
       Boy homebrew, the arcade ROMs mamedev.org distributes, freeware
       PC games), not made-up ones. **Done** for Game Boy (50867bc3): two
       releases of Shock Lobster (open source, zlib) in their zips, under
       one name, each matched by Games to its own No-Intro entry by the
       CRC inside (`homebrew_roms`). IGDB isn't asked: Games titles a scan
       by the DAT.
     - Downloads: archive.org's torrents (web seeds) complete a real
       torrent download; an NNTP server in a container, a posted
       public-domain file and its generated NZB run the Usenet flow.
       Video: NASA's public-domain video, from a local feed. **Done**
       (70bf4dc0): Zvezda (the torrent's file, one fixture), requested from
       Videos by its link on a local server, fetched by
       `palantarr-http-download` through `download.submit`, imported on its
       `download.completed`, its bytes the fixture's (`videos_download`).
       Found on the way: an MPEG program stream (`.mpg`, `.vob`) was probed
       as its audio's frames (no video, no size); `palantarr-probe` reads
       it now (70bf4dc0).
     - Reproducible: upstream images pinned by digest (most seeds are
       `:latest`; the grimmory and suwayomi live failures may be drift);
       fixtures fetched once, held to a SHA-256 and stored by hash;
       recorded catalogue answers for CI (`tools/record-upstream.sh`),
       with a scheduled live run for drift; the free TMDB and IGDB keys
       documented as the one manual step. **Done** ([Writing a Rust
       plugin](developing/plugins/rust.md), [Live end-to-end
       tests](developing/palantarr/e2e-tests.md)): TMDB's and IGDB's
       recorded answers are in their plugins' `tests/upstream`.
     - **In progress**: the images are pinned by digest
       (`tests/e2e-integration/src/images.rs`, `tools/pin-images.sh`; the
       weekly live run moves them to their tags first, for drift) and
       fixtures are fetched once by SHA-256 (`fixtures`, [Writing a Rust
       plugin](developing/plugins/rust.md)). A real torrent downloads from the
       Archive's web seed through qBittorrent (`torrent_download`): a
       one-file torrent of an original, since the Archive's own carry its
       metadata files, whose bytes change. Films sharing a title with a
       remake are told apart by year against the real TMDB
       (`identify_films`; it found the year mustn't go in the query), and
       free arcade games sharing a title with others by year against the real
       IGDB, kept as requested by Games (`identify_games`).
     - **In progress** (62a477e, e11a46e, 1efd5db): Gutenberg's and Standard
       Ebooks' EPUBs and a LibriVox recording (the Archive's originals) are
       read from their own bytes by Audiobookshelf, and Gutenberg and
       LibriVox name the items they came from (`public_domain_books`).
       Pioneer One's VODO release names (season pack, sample and subtitle
       names too) are its episodes through TV's identify, the series from
       TVDB by a Sonarr, imported (`identify_series`). Neither needs a key.
       Found on the way:
       - Audiobookshelf's ebooks with no recording were listed as
         audiobooks. Fixed (62a477e): they're books.
       - The Archive's own name for an episode, `PIONEER ONE Ep.1
         Earthfall-Pilot.mp4` (no season), isn't identified. The
         episode parser (`palantarr-titles`) finds no season or episode
         in `Ep.1` and TV's identify gives up; a season-less number needs
         TV to place it by its library's seasons (or the episode title),
         so it waits on TV's identify, not the e2e. **Done** (1ed7e463,
         dd80e471, 329a982c): `Ep.1` is an episode with no season, which
         TV places by its episode's title and its number through the
         library's seasons; the Archive's name is s1e1 in
         `identify_series`
         ([TV](../plugins/palantarr-tv/docs/README.md#identifying-files)).
       - LibriVox's download is the Archive's zip made on request, whose
         bytes aren't fixed: its request through the HTTP downloader isn't
         held to a hash yet. **Done** in part (c6631b5b): the on-request
         zip is stamped with the time it's made; the item's own zip
         (2006) is pinned, and LibriVox's download must hold the same
         file by name, size and CRC. Through the HTTP downloader, open.
         **Done** (2026-12-12): fetched by `palantarr-http-download`
         (`public_domain_books`); the test's stale `author` and `hours`
         fields are the shared `authors` and `runtime`.
       - Music: no path needs real audio yet (nothing fingerprints;
         Navidrome and Lidarr read tags), so it stays generated.
       - Usenet (90669dd): an NNTP server built here (INN on the pinned
         Debian base, `nntp/`), a Gutenberg text posted to it as yEnc
         articles and their NZB; a pinned SABnzbd downloads it through its
         plugin to the same bytes (`usenet_download`). Nothing had drifted
         when it failed: from e449126 the download watch kept its state in
         `download_health`, a collection the server refuses, so it sent
         nothing; renamed, and the fake server refuses it too.
       - Comics: Digital Comic Museum's issues carry no ComicInfo, only
         names (the file's, and its pages' folder's): neither has the one
         original in the Archive's `DCMGoldenAge` (All Top Comics 6), nor
         any of some 150 other Golden Age and DCP scans there. Named for
         nothing, Komga and Kavita (pinned) call it by its file and folder
         (`1`, `book`), and nothing in palantarr identifies a comic
         (ComicVine wants a key). **Done** (d9064559): Comics identifies
         keylessly, by the folder its pages are in (`public_domain_comics`).
         The generated seeds' ComicInfo isn't proven read: their folders
         already name the series.
       **Done** (1ed7e463, dd80e471): the Archive's season-less episode
       name, placed by TV's identify (`identify_series`).
     - **In progress** (79d28f2, 560a1ab, [The dev
       loop](developing/palantarr/dev-loop.md)): the Internet Archive is an
       indexer (`indexer.search`: an item's files as direct links, and its
       torrent; Creative Commons and public-domain items only), and Movies
       runs end to end on the Compose stack (`movies_library`, run by
       hand: the weekly run can't start while CI can't): four generated
       files named by the real TMDB, The Great Train Robbery requested, a
       dead release tried and passed over (its blocklisting not asserted)
       and the Archive's downloaded by palantarr's own downloader and
       filed. Found on the way, open:
       - The Archive's file names carry no quality, so a 1080p profile
         refuses all of them; the run asks for the Any profile. Its files'
         metadata has their height, which could name the quality. **Done** in part
         (91866f4): a release's `video_height`, read when the name has no
         resolution.
       - A request keys a film by the catalogue's id (`5698`), a scan by
         `tmdb-5698`: requesting a film already scanned would keep two.
         Fixed for Movies (1e9f10d): one id rule, the asked id kept as
         an alias. **Done** for TV (cac1835, e90c796): the same request
         opening and id rule, shared (`open_request`, `title_id`); a
         failed download named by the asked id is still blocklisted.
       - `catalogue_lookup` drops why it failed: a refused grant left a
         requested film titled by its id, with nothing in its history.
         **Done** in part (1da86e5): it says why, and Movies, TV and
         Games record it in the requested title's history.
       - The Archive answers slowly and resets connections at times; its
         torrents can stall where a direct link would not.

186. **The security review's highs.** Security review of a21eba6, agreed
     by the owner, 2026-12-04 ("send all highs"). Each starts as a failing
     test; the mediums and lows are held for the owner: deferred
     (2026-12-08).
     - **H1** A Wasm plugin reaches the app port by another spelling of
       127.0.0.1 (`127.1`, `2130706433`, `0x7f000001`, `127.0.0.1.`):
       `Outbound::reach` and `manifest_rules` (`plugin_host.rs`) parse
       hosts with `IpAddr`, so these count as names, and reqwest normalises
       and connects to the literal without the vetting resolver. Judge the
       host as `url::Url` parses it in both; refuse `allowed_hosts` entries
       that are addresses. **Done** (962c84f, 3281e1e).
     - **H2** A Wasm setting's default counts as an admin-configured URL
       (`collect_urls` over resolved values, `SettingSource::Default`), so
       a manifest default of a loopback or private address is reachable.
       Only `Env` and `Stored` sources count. **Done** (962c84f).
     - **H3** `sdk::http::Client::default()` skips the SSRF guard
       (derived `Default`; only `new()` installs the vetting resolver and
       redirect policy): notifications and http-download reach
       link-local by a DNS name or a redirect. `Default` is `new()`;
       tested by name and by redirect. **Done** (90fc893).
     - **H4** Forgetting a plugin leaves its grants, sealed settings,
       storage and trust (`forget_known` deletes only `known_plugins`):
       any token holder registers the id again and gets them. Forget
       deletes all of them in one transaction; the installer binds the id
       to its Service URL before saving approvals; trust is bound to the
       URL or digest. **Done** (a499c93; the Kubernetes uninstall's
       error, 3281e1e).
     - **H5** A newly seen plugin is on for every service it offers
       (`providers::arrange` defaults unplaced providers on): a token
       holder answers first, receives per-user grants or blanks pages by
       a failing policy. New plugins start off until an admin enables
       them (or installs them).
       - **Open, the owner's call**: with one shared plugin token, a
         plugin an admin deployed with its own chart (GitOps) registers
         exactly as a token thief would, so "start off" switches off
         every plugin not installed through palantarr. Either the
         deployment names the ids it admits (the umbrella chart from
         `plugins.run`, a separate plugin chart by a server value), or
         each plugin's token is derived from the plugin key and its id,
         so a token registers only its own id and a new id needs the
         deployment's word. The second needs no list and closes H4's
         re-registration too (assumed preferred; not started).
         **Done** (cf8980d6, 0fbc3bdc, 1e896804, 4aa2fe05, [Security](administering/security.md)):
         a plugin's token is `<id>.HMAC-SHA256(key, id)`, the key
         (`PALANTARR_PLUGIN_TOKEN_KEY`) never given to a plugin; a token
         registers only its own id; `palantarr-server plugin-token <id>`
         derives one. Compose: each service mounts only its own token
         file. Helm: the bootstrap Job writes `<fullname>-plugin-tokens`,
         one entry per id (`plugins.external` for separately charted
         ones); the installer a Secret per pod. A new plugin starts off
         unless the deployment lists it, the installer made it, or it's
         Wasm-hosted (assumed: the deployment's list is its word).
         The bootstrap Job, run on every install since, had no shell in
         kubectl's image and, on an upgrade, no way to the API past the
         default deny: the server writes each Secret's manifest
         (`secret-manifest`) and kubectl applies them; its policy is a
         hook made first (a363c7cf).
     - **H6** `compose.auth.yaml` allows unverified emails by default and
       seeds `admin@example.com` as admin, so an IdP with open sign-up
       gives the admin address away. Default false (true only with the
       bundled Dex), and no default admin outside Dex. **Done**: Compose
       already defaulted false and seeded no admin; the chart's Dex no
       longer passes the flag (1e7402e, with 188's P2).

187. **Repository review, 3bb57b6.** Agreed by the owner, 2026-12-04.
     - **CI green first**: `ci` on main hasn't passed since 2026-11-25. A
       sustained green baseline before features. **Blocked** (2026-12-04):
       no job starts; GitHub refuses them over the account's billing or
       spending limit, the owner's to settle. Locally, the pre-push checks
       and `verify` pass.
     - **Registry Wasm names**: nine `wasm:` references in
       `registry/index.yaml` name artifacts CI doesn't publish
       (`palantarr-plugin-movies-wasm` for the `palantarr-movies` folder,
       likewise tv, requests, games, wanted, opds, http-download,
       http-directory, and `sidecar-metadata` for nfo). Fix them; the
       registry check cross-checks `wasm:` and image references against
       `plugins.sh`. **Done** (6f81329f): `registry-index.mjs --check`
       holds each to `palantarr-plugin-<folder>(-wasm)`, as `plugins.sh`
       builds; Movies' and TV's `wasm:` run since the next one (47fab692).
     - **Movies and TV as Wasm can't import**: event import,
       `import_file_with` and `scan_library_with` are compiled out or
       stubs there, yet the registry offers `wasm:`. Make import work, or
       stop offering it. **Done** (47fab692): a `directory` setting kind;
       the host preopens the directories an admin set (not defaults), and
       Games too. Follow-ups: http-download's and nfo's Wasm builds still
       dry-run (their folders could be `directory` settings), and a
       hosted manager's default folders open nothing until set. The
       first **done** (49cecfff..88aaf3aa): `mediaRoot` and `downloadDir`
       are `directory` settings; as Wasm, nfo writes its sidecars and
       http-download downloads (the SDK's `download_to` for components),
       removes and checks, from hosts an admin opened (`allowedHosts` as
       URLs); `SidecarsWritten.dry_run` is gone. A hosted download runs
       within its call (60 s), its progress unrecorded.
       - To review with the owner: the host now opens each URL in an
         admin's text setting, not only a whole-URL value; hosted nfo
         can't fetch artwork, having no setting to open a host by; a
         hosted download bounded by its call.
     - **No test runs the whole loop against real software** (request,
       indexer, client, import, media server's refresh): the Roadmap's
       "done when"; the public-domain run (item 2 of the Order) is it.
       **Done** in part (560a1ab): request, indexer (palantarr's own
       directory and the Archive), palantarr's own downloader and import,
       run by hand. An outside download client and a media server beside
       each manager: **Done** (5f18e791,
       [Live end-to-end tests](developing/palantarr/e2e-tests.md)); a failed
       release blocklisted and the next grabbed: **Done** (3c24eb56,
       `tests/stack/tests/managers_recover.rs`).
     - **Parser corpora are small**: films 29, Movies 12 grab and 9
       identify, TV 11 and 7, quality 23. Grow them from real feeds (185).
       **Done** (6e0ac625..84e82b42): 159 scene names from srrDB, labelled
       by hand: films 29 to 98, episodes 21 to 79, releases 16 to 48,
       Movies' grab 12 to 19, TV's 11 to 15. Six parser fixes they showed:
       a scene `WEB` is a WEB-DL (assumed, by scene rules; it was a
       WEBRip, so every `.WEB.` release ranks higher); `DVDR`/`DVD5`/`DVD9`
       are DVDs; tags before a film's year (`GERMAN`, `Extended.Cut`) and
       after an episode's title are cut; languages before the year;
       `S01.E01.E02` and `S01.S02` read. Left out, the model can't say
       them: season discs (`S01D01`), season-less episode ranges
       (`E01-E02`), numeric groups, `PL`/`CZECH`/`HUN`, two editions at
       once, `SE` as Special Edition, a `FiNAL` or `EXTRAS` tag read as an
       episode title.
     - **Without login everyone is admin, and the UI binds 0.0.0.0**
       unless `PALANTARR_UI_HOST` is set; the Doctor only warns. Bind to
       loopback unless a login is on. **Done** (a0521b9): the chart sets
       `0.0.0.0`; Compose already named its network.
     - **The core reads payloads** (principle 10): merging by
       `external_ids`, filtering on `min_age`/`age_rating` (a media
       concept in the core's contract), sorting, faceting and paging the
       library. Restate the principle for what's deliberate, or move it
       out. **Done** (3a1e3d3c): the rating is one `content_rating`, passed
       on unread (the merge no longer compares two); merging by
       `external_ids` and paging by declared fields stay, as merging's
       job, and principle 10 says so: the envelope, never a meaning.
     - **Two copies**: `broker::invoke_one` repeats `media::traced` and
       `answer`; two OCI clients (`signing.rs`, `plugin_host.rs`);
       `check_upstream`, `search_with` and `dataset_with` hand-written
       about 25 times each across integrations. **Done** for the first
       two (7308378): one client, `oci.rs`, and the broker sends through
       `media::sent`; and for what the third's bodies share, in the SDK:
       `CheckOutcome::of` (7bafa556), `http::probe` (fcd397d6), `rounded`
       with `MIB` and `GIB` for rows (17d8da1e), `SearchQuery::matches`
       (baa2d216). The rest of each body is its upstream's, and a
       dataset's id check is dispatch, as `check`'s is. TMDB's and IGDB's
       catalogue cache, stale fallback and all: **Done** (8f907829),
       `catalogue_cache::CatalogueCache` in the SDK.
     - **A merged view has no overall deadline**: fan-out, policy and
       artwork take 15 s each (about 45 s a page), and artwork failures
       are logged, not reported beside the results (principle 3).
       **Done** (4a1d455): one 20 s deadline; artwork sources in `failures`.
     - **Hardening is opt-in**: the sealing key defaults to the data
       directory, the plugin token is optional (first registration of an
       id wins), signature "auto" installs silently with no signer.
       **Done** (69bcb365): a server with a data directory and no key
       apart doesn't start; with no token given it makes one for the run;
       `auto` refuses an unsigned install that isn't a local build unless
       its source is waived. The chart's server waits for its Secrets.
     - **Performance**: CRC-32 bit by bit on an async task while
       streaming bundles (`downloads.rs`); `Registry::live()` clones every
       manifest per lookup. **Done** (7e786c2): crc32fast, fast enough to
       stay on the task; the registry hands out `Arc<Plugin>`.
     - **Real outside-tool names in store tests** (`plugin_data.rs`):
       made-up names (principle 1). **Done** (fbb36e9).
     - **Eleven commit messages name another of the owner's projects**:
       only a history rewrite removes them, the owner's decision (it
       matters before the repo goes public). **Decided** (2026-12-08): the
       repo is reset to one commit before it goes public.

188. **General review, 06c1be2.** 50 findings, agreed by the owner,
     2026-12-04 ("send all"). Each behaviour change starts as a failing
     test.
     - **Highest**:
       - D1 privacy: `tools/screenshots/` (README, `run.ps1`, the
         playbook and its `$schema`) names another of the owner's
         projects, links a personal account and hard-codes two machine
         paths; 46 says none is left. Rename the playbook, call the runner
         `playbk` only, drop the link, schema URL and absolute fallbacks.
         Whether the runner may be named at all is the owner's call.
         **Done** (4e8c5545; assumed it may be, as `playbk` alone: the playbook is
         `docs.playbook.yaml`, `PLAYBK` names it, no link or paths). The
         owner, 2026-12-08: the runner's own project may be named and linked.
       - X2: Movies' `POST search-wanted` has no
         `require("manage_plugins")`, unlike every other write route.
         **Done** (529a735: every Movies app route tested).
       - X1: frontend API grants still go by `has_cap(...)` or reads,
         and `allow_search` (`frontends.rs`); 169 says done. **Done** in part
         (54675d38): a frontend's `capabilities` list is
         gone; its screens' reads grant, and `allow_search` (its own
         search box) the search alone. Open: the frontend builder's
         placeholder names the old id (`requests:requests`, `web/app.js`).
         **Done** (0b314105): `palantarr-requests:requests`.
       - P2: the chart's bundled Dex passes
         `--insecure-oidc-allow-unverified-email=true`; Compose doesn't.
         **Done** (1e7402e).
       - P1: the desktop passes `adopt_key: false`, so a given
         `PALANTARR_SECRET_KEY` strands its stored secrets; key, token and
         default-plugin resolution is copied from the server's `main.rs`.
         **Done** in part (10d80108: `start::from_env`, the desktop's
         defaults only where the environment says nothing). Open: the
         desktop sets up its own logging (`desktop/src/lib.rs`), deaf to
         `PALANTARR_LOG_FORMAT` and OTLP (with 204's GP7). **Done**
         (e7e07851, [Desktop](administering/desktop.md#desktop-app)):
         `start::telemetry`, the server's.
       - Q1: TV's `find_matching_series` matches by substring and ignores
         disagreeing ids ("Heroes Reborn" filed under "Heroes"). **Done**
         (121dc475).
       - Q3: a TV scan swallows every `BadRequest`, a broken rename
         template included. **Done** (55a374b3).
       - Q4: scan jobs always report ok and drop
         `ScanSummary::failures`, in all three managers; the outcome text
         is written three times. **Done** (370e5f2e, `Scanned`).
       - O1: manager jobs have no `.timeout()`, so a real library's scan
         or search hits the server's 60 s default. **Done** (6a93723d: an
         hour, `palantarr_manager::jobs`).
     - **Parity**: P3 the demo fixtures disagree (a plugin missing, the
       old requests id, `in_app` wrong): **Done** (fc205c82: `plugins.json`
       is the manifests, Demo games added; the server's `demo_fixtures`
       holds media types and contributions to its merge; the counts and
       names are derived, and the scripts check the rest); P4 the managers repeat their
       offers and capability arms, and Games lags (`problem.report`):
       **Done** (4e696428: `palantarr_manager::Manager`; Games and Comics
       answer reports); P5
       four integrations hotlink artwork instead of `/v1/images`
       (principle 9): **Done** (c1a6f391..4da62910, seven; one
       `ImageResponse::passed_on` for the twelve that stream; 028df24b,
       [Readarr](../plugins/readarr-integration/docs/README.md): Readarr's
       own covers streamed, Lidarr and Readarr on `arr-client`'s `Image`
       and `cover_of`); P6 `compose.auth.yaml` lacks the chart's CLI login
       and basic-auth paths: **Done** in part (031ef6e7,
       [Docker](administering/docker.md#apps-that-sign-in-with-a-password)).
       Open: the login guide still says Compose runs single-user
       (`users-and-login.md`), the overlay aside: **Done** (147f9a0a,
       [Users and login](administering/users-and-login.md#apps-that-sign-in-with-a-password)):
       it names the overlay; P7 documented server settings unreachable
       from Compose's `.env` or the chart: **Done** (38d78392:
       `check-config-docs.mjs` holds each to both; Compose can't leave
       `PALANTARR_UPDATE_CHECK` unset, blank being off); P8 the chart's `auth` comment
       said nginx-only (done with the chart's `auth.external`, be13298d); P9 a
       comment in the shared pod template sits above the wrong definition:
       **Done** (acc5182e).
     - **Docs**: D2 the CLI guide uses the old requests id; D3 the CLI
       offers `PUT` and `DELETE` that nothing routes: **Done** (49529a76, GET
       or POST; [CLI](operating/cli.md)); D4 the dev loop says
       login needs port 80, and most of `palantarr.sh`'s variables are
       undocumented: **Done** in part (96fc6cc2,
       [dev loop](developing/palantarr/dev-loop.md#its-variables)). Open:
       the dev loop's list of what `verify` checks is hand-kept, without
       the backup restore or the admission policy, and
       `check-config-docs.mjs` doesn't hold `palantarr.sh`'s variables to
       its table: **Done** (863f667e,
       [dev loop](developing/palantarr/dev-loop.md#local-kubernetes-minikube)):
       the page names each `assert_` `verify` runs, and the check holds
       both; D5 TMDB and IGDB are tested live but graded
       prototype: **Done** (94983e71); D6 170's three byte formatters and
       two writers of the demo docs: **Done** (46b54e64); D7 171's
       "artwork sources", Settings' old name, still in the server API
       reference (`server-api.md`, `crates/api`'s header and its test):
       **Done** (78f675be, [Server API](developing/palantarr/server-api.md)):
       providers; D8 the Docker guide lists Compose profiles by hand:
       **Done** (aa0dba31, `.env.example`'s generated list); D9
       the Roadmap keeps counts 179 removed: **Done** (9d4a2dc3, eaa9b5c8:
       Project status names the checks in `.github/scripts`); D10 the phone drawer and rail
       have no docs or changelog entry: **Done** in part (bbbb22b6,
       [Using palantarr](operating/using.md#getting-around)). Open: the
       changelog's Unreleased has two `### Changed` sections: **Done**
       (a0a9816c); D11 the live e2e suite has no
       "how to run it": **Done** in part (ff1994f8,
       [Live end-to-end tests](developing/palantarr/e2e-tests.md)). Open:
       the e2e crate's doc (`tests/e2e-integration/src/lib.rs`) repeats
       the run line beside the page: **Done** (63702285): it links the page.
     - **Quality**: Q2 `crates/manager` turns failed catalogue, queue and
       history reads into "nothing": **Done** (078e7094, 4e51005e); Q5 TV
       drops search errors: **Done** (4cca3f4e); Q6
       `DownloadWatch` drops store errors, so events repeat after a
       restart: **Done** (e4491266, kept before sent); Q7 scans skip
       unreadable files uncounted: **Done** (1aa18785; d08ef0ed,
       [Games](../plugins/palantarr-games/docs/README.md#identifying-files):
       a DAT that can't be read, or isn't XML, is a scan's failure;
       `files::downloaded` is an error naming the folders it couldn't
       read); Q8 the
       extension-to-content-type guess is written four times and has
       drifted: **Done** (ec321221, `palantarr_sdk::content_type_of`); Q9 manager records rebuilt field by field: **Done** (5bd569b6
       among others: each built over the one kept; `Grabs::held` keeps the release a file came
       from, which a scan dropped); Q10 "poll
       until" hand-written about 30 times in tests: **Done** in part
       (95e67204: `palantarr_sdk::testing::eventually`, in the stack
       tests). **Done** (4dd8d7f3, 4e8431c5,
       [Live end-to-end tests](developing/palantarr/e2e-tests.md)): the
       server's and the e2e tests' polls by `eventually` (`eventually_within`
       for a real upstream), their file walks by
       `palantarr_file_ops::fs::files_under`; Q11 dead code and
       small copies: **Done** in part (294187df among others: the shutdown signal, `If-None-Match`, the
       probe's `read_at`, XML escaping (`palantarr_xml::escape`) and the
       test environment and folders each written once; what's left alike is
       each plugin's own dispatch and fields). **Done** (15aaf25c,
       f403b4c9): `fetch_export` by `joined`, the e2e images' `ALL` from
       the macro declaring them; the probe's stream `codec` and `language`
       stay (reverted, a6841bc3): identify is to read them (190). Open: settings writes caught as best-effort (with
       204's GC6): **Done** (b41543d0, by 204's GC6); Q12 two copies of one issue swap which file the Comics
       record holds on every scan: **Done** (6d175b3f: the second is skipped, and
       said; Movies and Games did the same: `palantarr_manager::another_copy`).
     - **Patterns**: X3 `palantarr.sh` overrides its derived plugin list
       by hand: **Done** in part (b693f329: the derived list is the one).
       Open: `UPSTREAMS` hand-lists four integrations (with 204's GX6): **Done** (b3716fab, by 204's GX6); X4 the managers coin record ids TMDB-first in six places
       that disagree: **Done** (95a5ce20, `palantarr_manager::title_id`,
       Movies' and TV's, each its own schemes' order; 9fcdaa3c,
       [Games](../plugins/palantarr-games/docs/README.md): `game_id`, its
       platform's then `title_id` by IGDB, for a request, scan, grab and
       import); X5 the principle-1 check has three holes (and
       doesn't cover `tools/`): **Done** in part (c41f50a2: every crate, `deploy/`, `tools/`
       and docs, less the *arr client, conformance and recording;
       64927427 made it run again, 202's NX1). Open: `COMMON` exempts
       `docker`, `kubernetes` and `homepage`, and every scheme is allowed
       everywhere: the dashboard's doc names three integrations (with
       204's GX5): **Done** (8cd858ee, by 204's GX5: `docker` and
       `kubernetes` stay common words); the schemes **Done** (89288ea1): named
       only in the plugins and the crates they share, the core's few uses
       allowed by name; X6 Home's default buttons name `reports`,
       and two go nowhere: **Done** (6e435ea0, the first screens in the
       sidebar); X7 the SDK contract parses seasons (principles
       1, 11): **Done** (0c29c73e, `palantarr_titles::episode::season_part`); X8 real titles and catalogue names in the SDK's and core's
       tests: **Done** (d9b5e261); X9 the e2e crate links plugins by hand (principle 2): **Done**
       (7666a2bc: each plugin its own process, asked through the broker;
       [Live end-to-end tests](developing/palantarr/e2e-tests.md)).
     - **Optimization**: O2 identify starts a catalogue memo per file: **Done**
       (1da86e59: a scan is one identify call, each title asked once);
       O3 TV's scan re-reads every series per folder and download:
       **Done** (3c507103: read once a scan, a matched series read afresh); O4
       Games re-hashes every ROM each scan: **Done** (fbbc209d, while its
       size and time stand); O5 every scan rewrites every
       record: **Done** (397ac352, `Collection::keep`); O6 the web pod compresses nothing: **Done** (2e3e5cd8: gzip, held by `verify`); O7 blocking filesystem
       work on the async runtime: **Done** (935677f6..6b7735c0 for
       hashing, probing and archives; NFO's sidecar writes); O8 hidden tabs keep polling: **Done** (80b15bf6, `web/lib/every.js`); O9 a
       docs-only commit builds, pushes and signs every image: **Done**
       (a0fa74bb: the web image alone, no Wasm, no stack checks); O10
       server-wasm builds from a full-repo context in its own job:
       **Done** (f58bc775: workspace-build compiles it, `workspace-build-plugin-host`).
     - **Reopened**: 46 (D1), 169 (X1, X5, X6), 170 (D6, X3, X4), 171
       (D7), 168's demo-fixtures bullet (P3).

189. **Twelve-factor, fourth pass (06c1be2).** Agreed by the owner,
     2026-12-04. 102-117 and 166 hold; 114 stays Won't do.
     - **A backup misses in-process plugins**: the `.wasm` files are in
       `/data/plugins`, outside the database, while the defaults' install
       record is in it; restored onto a fresh volume they're lost and never
       reinstalled. The install record (source, sha256) lives in the store,
       and at start a missing module is fetched by its source and checked.
       **Done** (9c52ba8e, [Docker Compose](administering/docker.md#storage-and-upgrades)):
       `hosted_plugins` in the store; a missing module is fetched again
       (by digest when it was verified) and refused if its hash differs.
     - **A release installs its plugins from main**: `registry/index.yaml`
       names `:main` images and Wasm, the default index is main's, and the
       release job doesn't pin it. A tag build bakes and prefers an index
       of the release's artifacts (`pin-digests.mjs` gets an index mode).
       Before the first release. **Done** (6e2ed88f,
       [Managing plugins](administering/plugins.md#registries)): on a tag
       the images carrying the index (server, server-wasm, the store) are
       built after the rest, the index pinned to the others' digests; a
       release build reads it first (`index::default_indexes`).
     - **The sealing key can't be restored**: Kubernetes' `get secret -o
       yaml` keeps uid and resourceVersion, and no restore is given;
       Compose puts nothing back and a fresh volume makes a new key. The
       docs save the value and restore it (`kubectl create secret` before
       install, or `PALANTARR_SECRET_KEY` in `.env`). **Done** (25b3ad94,
       [Kubernetes](administering/kubernetes.md#storage-and-upgrades)).
     - **Compose's pre-upgrade `check` runs in a new project** with empty
       volumes (`compose.yaml` has no `name:`): `name: palantarr`, or
       `-p` and `--project-directory`. **Done** (91b1253e,
       [Docker Compose](administering/docker.md#storage-and-upgrades)):
       `name: palantarr`; the stack check and e2e still set their own.
     - **CI checks the repo's files by tag, not what ships**: not the
       pinned bundle or the digest-rendered charts; `compose.auth.yaml` is
       rendered, never started; publishing charts doesn't need the Compose
       check. Validate the bundle and packaged charts as pinned, run a
       login pass, and make publishing need it. **Done** (bcc3d73a,
       [Docker Compose](administering/docker.md#storage-and-upgrades)): a
       tag's Compose check runs its pinned bundle and the release
       publishes it only by the hash checked; `check-chart-pinned.sh`
       checks the packaged charts before they're pushed; the Compose check
       signs in through the login overlay's Dex; publishing the charts
       needs the Compose check.
     - **How fast plugins re-register is asserted nowhere**: verify allows
       180 s, and the Compose check doesn't look after its restarts. Both
       assert every plugin back within about 10 s, with no calendar
       failures. **Done** (30e053dc, [The dev loop](developing/palantarr/dev-loop.md)).
     - **`restore -` needs twice the database's size free** (a scratch
       file, then a copy): stream stdin into the `.part` file, and
       document the space admin commands need. **Done** (30624592,
       [Docker Compose](administering/docker.md#storage-and-upgrades)).
     - **Compose's 10 s stop timeout equals the drain**: `stop_grace_period:
       15s`. **Done** (26ec32ee, [Docker Compose](administering/docker.md)).
     - **Docs**: the kubectl backup lines set no namespace; the Compose
       upgrade lacks `--remove-orphans`. **Done** (23f92902,
       [Kubernetes](administering/kubernetes.md#storage-and-upgrades),
       [Docker Compose](administering/docker.md#storage-and-upgrades)).
     - Found by rehearsing a tag's steps with made-up digests (2026-12-29):
       - The index lists the store, whose image carries the index: its
         digest was asked for before it was built, so the first tag would
         have stopped there. **Done** (8cfd7d14,
         [Managing plugins](administering/plugins.md#registries)): the
         store's own image is named by version.
       - The Windows, macOS and Linux apps of a release carried no index and
         no version, so they installed main's plugins. **Done** (3efd930a,
         [Managing plugins](administering/plugins.md#registries)): built
         with the release's pinned index and its version.
       - A tag that isn't `Cargo.toml`'s version would have made apps and
         plugins that say another. **Done** (3efd930a): nothing is pushed or
         signed for one (`.github/scripts/signed-version.sh`).
       - A released app's store listed main's plugins: it runs as a
         component, which has no files to read the app's index from. **Done**
         (cce06080, [The store](../plugins/registry/docs/README.md)): the server
         gives its plugins the index its build carries.
     - Open, the owner to agree: in the app, no signer is trusted unless
       `PALANTARR_TRUSTED_SIGNERS` names one, so palantarr's own plugins'
       screens are framed there. An image trusts the signer in its index; the
       app now has one to read the same way.
     - The owner's: the packages made public once CI has pushed them, CI's
       billing (187), certificates to sign the Windows and macOS apps, and
       the Android signing key and the Linux package's terms (246).

190. **Roadmap planning's findings (06c1be2).** Agreed by the owner,
     2026-12-04. Where 186-188 already hold one, it's named there.
     - **Security bugs** (first):
       - The Kubernetes uninstall ignores `forget_known`'s error
         (`k8s_installer.rs`), so an uninstalled plugin's approvals and
         secrets outlive it; the Wasm path returns it. (With 186's H4.)
         **Done** (3281e1e).
       - Plugins' internal URLs reach users: `media.rs` puts reqwest
         errors' text, address and all, into request errors and fan-out
         `failures` (fixed elsewhere in dff88c6). **Done** (83233e2).
       - A stored secret survives a port change: the repointing check
         (`plugin_settings.rs`) looks only at Url and Text settings, so a
         Number or unknown kind repoints a plugin and keeps its secret.
         List entries already compare every field. **Done** (83233e2:
         every setting but a secret; `same_place` compared numbers as
         equal).
     - **Bugs**:
       - A native `problem.report` searches again but never blocklists
         the reported release, so it can come back (`crates/manager`).
         **Done** (5ccda6da): a title remembers the release its file came from
         (`Grabs::imported`), and a report blocklists it first.
       - `History::list` reads a store error as empty history. **Done**
         (4e51005e).
       - LLM usage is written with `Expect::Any`, so concurrent asks can
         overrun the daily budget. **Done** (fb851f67: compare-and-set,
         retried; 47fdebd2: what an ask may cost is held before it's
         asked, so answers in flight count).
       - `PUT /api/v1/providers/{service}` validates neither name.
         **Done** (aa55f540).
       - metube-integration offers no `download.submit`: add it, or say
         it's a screen. **Done** (3c81182e: through MeTube's add).
       - Frontend grants by capability names, and TV's dropped search
         errors: 188's X1 and Q5. **Done** (0b314105, 4cca3f4e).
     - **Done notes that overstate**: 170 (`sync-fixtures.mjs` still
       writes the demo docs twice; three JS byte formatters remain:
       **Done** (46b54e64), `demo-files.mjs` alone mirrors docs and the host API's
       `bytes` is the one formatter), 168
       (`contributions.json` still says `in_app` "requests": **Done** (3a439413), and
       `sync-fixtures.mjs --check`, now in CI, holds `in_app` to the
       demo's plugins), 169 (X1).
     - **Two copies**: the core's OCI token fetch (with 187; **Done**,
       7308378);
       `described()` in Movies, Games and TV; the managers' request
       opening (type check, owned check, lookup, the record read twice);
       record-to-Item mapping in the three (**Done**, 95a5ce2: records
       flatten one `Described`, `Described::item`, `open_request`);
       smaller ones (Jellyfin and Plex
       icon constants, a whitespace-collapse loop in `titles` and
       http-download, search glue in archive-org, gutenberg and librivox,
       config reading in seven wrappers; **Done**: `icon` b5520257,
       `collapse_whitespace` 538a2c39, `Kept` 17b052ed,
       `Resolved::upstream` e611b2ac; http-download's loop was a drifted
       copy of file-ops' `sanitize_segment`: **Done** (14ba47c2), its Wasm build uses it too).
       The `x_with(&config()?)`
       delegation stays, by 170's decision; the SDK's routing tables are
       88.
     - **Gaps**: the loop's are 180's; the contract has no release
       provenance on `ItemFile`, no groupings or followable entities,
       nothing fills `available_variants`, TV fills no files (all but
       groupings and followable entities **Done** under "The contract";
       the owner answered those in 231, done there); media-type ids have no SDK constants; conformance doesn't cover the
       integrations, `identify`, `llm` or events, and CI runs the Python
       example without `--key`. **Done** for the key (c672ef6:
       `--server` stands in for its server, so it registers and is
       checked keyed), `identify` (e98d965: each item answered once,
       candidates of its media types, 0 to 100, best first; the stack's
       test holds Movies and TV to it) and the integrations (1922b51:
       one test, each keyed against its recorded answers); see
       [Rust plugins](developing/plugins/rust.md#other-languages).
       `llm` and events stay out: conformance asks only what's read, and
       an event acts, as does an `llm` call (a model's).
       **Done** for media-type ids (ce9b81a2,
       [Contract](developing/plugins/contract.md#items-and-fields)): in
       `palantarr_titles::media_type`, not the SDK (principle 1).
     - **From the new work**:
       - The live e2e qBittorrent boots with defaults, so a finished
         Archive torrent seeds from a CI runner: ratio 0, no upload.
         **Done** (604cba35): `boot_qbittorrent` sets ratio 0 with stop, and DHT,
         PeX, LSD and UPnP off; the torrent test asserts it, and still
         downloads from the web seed.
       - The weekly run moves every image to its tag's latest, then runs
         them with the TMDB and IGDB secrets in its environment: the
         drift run gets no secrets, or the secrets run only pinned images.
         **Done** (604cba35): the catalogue tests need `--features catalogue`; the
         pinned run has it and the secrets, the drift run neither.
       - A `.nfo` is a substring scan, and can lend ids to a file whose
         name has none. **Done** (8b74f89d: its own elements only; lent
         when it names the title, or agrees with ids the file has).
       - An import that disagrees still imports, so a confident wrong
         match lands quietly: below a threshold it waits for a person, on
         184's screen. **Done** (b2da1557: below 60 or reading as another
         title, `download.review` to the Inbox; assumed: with no Inbox,
         imported as before).
       - A large library's first scan is a catalogue call per title, with
         rate limits untested; the probe reads Matroska and MP4 only, and
         says nothing for other containers; identify and quality read
         none of its stream `codec` or `language` (every datapoint).
         **Done** for the probe (913bf8a4, cf32996d, edffed60,
         [Movies](../plugins/palantarr-movies/docs/README.md)): AVI and
         MPEG transport streams read; an unread container is
         `Probed::Unread`, its kind by its first bytes, logged by identify;
         `ParsedQuality::seen` puts the headers' codec and resolution over
         a name's (`file_quality`, Movies' and TV's scans and imports take
         it: 3d33cae0); a name's languages held to its
         audio's in identify. **Done** for the first scan's catalogue
         calls (b8aeaf59): a scan asks the catalogue at most `CALLS_PER_SCAN`
         (250) times, each question once, and no more once a call goes
         unanswered (a 429, an outage; not one not set up). A file it
         couldn't ask about is kept by its name, asked of no person and
         hinted at by nobody, and spends none of its `IDENTIFY_TRIES`: a
         later scan identifies it (`identify_kept`). The scan fails nothing
         and says "Identified n of m file(s); k waiting on the catalogue
         (its failure)" or "on this scan's 250 catalogue calls"
         (`crates/manager/tests/first_scan.rs`). Open: a catalogue's
         `Retry-After` doesn't reach the manager (a failure is a plugin and
         words), so a limit is waited out by the next scan, not its time.
         **Done** (8e1e4c55): a failure says `limited` with `retry_after`, and
         the manager's scans don't ask the catalogue before then (the
         limit kept by its `History`), saying "waiting on the catalogue,
         limiting requests until <time>"; one refusing palantarr's key
         stops the scan, spends no tries and says an admin sets a working
         one (`a_catalogue_limiting_until_a_time_isnt_asked_again_before_it`,
         `a_catalogue_refusing_the_key_spends_no_tries_and_says_an_admin_acts`).
     - **Order** (owner's): the security bugs; the Done notes, X2 and the
       `problem.report` blocklist; the two e2e concerns; the OCI copy,
       `described()` and the request opening; conformance over the
       integrations and `identify`, keyed in CI; then 180. 183's
       remainder (the `llm` tier, network signals) doesn't gate the
       real-library run (assumed: what that run misses is what the tier is
       for).

191. **A wall of notices for plugins that don't apply.** Owner,
     2026-12-04 (a screenshot of Library, Manga: about 20 "X didn't
     answer: not configured: ..." notices, from Audiobookshelf, Jellyfin,
     Lidarr, Plex, Radarr and Readarr among them, none offering manga).
     One line saying something's unhealthy, pointing to the Doctor, and
     only where it applies: a healthy series library doesn't warn about
     Comicarr.
     - **Not scoped**: `library-page.js` filters rows to the page's types
       but passes every failure on, and `library.js` draws them all. Keep
       only failures from plugins offering the types shown (every type at
       the root), as the library plugin's `sizes` fill already does.
     - **"Not configured" isn't a failure**: it's a setup state, the
       Doctor's to report with its settings. An unconfigured plugin isn't
       asked in a fan-out, or answers a kind of its own the views never
       show. Principle 3 is about plugins that fail.
     - **One line**: "N sources didn't answer: <names>", linking the
       Doctor for admins, the short line alone for everyone else. The
       error and variable names stay in the Doctor (they're deployment
       detail).
     - **Every merged view the same** (proposed): calendar, search, Home's
       widgets and the rest share one notice (in `web/lib`), given
       failures already scoped; scoping is in one place (the server's
       merge, or one `web/lib` helper), never per view.
     - Test first: another type's plugin's failure isn't shown, an
       unconfigured plugin isn't a failure, several read as one line.
     - Order: beside 168 (failures that read as success), the same area
       the other way round.
     - **Done** (22f6b2d and the commit after): the library page keeps
       only failures of plugins with its types, in the server; an
       unconfigured plugin isn't asked or a failure (the Doctor's
       check says what to set); every merged view's notice is the host
       API's `unanswered`, one line linking the Doctor for those who
       manage plugins.

192. **A plugin's rollout leaves it unreachable.** Found by `up`,
     2026-12-04: after each redeploy, merged views reported plugins
     "only the server this plugin is registered with may call it" for over
     a minute. A new pod has no key, so the server refuses it while the old
     registration is live; meanwhile the Service sends the server's calls,
     with the old key, to the new pod.
     - **Done** (17493b6e): a stopping plugin says so (`POST /api/v1/plugins/stopped`,
       with its key) and registers no more, so the next registers at once;
       plugin Deployments stop one pod before starting the next (`maxSurge:
       0`; `Recreate` is a change of type server-side apply refuses), checked by
       `check-chart-urls.sh`.
     - **Done** (824d1c8b), a race `verify` found: a registration in flight when the
       plugin stopped (a restarted server asks every plugin at once) kept
       its key, so the server counted the stopped pod live; its key is now
       handed back too.
     - Seen again once, 2026-12-05: a `verify` right after `up` had
       age-restriction answer 401 for its whole run (every merged view
       empty, policies failing closed); the next run passed. A third
       window, not yet found.
     - **Done** (bae287a6, [Registering](developing/plugins/overview.md#registering)):
       a key is live once issued, so a lost answer (the plugin's 10s
       timeout, the store failing after) left the server calling with a
       key the plugin never got and refusing its registrations without it
       until it expired, 90 seconds. A registration without the key asks
       the plugin whether it holds it (`GET /v1/key`), and is issued
       another if not; a plugin called with a key it doesn't hold
       registers again, one registration at a time.

193. **A merged item passes on its least restricted copy.** Found
     settling 187's principle 10 bullet, 2026-12-04. The policies judge
     each plugin's copy before the merge: one plugin rating a title 18 and
     another leaving it unrated lets a limited user who may see unrated
     items see it, through the unrated copy.
     - Fix without the server reading ratings: a merged item stays only if
       the policies allow every copy.
     - Two copies of one check: `media::may_see` and
       `downloads::authorize_item` both look an item up and ask the
       policies (the download answers 404 when the lookup finds nothing).
     - **Done** in part (32f9a064, [Policies](developing/plugins/plugin-api-and-policies.md#policies)),
       the first two bullets: the library, its page and its summary group copies by
       `external_ids`, ask about each, and keep a group only if all are
       allowed; `media::may_see` is the one check, the download's 404
       kept.
     - Search and the calendar don't merge by `external_ids`, so they
       still judge each copy alone; an unrated copy shows there as its own
       result while the rated one is hidden.
     - **Done**, every bullet (1a936023, [Policies](developing/plugins/plugin-api-and-policies.md#policies)):
       search and the calendar link copies by `external_ids` as the
       library does and drop them all if any is refused, still one
       result or entry per copy.

194. **A film named after its release.** Found making Movies import as
     Wasm, 2026-12-04: a finished download whose `title` is the release
     name (`Some.Film.2001.1080p.BluRay.x264-GRP`) files the film under
     that name, natively too, rather than the parsed title.
     - **Done** (b4aa9e70, [Movies](../plugins/palantarr-movies/docs/README.md#brokered-integrations)):
       `palantarr_manager::release_names` gives the names a download goes
       by, and Movies and Games parse them; TV never names a series from a
       download.

195. **Integrations that ask the wrong thing.** From an audit of every
     `*-integration`, 2026-12-05; the owner counted only these as bugs.
     **Done** (88e85a55: the five bugs, each its commits below).
     - Gutenberg asks the Internet Archive's mirror, never Gutenberg's own
       catalogue (its OPDS feeds).
       **Done** (ce98e77a, 83bd5da6, [Project Gutenberg](../plugins/gutenberg-integration/docs/README.md)):
       search and lookup read its OPDS feeds, recorded live
       (`tools/record-upstream.sh gutenberg`).
     - Plex ranks its own "Recommended"; Plex has its hubs (`/hubs`).
       Jellyfin's is a query of its own, beside a recommendations endpoint.
       **Done** (9b8dea87, 108c9d79, [Plex](../plugins/plex-integration/docs/README.md#brokered-capabilities),
       [Jellyfin](../plugins/jellyfin-integration/docs/README.md#brokered-capabilities)):
       Plex: each library's Recommended hubs (`/hubs/sections/{id}`);
       Jellyfin: `/Movies/Recommendations` (films only). Plex's is pinned
       by a fake upstream until the owner's server re-records it.
     - The Archive's `indexer.search` says it keeps Creative Commons and
       public-domain items, and matches only Creative Commons ones.
       **Done** (8c9e977f, 8505e09c, [Internet Archive](../plugins/archive-org-integration/docs/README.md#as-an-indexer)):
       `rights` "Public domain..." and `NOT_IN_COPYRIGHT` scans count.
     - LibriVox's "popular" is its recent list from offset 25; LibriVox has
       no ranking.
       **Done** (ff8f94d9, [LibriVox](../plugins/librivox-integration/docs/README.md#capabilities)):
       dropped; `recent` stays.
     - Audiobookshelf filters its whole library for search, beside the
       tool's own search.
       **Done** (60b5e126, [Audiobookshelf](../plugins/audiobookshelf-integration/docs/README.md#search)):
       each library's search, with the books of the series and authors it
       matches.

196. **A native comics manager** (owner, 2026-12-05). Comicarr
     identifies in its own library (tags, names, ComicVine) and its
     adapter shares that library; identifying comics is a native
     manager's, `palantarr-comics`, on `crates/manager`: the whole path,
     the archive's folder names, ComicInfo, page counts and hashes,
     keyless; a catalogue optional (ComicVine with a key, MangaDex
     keyless for manga). 185's comics test waits on it. After 183's
     every-datapoint bullet; 180's breadth, Movies being proven.
     **Done** (542f3949, b723293c, 8f5e014e, [Comics](../plugins/palantarr-comics/docs/README.md#identifying-files)):
     `palantarr-comics`, keyless: ComicInfo, the name, the archive's and
     the path's folders, page counts, SHA-1 for moved files.
     **Done** (a41a7439, [MangaDex](../plugins/mangadex-integration/docs/README.md)):
     a keyless MangaDex catalogue for `comic`, manga marked by its
     `format` field. Open: a ComicVine catalogue (recording its answers
     needs a key). 185's comics test **Done** (d9064559), and (7b4fc1fa) a ComicInfo
     `Web` link to a MangaDex title names its id.

197. **Three XML readers.** Found fixing 195, 2026-12-05: Gutenberg reads
     its OPDS with `quick-xml`; newznab and YouTube each parse XML by
     hand, YouTube's helpers a copy of newznab's. One reader, `quick-xml`.
     **Done** in part (aae26f11, [Architecture](developing/palantarr/architecture.md#repository-layout)):
     all three read through `palantarr-xml` (`crates/xml`); malformed XML
     is an error. Open: Plex's recorded answers predate its hubs:
     re-recording needs a server whose library may be published (not a
     personal one).

198. **Viewers: read, play and launch media in palantarr** (owner,
     2026-12-08). Native plugins for the simple formats, integrations for
     the rest, both answering one contribution for the content types they
     claim. An item shows one button with the context's verb (Read, Play,
     Launch); with more than one match the user picks, and the choice is
     remembered as their default. 65's assets and grants and 22's frames
     are the base; per-plugin `item.action` buttons don't scale (N buttons,
     N × M applicability calls).
     - Contract (additive `v1`): a manifest contribution `viewers`
       (`{ id, verb, accepts: [content types], open: component | link }`);
       the core matches asset content types against `accepts` as opaque
       strings; the item envelope carries its assets' content types, so a
       row needs no call. A component viewer asks the host API for a
       short-lived grant URL and never holds the session; a link viewer
       answers `GET /v1/open/{viewer}?item=…` with a URL. **Done**
       (2bb6c670, 529c4341, 4fe149fb, [Contract reference](developing/plugins/reference.md)):
       `Manifest::viewers`, `Viewer` (`Read`/`Play`/`Launch`, `Component`/`Link`),
       `Item::asset_types`, `Plugin::open_viewer` (`GET /v1/open/{viewer}`),
       `/api/v1/contributions` merging, `/api/v1/viewers/{plugin}/{viewer}/open`
       with fail-closed policy and `http:`/`https:` validation, short-lived
       single-asset grant URLs (`POST /api/v1/downloads/.../grant/...` +
       `GET /api/v1/downloads/grant/{token}`), `host.assetGrantUrl`/`itemAssets`/
       `itemProgress`/`saveItemProgress`, and the full-viewport component viewer
       overlay with remembered default picker.
     - A `progress` capability (item, opaque position, user): merged on
       read, sent to all on write; reader and server integrations offer it.
       **Done** (2bb6c670, 529c4341, [Public media API](developing/palantarr/media-api.md)):
       `ProgressItem::cursor`, `service::PROGRESS_WRITE` (`ProgressUpdate`),
       and `GET`/`PUT /api/v1/progress/...` + `/api/media/v1/progress/...`
       (merged on read, fanned out to all on write, with fail-closed policy and
       bounds validation).
     - Plugin frames gain `allow="fullscreen; autoplay; gamepad"`, and
       cross-origin isolation where a viewer needs SharedArrayBuffer.
       **Done** in part (2bb6c670, 4fe149fb): `allow="fullscreen; autoplay; gamepad"`
       and viewer `mediaOrigin` CSP added in `web/lib/frame.js`.
       **Deferred** (assumed): cross-origin isolation, until a viewer
       needs SharedArrayBuffer.
     - Order: the contract and `progress`; `palantarr-player` (direct play:
       `<video>`/`<audio>` with Range, SRT to WebVTT); `palantarr-reader`
       (CBZ by Range over the central directory, CBR through compcol built
       to wasm, then EPUB and PDF by wrapping existing readers); link
       viewers in the integrations; `emulatorjs-integration`; transcoding
       last (linked to the media servers until then). **Done** in part
       (828a4d2f, 0cd0de29, 5e395aa1, [Player](../plugins/palantarr-player/docs/README.md),
       [Reader](../plugins/palantarr-reader/docs/README.md)): `palantarr-player`
       (direct-play `<video>`/`<audio>`, SRT→WebVTT, progress sync, docked audio),
       link viewers across `jellyfin`, `plex`, `kavita`, `komga`, `audiobookshelf`,
       `navidrome`, and `romm`, `palantarr-reader` (Range-based CBZ & EPUB,
       vendored PDF.js viewer, progress sync), and `emulatorjs-integration`
       (b0aedc53, 86516f0c, [EmulatorJS](../plugins/emulatorjs-integration/docs/README.md):
       EmulatorJS framed, GB, GBC, GBA and NES, the ROM by grant URL, per-user
       save states, keyboard and gamepad). **Deferred** (assumed):
       transcoding, last as ordered, after depth before breadth's Movies;
       linked to the media servers until then.
     - Emulators: only cores whose licences allow it; BIOS files are the
       user's; saves stored per `User::id`; always framed, the ROM by grant
       URL; an exit chord. **Done** (ffcff1e5, [EmulatorJS](../plugins/emulatorjs-integration/docs/README.md)): cores by licence, no BIOS bundled, saves per user, framed, the ROM by grant; a viewer's `input: captured` keeps keys and pad, closed by Esc held or Select+Start.
     - Music across routes needs a generic shell "dock" slot. **Done**
       (828a4d2f), then replaced by the viewer overlay's docked state (217,
       218): any viewer docks, so the slot and `host.dockAudio` are gone.

199. **Keyboard, remote and gamepad navigation** (owner, 2026-12-08). The
     same `web/` UI (principle 4).
     - A spatial focus manager in `web/lib`: arrows move to the nearest
       control in that direction; every control a real button or link,
       with a clear focus ring in `linear.css`. **Done** (0aa88b79,
       7ff6b569, [Using palantarr](operating/using.md#getting-around)):
       `web/lib/spatial.js` and `:focus-visible`; every control a real
       button or link, a row opening by its title, a button whose click
       covers the row (`.row-open`), and `web/tests/controls.test.mjs`
       holds every click or key handler to a button or link.
     - Escape, Backspace and a remote's Back go back a route; the Gamepad
       API maps the d-pad and A/B to the same keys. **Done** (0aa88b79):
       Escape is Back only with nothing open to close.
     - Framed plugins: a focus handoff in the host API (the frame reports
       focus leaving an edge; the shell moves on and can hand it back), so
       a frame never traps the remote.
       **Done** (61a31f29): the frame runs `spatial.js` too (sent, as
       `el.js` is); an arrow with nowhere to go in it moves on from the
       frame in the shell, focus moved into one lands by that edge, and a
       pad's keys and Back reach through.
     - A premade "TV" custom frontend (68): large type, nothing hover-only.
       **Done** (0a805899, [Library](../plugins/library/docs/README.md#the-tv-frontend)):
       a frontend's `large` zooms the page, plugins' screens too; Library
       offers TV (its view and search). The app menu's entries are
       buttons, and `web/tests/hover.test.mjs` holds each hover that shows
       another element to a focus variant.
     - Gate: a keyboard-only e2e pass for each screen.
       **Done** (6d0fbaf8, 960b19a7, 1ea99d2b, 1f440170, d4f03e69): every
       screen each user is offered, walked from its sidebar link by arrows
       alone (`screens.spec.mjs`). What it found: fields and lists hid the
       focus ring; focus came into a frame before its screen drew, or kept
       on a control drawn again, was lost; screens in a shadow root were
       out of reach (9de455d5); an arrow on a closed list changed it (a
       user's role, on Users), so a list or slider is passed (2f9ca77c);
       Escape closing a frame's own popup went back (9de455d5).
       Open: the media API spec's grant stream answered 502 once under
       `verify`'s load (passes alone).
     - TV devices come with 16, on the same Tauri build. **Deferred**
       (assumed): with 16.

200. **A public media API** (owner, 2026-12-08): clients that aren't plugins
     use what palantarr merges.
     - Login for scripts and apps stays the deployment's (principle 5): a
       chart option for oauth2-proxy's `--skip-jwt-bearer-tokens`, and how
       to create a client documented. **Done** (8ea32034,
       [Public media API](developing/palantarr/media-api.md),
       [Users and login](administering/users-and-login.md)): `auth.bearerTokens`
       (`enabled`, `extraAudiences`) in the Helm chart.
     - Split the app API: a public media API (library, search, calendar,
       assets, progress, events), versioned and additive like the
       contract; admin endpoints stay internal. **Done** in part (8ea32034,
       [Public media API](developing/palantarr/media-api.md)): `/api/media/v1`
       exposes `media-types`, `library`, `library/summary`, `library/page`,
       `search`, `calendar`, `downloads/.../{assets,file,bundle}`, and
       `events` with auth, policy, and frontend scope enforcement while admin
       routes stay on `/api/v1` only. **Done** (2bb6c670): `progress`.
     - An OpenAPI document for the public half, from the same schemas.
       **Done** (8ea32034,
       [Public media API](developing/palantarr/media-api.md)): OpenAPI 3.1.0
       generated from `crates/api` and `crates/sdk` via `schemars`, verified
       by `palantarr-api`'s `openapi` test and served at
       `GET /api/media/v1/openapi.json`.
     - Outgoing webhooks: a `notifications` adapter (a format in a setting).
       **Done** (a928ef00, [Notifications](../plugins/notifications/docs/README.md)):
       the `webhook` channel, JSON with a bearer or named header.
     - Protocol servers: a Subsonic-compatible `palantarr-<name>` plugin
       after OPDS. **Deferred** (assumed 2026-12-12): a new plugin, after
       the Order's "no new plugins until then".

201. **Security review at a50dbb6** (2026-12-08), against
     [Security](administering/security.md). Each fix starts as a failing
     test.
     - **SR1** A token holder captures an installer-bound id while it's
       live elsewhere, with its trust and approvals. **Done** in part
       (cf8980d6): a token registers only the id it was derived for.
       Open: an installer binding beats liveness; trust and approvals are
       recorded only once the bound URL registers. **Done** (10a25785,
       [Security](administering/security.md)): a binding holds live or
       stopped; the installer's bind drops a holder elsewhere before trust
       and approvals are recorded, so only the bound URL ever gets them.
     - **SR2** A new plugin is on for every service it offers (also 203's
       R7). **Done** (cf8980d6, [Security](administering/security.md)):
       186's H5; new ids start off unless deployed, hosted or installed.
     - **SR3** Official images and Wasm are signed by the reusable
       `images.yml`, verifiers expect `ci.yml` (suspected). Expect
       `images.yml@…` for images and Wasm; test against a real signature.
       **Done** (5d6cff84, [Security](administering/security.md)): the
       registry index and the admission policy expect `images.yml` for
       images and Wasm (the SAN is the called workflow's ref); charts stay
       `ci.yml`'s. Unproven until CI signs a real artifact.
     - **SR4** Any plugin's `download.completed` makes a manager import any
       path. Confine to `downloadsRoot` and mapped paths; accept it only
       from download providers; drop Games' any-file rule. With **SR19**:
       remote path mapping keeps `..`. **Done** in part (f1309f8a,
       [Storage](administering/storage.md)): the managers' side; paths
       confined on the event and `download.import`, mapped by the
       reporting plugin, Games takes only game files. SR19 **Done**
       (f1309f8a): a `..` fits no mapping. The server's side **Done**
       (0c25cb8d, [Security](administering/security.md#plugins)): a
       download's end only from a plugin offering `download.submit`.
       Matching a grab's client and id: **Won't do** (assumed 2026-12-08,
       owner to review): a manager imports its own or nobody's, and only a
       download plugin reports one. f13121f2: `download.import`, a call an
       admin approved (the Inbox's), isn't confined.
     - **SR5** `heard_by` calls the emitter's `lookup` with each connected
       user's grant: a plugin harvests grants by emitting. No user grant
       there; `emit` rate-limited. **Done** (3434dd64,
       [Security](administering/security.md#the-browser)): the item is
       looked up once per event, as the server; past its rate, `429`.
     - **SR6** Event subscriptions need no approval and carry payloads and
       user emails. Approve them like needs; `users` only with
       `manage_users`. **Done** (6456cdae,
       [Security](administering/security.md#plugins)): each pattern is an
       approval (`hears.<pattern>`); `users` only to a plugin acting with
       `manage_users`.
     - **SR7** A hosted plugin's failed request logs its URL, key included.
       `without_url()`. **Done** (32e7352a,
       [Security](administering/security.md#signing--supply-chain-verification)):
       logged and told without its URL.
     - **SR8** Notifications' personal webhook reaches internal addresses.
       `Reach::Public` for user URLs. **Done** (59c748dd,
       [Notifications](../plugins/notifications/docs/operating.md)): a
       user's webhook goes out by a public-reach client, redirects included.
     - **SR9** The downloaders' `allowedHosts` is bypassed with a backslash
       (`https://evil.org\@example.org/`), and checked on the first hop
       only. Parse with `url::Url`; check every hop. The backslash **Done**
       (e239f25d, [HTTP download](../plugins/palantarr-http-download/docs/README.md)):
       judged and handed on as `url::Url` reads it. Every hop **Done**
       (59c748dd, [HTTP download](../plugins/palantarr-http-download/docs/README.md)):
       the SDK client's judge holds every redirect to `allowedHosts`.
     - **SR10** A need named `acts-with.<permission>` is an admin approval
       in disguise. Refuse needs and offers starting `acts-with.`.
       **Done** (4447e639, [Security](administering/security.md#plugins)):
       a need or offer starting `acts-with.` or `hears.` is refused at
       registration.
     - **SR11** With login on and no `PALANTARR_ADMINS`, the first sign-in
       is admin (also R6). Refuse to start with login on and no admins.
       **Done** (9b2dd78d, [Users and login](administering/users-and-login.md#assigning-admins)):
       the server refuses to start, the chart to render and Compose's
       login overlay to start without them.
     - **SR12** serde_json RUSTSEC-2026-0649/-0650. **Done** (1a42c37b):
       1.0.157.
     - **SR13** A CPU-bound hosted plugin holds a tokio worker until its
       epoch deadline traps (also R4, rated high). Yield on the epoch
       (`epoch_deadline_async_yield_and_update`) with an overall deadline;
       the docs' deadline (GD5) follows the code. **Done** (22d4eb44,
       [Security](administering/security.md#signing--supply-chain-verification)):
       the epoch ticks on its own thread, a guest yields at every tick and
       traps at its call's deadline.
     - **SR32** Login headers trusted on network position alone (also R5).
       A shared secret between the proxy and the server. **Done**
       (190e2294, [Security](administering/security.md#users)): the web
       app sends `PALANTARR_LOGIN_SECRET` beside the user's headers, and
       the server takes them only with it; the chart's bootstrap Job makes
       it, Compose's login overlay takes it from `.env`. The web app's
       port stays the boundary.
     - Lows, by area:
       - Wasm host: SR14 (the memory cap per memory, 100 memories), SR18
         (under `strict`, UI-installed modules fail after a restart),
         SR35 (settings and the host key injected on unauthenticated
         paths; one non-ASCII setting drops all). SR14 **Done** (bafdb5cf,
         [Security](administering/security.md#signing--supply-chain-verification)):
         the cap is for a call's memories together. SR18 **Done**
         (1acf4c17, [Security](administering/security.md#signing--supply-chain-verification)):
         a restart takes the signature verified at install (its install
         record pinned to that digest, its module to its hash); under
         `strict`, one installed unverified is refused. SR35 **Done**
         (a62f7a9e, [Security](administering/security.md#signing--supply-chain-verification)):
         settings and the key only on calls made with the key; settings
         sent as ASCII-escaped JSON.
       - Signing and installs: SR15 (`auto` treats Docker Hub short names,
         short in-cluster hosts and `:dev` as local), SR17 (the registry
         auth realm fetched unchecked), SR36 (`*` in signer patterns
         crosses `/` and `@`), SR37 (signatures bind no version), and the
         cold review's: `file://` installs read whole, `WASM_MAX` 128 MiB
         against `MAX_WASM_BYTES` 64 MiB. SR15 **Done** (69fb5f9c,
         [Security](administering/security.md#signing--supply-chain-verification)):
         local is a file, a path or loopback; short names and `:dev` are
         remote. SR17 **Done** (9f715ad8, [Security](administering/security.md#signing--supply-chain-verification)):
         a realm off the registry's origin only over its scheme, public
         only. SR36 **Done** (c32df7a1, [Security](administering/security.md#signing--supply-chain-verification)):
         `*` within one segment. SR37 **Done** (0732c99d,
         [Security](administering/security.md#signing--supply-chain-verification)):
         a signature binding `org.opencontainers.image.version` must bind
         the version installed; one binding none is held to its digest
         (assumed 2026-12-08, owner to review; a release's images are
         signed with their version since 606a989d). The cold review's **Done** (5a646cfb,
         [Plugins](administering/plugins.md#in-process-and-standalone-plugins)):
         one `WASM_MAX`, 64 MiB, and a file read no further.
       - Registry: SR26 (`Bound` names another plugin's URL), SR31 (no cap
         on bound ids), SR33 (`Plugin` derives `Debug` with its key), SR30
         (the Doctor shows plugin URLs to any user; `?fresh=true` for
         anyone). SR33 **Done** (18a46989,
         [Security](administering/security.md#secrets)): printed with
         whether it has a key, not the key. SR26 **Done** (02c3ba06,
         [Security](administering/security.md#plugins)): the refusal says
         another URL holds the id; a name that doesn't resolve, or resolves
         somewhere refused, is told as nothing answering (`502`). SR30
         **Done** (beb58c6c, [Plugins](administering/plugins.md#health-checks-doctor)):
         URLs shown, and `fresh` honoured, only for `manage_plugins`; a
         failed call told without its URL. SR31 **Done** by cf8980d6
         (assumed 2026-12-08, owner to review,
         [Security](administering/security.md#plugins)): a token registers
         only the id it was derived for, so a holder binds only the ids it
         has tokens for, and an admin forgets a squatted one; no count cap.
       - Settings: SR16 (a stored list masked by the current manifest's
         kinds: a secret re-declared `Text` reaches the browser). **Done**
         (58da9a51, [Security](administering/security.md#secrets)): a
         sealed list keeps which fields were secret; the browser is masked
         by those and by what's declared secret now.
       - Files: SR20 (file-ops follows symlinks after checking; suspected).
         **Done** (77b68d77, [Storage](administering/storage.md)): confirmed
         by a test (a link in a download was listed and imported, its target
         copied); listing reads each entry's own type and an import's source
         is a regular file itself. Left: `safe_join`/`recycle_file` check a
         path then use it (a link swapped in between), which only an
         `openat`-style API would close.
       - Web: SR21 (a frame's `img-src` is the app origin), SR22 (store
         links unvalidated), SR38 (without login, anything on loopback :80
         passes CORS), SR39 (the app CSP's `img-src`/`connect-src`; no HSTS
         or Permissions-Policy). **Done** (06599bc3,
         [Security](administering/security.md#the-browser)): frames' images
         from each plugin's image proxy; store links only `http(s)`; the
         apps' origin `https://tauri.localhost`; the web app's policy takes
         nothing over plain http (the desktop's still does, for its embedded
         server and servers its user names), with a Permissions-Policy.
         SR39's HSTS is the Chart's.
       - Chart: SR23 (the sigstore engine needs a namespace label the chart
         doesn't set), SR28 (header strips need `configuration-snippet`),
         SR29 (e-reader basic auth: no rate limit, weak hashes, a name
         matching an admin email is admin). **Done** in part (f554d13c,
         [Users and login](administering/users-and-login.md#apps-that-sign-in-with-a-password)):
         SR23, an install into a namespace without the label is refused
         (`lookup`: `helm template` renders regardless; the pass policy
         stays cluster-wide, by digest); SR28, no snippets: a login's
         auth-url replaces the headers, nginx with nothing to set the user
         won't render; SR29, a rate per client (chart and Compose) and
         bcrypt only in `htpasswd` (an `existingSecret` or Compose's file
         isn't checked); SR39's HSTS, Traefik's Middleware with TLS. SR29's
         admin name **Won't do** (assumed, to review): `htpasswd` is the
         operator's, who names the admins too; an e-reader signed in as an
         admin is how an admin reads. SR37's version: tag builds sign with
         it (606a989d).
       - Limits: SR27 (64 MiB error bodies, × providers in merge mode;
         unthrottled `POST /events`). **Done** (3b7adb60,
         [Plugin API](developing/plugins/plugin-api-and-policies.md)): an
         error read to 8 KiB, past it only its status told; a `merge` or
         `all` call's answers together held to one answer's 64 MiB (assumed
         2026-12-08, owner to review: the limits). `POST /events` was
         already rate-limited by SR5 (3434dd64).
       - Outbound: SR34 (`::a.b.c.d`, `2002::/16`, `fec0::/10` count as
         public). **Done** (733c0c93, 705cf343,
         [Security](administering/security.md#signing--supply-chain-verification)):
         IPv4-compatible and 6to4 addresses are judged as the IPv4 address
         they carry; site-local isn't public.
       - Requests: SR40 (an empty `requests/status` list skips approval).
         **Done** (5dc4a910,
         [Plugin API](developing/plugins/plugin-api-and-policies.md)): an
         empty list is answered `[]`, nobody asked; the target is one
         switched on for requests, as for a user.
       - CI: SR24 (publishing doesn't need `supply-chain` and `charts`),
         SR25 (`cancel-in-progress` can leave main unsigned), SR41
         (`$TEST_FILTER` word-split with secrets set; `GITHUB_TOKEN` inline;
         unpinned cargo-deny/audit; unsigned desktop installers; `pages.yml`
         from any branch). **Done** (09f45902,
         [Security](administering/security.md#signing--supply-chain-verification)):
         publishing waits for every check; only a pull request's run is
         cancelled; the live tests take a checked test name; secrets reach
         scripts by env; installed tools pinned; Pages from main only.
         SR41's desktop installers **Blocked**: signing needs the owner's
         code-signing certificates (Windows, macOS).
       - Desktop: SR42 (the sealing key file's permissions unchecked on
         Windows); `cli/login.rs` writes then chmods, and reads a corrupt
         file as empty. **Done** (705691d7, f7215bed,
         [Security](administering/security.md#secrets)): on Windows a key
         file is made with an access list of its owner, and one others can
         read is refused; the CLI's logins are a new `0600` file put in
         place, and a corrupt one is an error, left alone.
       - SDK: the `MOVIEHASH` name. **Done** (871801e4,
         [Contract](developing/plugins/contract.md)): `file_hash::SIZE_ENDS_64K`
         (`size-ends-64k`); the outside-names check refuses `moviehash`
         outside integrations.
     **Done** (every bullet except SR41's desktop installer signing, which is
     **Blocked** on owner code-signing certificates, and SR29's admin name,
     which is **Won't do**; [Security](administering/security.md)).

202. **Research review at a50dbb6** (2026-12-07).
     - **NS1** is 201's SR9.
     - **NX1** The outside-names check read the schemes from a moved file.
       **Done** (64927427), the NX1 bullet: found anywhere under `crates/sdk/src`, failing
       when none are; the leaks it hid renamed (204's GX1, GX2).
     - **NS2** `identify.hints` is offered for every media type, so Comics
       sends archive hashes and names to services for films. Offer per
       media type. **Done** (70158f38,
       [Contract](developing/plugins/contract.md)): a provider's manifest
       names its media types; OpenSubtitles and srrDB offer films and
       series only.
     - **NS3** The shared XML reader has no depth limit. Refuse past a
       fixed depth. **Done** (e26c0416,
       [Architecture](developing/palantarr/architecture.md)): nesting past
       `MAX_DEPTH` (256) is an error.
     - **NQ2** TV lost its unknown-quality guard: a library whose names
       carry no quality is downloaded again. Decide it once, in the
       quality plugin, for every manager. **Done** (efbeadaa,
       [Palantarr Quality](../plugins/palantarr-quality/docs/README.md)):
       a quality not known meets the cutoff; Movies had the same hole, not
       the rule.
     - A case-only settings change keeps a stored secret (`same_place`
       lowercases every string). **Done** (23588a05,
       [Security](administering/security.md#secrets)): only a URL's scheme
       and host compare without case.
     - **ND1** Movies' real-library run was generated files and one
       Archive download, by hand. Say what ran. **Done** (eaa9b5c8), the
       ND1 bullet: the Order, 185, 187 and the Roadmap say what ran; 187's
       bullet keeps the client, the media server and the blocklist open.
     - **ND2** Project status grades every native manager Prototype and
       leaves out Comics and the Inbox. Grade from what the e2e tests run.
       **Done** in part (eaa9b5c8,
       [Project status](PROJECT_STATUS.md#plugin-maturity)): Comics,
       Quality and the Inbox listed, and what the stack and live tests run
       of each. Open: the grades, `registry/index.yaml`'s statuses (the
       managers have no upstream for "tested against its upstream" to
       mean), and D5's check that a plugin the live suite runs isn't
       graded Prototype. **Done** (1fef7cae,
       [Project status](PROJECT_STATUS.md#plugin-maturity)): a native
       plugin's upstream is what it reads and fetches; graded tested
       against it exactly when the live suite runs it, which
       `check-maturity.mjs` holds, with the page to the index.
     - **ND3** The Roadmap's Now is empty while the Order lists 183, 180
       and 185; no headline for Comics, the Inbox or identifying.
       **Done** (eaa9b5c8, [Roadmap](ROADMAP.md)), the ND3 bullet: Comics
       and the Inbox in Done, identifying (183, 184) in Later; Now is the
       reviews' security (201), the Order's top.
     - **ND4** 163's "no Rust file over 1,000 lines" and 188's Done marks
       the code contradicts (P1, P5, P6, D4, D9, D10, D11, Q7, Q10, Q11,
       X1, X3, X4, X5); Done notes without a sha. Re-check each; reopen
       what doesn't hold. **Done** (eaa9b5c8), the ND4 bullet: each of the
       fourteen re-read and reopened in part with what's open (D9 fixed);
       163's splits and CRAP check say what holds; shas added where found.
       Left without one: 22, 47 and 195's own **Done** line: **Done**:
       each has its commits.
     - **NX2** MangaDex is a second, hand-written catalogue (its search
       limit drifted, no stale-cache fallback). `Catalogue`'s calendar,
       discover and artwork optional, then MangaDex on it. **Done**
       (57d3c01c, [MangaDex](../plugins/mangadex-integration/docs/README.md)):
       its stale fallback was already the shared cache's.
     - **NP1** Comics and Games identify each download twice. Pass the
       candidates through, as Movies does. **Done** (f7d209b1): a download
       with no title of its own is identified once
       (`Doubt::candidates_of`), its candidates weighed for the title it's
       filed as (`Doubt::of_import`).
     - **NX3** Capability names and schemes written as literals beside
       their constants; MangaDex's `mangaupdates` and `kitsu` not in
       `scheme`. **Done** (5ea332f2, ad86632f, 73d7a86d,
       [Contract](developing/plugins/contract.md#items-and-fields)): every
       shared service is a `service` constant, the literals and crates'
       copies gone; `mangaupdates` and `kitsu` are MangaDex's own
       constants, as only it names them.
     - **NX4** `Showcase` repeats the part traits. **Done** (82f7ee31,
       [Rust](developing/plugins/rust.md)): a demo plugin implements
       `Views`, `Datasets` and `Requests`; `Shown` passes on what its `Demo`
       doesn't answer.
     - **NQ1** A first scan sends every file to hint providers in one 15 s
       call and never reads `failures`; every file is hashed before a
       provider is known. Chunk, report failures, hash only when granted.
       **Done** (1ceca5ef, [Contract](developing/plugins/contract.md)):
       `HINTS_PER_CALL` items a call, each batch hashed as it's asked;
       asking stops when nobody answers, it isn't granted or the server
       fails; failures and unreadable answers are the scan's failures.
     - **NQ3** Errors dropped in shared paths: `emit` (with GC10), an
       unparseable queue answer, partial hint failures, the Inbox's
       unreadable identifier answer.
       **Done** (43601c51, 1ceca5ef, [Inbox](../plugins/inbox/docs/README.md)):
       `emit` logs; a queue answer that isn't one fails the downloads when
       it's the only one, else it's logged; hint failures as NQ1; the
       Inbox's unreadable answer is unanswered, the file asked again.
     - **NQ4** MangaDex caches a title without chapters for a day after a
       429. **Done** (c7b0ec4c,
       [MangaDex](../plugins/mangadex-integration/docs/README.md)): answered
       without them, not cached; a title kept before is served instead.
     - **NQ5** `check_upstream` and `checked` default to each other.
       `check_upstream` required. **Done** (3f9fe5f4, d8010e71,
       [Rust](developing/plugins/rust.md)): required, pinned by a
       `compile_fail` doctest; an adapter's is its `checked("upstream")`.
     - **NP2** The catalogue answers an unknown capability `BadRequest`;
       the others `Unsupported`. **Done** (4d53f521,
       [Contract](developing/plugins/contract.md)): `Unsupported`.
     - Probe reads only Matroska and MP4, silently. **Done** (913bf8a4,
       [Architecture](developing/palantarr/architecture.md)): AVI and
       MPEG-TS read too; what isn't is `Probed::Unread`, with what its
       first bytes say it is, logged by identify.
     - Ideas, by need: a circuit breaker per upstream; blocklisting a
       failed release by name across indexers; folders in the rename
       pattern; handing a grab to the next client when one rejects it;
       H.266 in release names. All but H.266 **done**: the breaker
       (d4c705ef, 207), the blocklist by release name whatever indexer
       has it (3c24eb56), `/` in a rename pattern, and the broker's `one`
       mode, which asks the next provider when one fails (d316d110).

203. **Cold review at a50dbb6** (2026-12-08).
     - **R1** CI hasn't run since 2026-11-25 (billing; the owner waits for
       it, 2026-12-08). A local gate that runs every CI check, named in
       the docs, until it does. **Done** (dd6ce1b0), the R1 bullet:
       `./palantarr.sh check` runs `.github/scripts/ci.sh`, which `ci.yml`
       calls too ([The dev loop](developing/palantarr/dev-loop.md#before-a-push)).
     - **R2** Live-network e2e tests run in the default
       `cargo test --workspace`. Gate them as the weekly workflow does.
       **Won't do** (dd6ce1b0, [The dev loop](developing/palantarr/dev-loop.md#before-a-push)):
       they're no default member, so `cargo test` (CI's, the gate's) leaves
       them out; `--workspace` names them.
     - **R3** `verify` and the Compose stack check run only on main.
       **Done** (bb806b8d, [The dev loop](developing/palantarr/dev-loop.md#before-a-push)):
       and on a pull request that changes what deploys (`code-changed.sh`'s
       `deploy`), on images built from the workspace job's cache.
     - **R4** is 201's SR13; **R5** its SR32; **R6** its SR11; **R7** its
       SR2.
     - **R8** Broker loop prevention trusts a header the plugin sends; a
       brokered call has no overall deadline. Suspected.
       **Done** (3e7fb814, [Security](administering/security.md)): a
       brokered call answers within one deadline, `one`'s fallbacks
       included. The header part **Won't do**: dropping or changing the
       chain only narrows the caller's own call or starts a fresh one, which
       it may anyway; the server can't tell a nested call from a new one.
     - **R9** Testing a settings entry widens a Wasm plugin's outbound
       allowlist, saved or not.
       **Done** (2e404d65, [Security](administering/security.md)): testing
       an entry opens none of its hosts; a hosted plugin tests it against
       the hosts its saved settings open.
     - **R10** TV: absolute-numbered releases never match a search; no
       scene mapping or alternate titles; one grab per season per search;
       daily shows' wanted dates include the future.
       **Done** in part (65364487, [Palantarr TV](../plugins/palantarr-tv/docs/README.md#brokered-integrations)):
       a release numbered through the series is the episode at that place
       among the catalogue's (specials aside), the title alone searched
       once when a season's search takes nothing; a search grabs until
       nothing wanted is left; a daily show's unaired days aren't wanted.
       **Done** (a02a0967, 0744db4a, [Palantarr TV](../plugins/palantarr-tv/docs/README.md#brokered-integrations)):
       a catalogue gives a title's other names (`CatalogueTitle.aliases`;
       TMDB's original and alternative titles, MangaDex's), and a release
       or file with no ids is the series by any of them; an episode
       carries its catalogue's `absolute` number (TMDB's absolute order
       of one list), preferred to counting. A search asks by the
       title alone, not its other names: **Done** (41846418, [Palantarr Movies](../plugins/palantarr-movies/docs/README.md)):
       a title keeps its catalogue's other names each once (at most 20); with
       nothing taken by its title, a film or a series' season is searched
       for by its first three in turn, and a release by any name is it.
     - **R11** A same-quality PROPER or REPACK is never an upgrade.
       **Done** (bfbb4729, [Palantarr Quality](../plugins/palantarr-quality/docs/README.md)):
       a PROPER (any group) or a REPACK (the group on hand) of the quality
       on hand is an upgrade over a release on hand that's neither, when
       that release is known.
     - **R12** RSS sync is one unpaged pull with no last-seen marker; the
       hourly search has no backoff or per-indexer limit.
       **Done** (5871561a, [Palantarr TV](../plugins/palantarr-tv/docs/README.md#brokered-integrations)):
       each indexer's feed is paged back to the newest release it gave the
       last time, kept per indexer; one failing is backed off, doubling in
       a row, and one asked its most in an hour waits; while one is held
       the others are asked by name and it's said why not.
     - The parser corpus lacks fansub names, absolute numbers,
       `S01E01v2`, "Part" naming and language tags.
       **Done** (2e9076e6, [Palantarr TV](../plugins/palantarr-tv/docs/README.md#episode-parsing--folder-ids)):
       labelled cases for fansub absolute numbers (`- 13`, `S2 - 04`),
       versions (`v2`, read as the group's repack), `Part N` (an episode
       only with no year in the name) and the languages an episode tags.
     - **R13** "Separate services" (SCOPE, principle 2) against Compose's
       default of plugins hosted as Wasm in the server. **Done** (1c1bfaea,
       [Scope](SCOPE.md)): a plugin is a service behind the contract, run
       as its own process or hosted as Wasm; principle 2's wording is the
       owner's call.
     - **R14** Claims an outsider can't check: the README's demo link is
       404 and the images need a login (both until the repo is public).
       **Blocked** on the repository going public (owner, 2026-12-08):
       the links stay as they are.
     - **R15** Replay tests match writes without their body;
       `sabnzbd-integration` has no recorded answers; `web/app.js` and
       `home.js` past 1,000 lines (GC11). The web files **Done** with
       GC11 (ad814739, 02db7a27,
       [Architecture](developing/palantarr/architecture.md#the-web-app)).
       Writes **Done** (ce64ae3a, [Rust plugins](developing/plugins/rust.md#testing-against-what-the-upstream-really-sends)):
       a recorded write is keyed by its body too, the corpora's re-keyed.
       SABnzbd **Done** (904e136d, same page): its cases recorded from a
       seeded SABnzbd (`tools/record-upstream.sh sabnzbd`).

204. **General review at a50dbb6** (2026-12-08).
     - Parity:
       - **GP1** One field id declared with different kinds within a media
         type (`rating`, `status`, book author, audiobook length); the
         first to register wins. SDK constructors for shared fields, and
         a server test that fails on a conflict. **Done** (2ce8b018,
         [Reference](developing/plugins/reference.md#field)):
         `Field::status()`, `authors()` and `runtime()` beside the others,
         used by every plugin declaring them (authors `Tags`, length
         `runtime` minutes); the doctor's `field-kinds` check warns on a
         conflict. **Done** (0482c383, bc5aeb7f, 70c99623, d7cf4833,
         aec51a5f, ee65d81b, [Rust plugins](developing/plugins/rust.md)):
         the demo plugins, the Internet Archive and the book datasets
         fill `authors` and `runtime`, Prowlarr `Field::status()`, and
         games `Field::platform()`; the comparison is the SDK's
         `kind_conflicts`, and `palantarr-conformance --manifests` fails
         CI (`field-kinds.mjs`) on a conflict among the built plugins.
       - **GP2** RomM, Grimmory, Navidrome and Suwayomi fill no
         `external_ids`; Readarr and Audiobookshelf share no scheme.
         **Done** (b2e48f8d,
         [RomM](../plugins/romm-integration/docs/README.md)): from what
         each answers: RomM's IGDB, MobyGames and ScreenScraper ids,
         Grimmory's ISBN, ASIN and Hardcover id, Navidrome's MusicBrainz
         release, Suwayomi's MyAnimeList and AniList track records; a
         Readarr (Chaptarr) audiobook's Audible ASIN as `asin`, now
         `scheme::ASIN`, as Audiobookshelf's. Readarr's own answers carry
         no ISBN or ASIN to share.
       - **GP3** RomM and Grimmory never rescan on `media.available`.
         **Done** (9125c85f,
         [Grimmory](../plugins/grimmory-integration/docs/README.md#new-titles)):
         RomM runs its quick scan of the whole library, Grimmory refreshes
         the library holding the title (by `mediaRoot`), else every one.
       - **GP4** The comic managers broker different capabilities, none
         `problem.report`. A `brokered` module in `crates/comic-series`.
         **Done** (c804c6c0,
         [Kapowarr](../plugins/kapowarr-integration/docs/README.md)):
         Kapowarr and Mylar3 answer history, `media.remove` and
         `problem.report` through it, Kapowarr its queue too; Kapowarr
         searches again for the volume or the issue, Mylar3 for an issue
         only (it searches one series only with everything wanted).
         Comicarr brokers nothing yet: open.
       - **GP5** Sonarr has no `variant` setting. Radarr's into
         `crates/arr-client`. **Done** (1e3e51f8,
         [Sonarr](../plugins/sonarr-integration/docs/README.md#settings)):
         arr-client's `Variant` (setting, reading, serving, tagging), used
         by Radarr and Sonarr.
       - **GP6** Prowlarr and Newznab copy their search-kind table and
         checks; Newznab accepts top-level id aliases; Prowlarr drops
         `grabs` and ids. Into `IndexerSearchRequest`. **Done** (b10d4f41,
         c36ff7b3, [Prowlarr](../plugins/prowlarr-integration/docs/README.md)):
         `search_kind`, `ids_among`, `check` and `paging` on the request; Newznab
         reads `external_ids` only; Prowlarr keeps `grabs` and its IMDb,
         TMDB and TVDB ids.
       - **GP7** The desktop app re-implements server startup: the app
         name untrimmed, its own tracing, no signature policy, no drain on
         shutdown. A shared `start::prepare()`. **Done** (e7e07851,
         [Desktop](administering/desktop.md#desktop-app)): `start::prepare`
         and `start::telemetry` in both, `start::app_name` (trimmed); the
         app stops its server on exit and waits for the drain.
       - **GP8** The in-process server and Compose ignore the media
         volume's `runAsUser/runAsGroup` (docs: GD4).
         **Done** (5a3e49e8, [Storage](administering/storage.md#in-process-plugins)):
         the in-process server runs as `plugins.media.runAs*`; Compose's
         media containers as `PALANTARR_MEDIA_GID`, the user the image's
         (it owns the server's volumes and the plugins' tokens).
       - **GP9** `mediaRoot` and `stalledMinutes` copied across plugins.
         `mediaRoot` **Done** (ddb52096,
         [Architecture](developing/palantarr/architecture.md#repository-layout)):
         `media_root_setting` and `media_root` in `crates/media-server`,
         blank unset everywhere. `stalledMinutes` **Done** (920eeaeb):
         `stalled_setting` and `stalled_minutes` beside `DownloadWatch`.
       - **GP10** The demo fixtures mapped in JS beside the demo plugins'
         Rust. **Done** (f09d61aa, [Contract](developing/plugins/contract.md)):
         a Rust plugin prints its answers (`--answer`, `--fill`, `--app`);
         `.github/scripts/sync-fixtures.mjs` asks the demo plugins for theirs.
         **GP11** Five fixtures unchecked by the shape test. **Done**
         (4a76925b): branding, broker-grants, frontends, home-default and
         jobs checked; a server answer's fixture left out fails it.
       - **GP12** Compose's login has no healthchecks; Helm with Dex
         ignores `emailDomains`.
         **Done** (76e5cbef, [Users and login](administering/users-and-login.md#login)):
         oauth2-proxy (its Alpine build, run as `65532`) and Dex answer
         healthchecks, auth-proxy waits for oauth2-proxy; `auth.emailDomains`
         (from `auth.oidc`) holds with Dex too.
       - **GP13** Helm has no plugin log level. **Done** (d8005afc,
         [Configuration](administering/configuration.md#standalone-plugins)):
         `palantarr-plugin`'s `logLevel`, `palantarr`'s `plugins.logLevel`.
       - **GP14** yt-dlp's image has no ffmpeg for its default format.
         **Done** (a33487ad, [yt-dlp](../plugins/yt-dlp-integration/docs/README.md)):
         a static ffmpeg and ffprobe, pinned by digest, on its PATH.
     - Docs:
       - **GD1** The e-reader password path `/api/v1/images` matches no
         route. **Done** (f1e1bfc2,
         [OPDS](../plugins/palantarr-opds/docs/README.md)): each plugin's
         `/api/v1/plugins/<plugin>/images`, a regex for all on Compose; the
         local stack's values name the demos'.
       - **GD2** The chart's TLS (`auth.cookieSecure`, `ingress.tls`)
         undocumented. **Done** (96a70227,
         [Kubernetes](administering/kubernetes.md#tls)).
       - **GD3** `movies_library`'s documented command lacks
         `--features catalogue`. **Done** (fb80a96a,
         [Live end-to-end tests](developing/palantarr/e2e-tests.md)).
       - **GD4** Storage's chart table lacks `mediaStorage.runAs*`.
         **Done** (2fb28ad1, [Storage](administering/storage.md)): both
         rows; `fsGroup` follows `runAsGroup`.
       - **GD5** The Wasm call deadline: the docs and the code disagree
         (with SR13). **Done** (22d4eb44,
         [Security](administering/security.md#signing--supply-chain-verification)):
         one deadline, stated there; Storage links to it.
       - **GD6** Done notes that don't hold: 163's file sizes, the plugin
         store note's value names, 170 and 171 reopened for D6 and D7
         that 188 doesn't define; the Order's `N, text` entries go
         unchecked by `check-planning.mjs`. **Done** in part (eaa9b5c8):
         163 with ND4; the store note names `server.pluginIndexes` and
         `plugins.env.registry`, and `Builtins::set` as gone; 188 defines
         D6 (done, 46b54e64) and D7 (open), so 170's and 171's reopen
         notes stand. Open: an Order entry citing `N's` (`202's ND1`) goes
         unchecked; `N, text` is checked. **Done** (54319ff7): checked, the
         item cited and each code (one, a range, a group) a finding in it.
       - **GD7** Hand-kept lists: the e2e test table, the default plugins,
         `verify`'s steps. **Done** (fb80a96a, 5ea5742f,
         [Live end-to-end tests](developing/palantarr/e2e-tests.md)): the
         table lists the tests reaching their upstream's metadata service
         (`chaptarr` among them; `paperless` and `kubernetes_prometheus`
         reach only their containers); Desktop and Docker link the default
         plugins; the dev loop says `verify` asserts over HTTP.
       - **GD8** Server chart values in no doc. **Done** (8461b84c,
         [Configuration](administering/configuration.md)): a Chart value
         column, held to the server template by `check-config-docs.mjs`.
       - **GD9** Intervals and progress talk in the docs. **Done**
         (d10bce9e, [Project status](PROJECT_STATUS.md)): the grant's,
         the registry cache's and the drain's numbers dropped (the Wasm
         limits stay on Security, which owns them); the shared-token gap,
         closed by cf8980d6, removed.
     - Code:
       - **GC1** A failed store read unlocks a group's locked frontend.
         Fail closed (503). **Done** (f5d0a46e,
         [Server API](developing/palantarr/server-api.md#groupfrontendlock)):
         `/me`, events, bootstrap and the scope check answer 503.
       - **GC2** Instance settings read four ways, errors and bad data as
         defaults: removed defaults reinstalled, disabled providers back
         on, an admin's data overwritten. One
         `instance_setting_as::<T>() -> Result<Option<T>>`. **Done**
         (63140b6a, [Plugins](administering/plugins.md#providers)): the
         one read; an unreadable order asks no provider, an unreadable
         record installs nothing, frontends and branding refuse to save.
       - **GC3** Per-part fan-outs turn a failure into "empty". **Done** in
         part (a9b181e2): `Discovered.failures`. **Done** (fbcb4dc6,
         866a0377, [TMDB](../plugins/tmdb-integration/docs/README.md),
         [Mylar3](../plugins/mylar3-integration/docs/README.md)): a season
         or episode order TMDB doesn't give fails the lookup, uncached; a
         comic series whose issues weren't read fails the answer
         (`palantarr_comic_series::read_each`), the server's fan-out
         reporting it beside the others'.
       - **GC4** XML/HTML unescaping written four times, two decoding
         twice. `palantarr_xml::unescape`. **Done** (cfb72d37,
         [Architecture](developing/palantarr/architecture.md#repository-layout)):
         `unescape` and `html_text`, each reference read once.
       - **GC5** The managers' integration tests copy their helpers.
         **Done** in part (17e4101f): `broker_answering`,
         `indexer_and_client`, `release` and the grab corpus's case in
         `palantarr_manager::testing`, for Movies, Games and Comics; TV's
         **Done** (da6b4a29).
       - **GC6** Failed web saves swallowed. **Done** (b41543d0, f1fe5871,
         [Using palantarr](operating/using.md#settings-vs-your-settings)):
         a failed save toasts "Not saved" (`saving` in `web/lib/failures.js`);
         the app's start-up reads are settled together and those that failed
         named once.
       - **GC7** UI helpers copied, the media-type colour drifted. **Done**
         in part (7aa1ed84,
         [UI and contributions](developing/plugins/ui-and-contributions.md)):
         `typeColour`, `localDay`, `svgEl`, `permissionLabel` and
         `installLabel` (with Kubernetes) once in `web/lib/el.js`, on the host
         API in the app and a frame alike (`HOST_HELPERS`). **Done**
         (0b0bc7ef, [UI and contributions](developing/plugins/ui-and-contributions.md)):
         the plugin screens take them from the host API, the calendar's
         colour the app's; a test holds every screen to it.
       - **GC8** A test-only `tick_and_wait`; timing-pinned tests. **Done**
         (faa22ccb, 7383eb58): `tick_and_wait` gone, the scheduler's test
         ticks and waits for the recorded runs; absences asserted after a
         positive signal, the deadlines by who failed, and the downloads'
         polls `eventually`. `wanted_import`'s 250 ms wait **done**
         (8336337d): it waits until each plugin has handled the event, as
         the managers' long runs do.
       - **GC9** Registry, reports and the k8s installer answer "none"
         when the host fails. **Done** (9ef6e7ae, 43355192,
         [Plugin store](../plugins/registry/docs/README.md),
         [Plugin API](developing/plugins/plugin-api-and-policies.md)): an
         install with the installer unreadable is refused, one without an
         artifact says why per registry; Reports lists what the server
         didn't answer as `failures` and won't save a name unchecked;
         `GET /api/v1/host` answers 502 when Kubernetes doesn't list.
       - **GC10** `emit`, history reads and the notifications log drop
         errors. `emit` and history reads **Done** (43601c51): logged; a
         history that can't be read records nothing again.
       - **GC11** `web/app.js`, `home.js`'s `renderHomeGrid` and three
         Rust files past their limits. The web's **Done** (ad814739,
         b1f5d615, 02db7a27, f2a89443,
         [Architecture](developing/palantarr/architecture.md#the-web-app)):
         `app.js` split into modules in `web/lib/`, Home into its grid,
         widgets and settings, each function under 100 lines. The Rust
         files **Done** (ce2d7090). `table.js` and `markdown.js` **Done** (0b14bc2b,
         aa28d323, [Architecture](developing/palantarr/architecture.md#the-web-app)):
         `dataTable` split by responsibility over one state object,
         `renderMarkdown` a reader per block.
       - **GC12** Small copies: year-of-date (seven), `HostInstallRequest`
         (seven), LibriVox's `Kept::available`, the request shape (three),
         the personal webhook's `ChannelConfig`. LibriVox's dropped submit
         **Done** (e9a02124): "Not saved". Year-of-date **Done** in part
         (77de7b18): `year_of`; the request shape and `Kept::available`
         **Done** in part (62cda783): `Kept::request`. **Done** (78d97884,
         36df134f, fb960e65): `HostInstallRequest::wasm` and `::image`,
         `ChannelConfig::new`.
       - **GC13** The fallback Plugins table runs only while the store is
         down. **Done** (b1eaa043,
         [Plugins](administering/plugins.md#the-plugins-page)): kept, so
         plugins can always be managed; it says the store isn't running,
         and names states as the store does (`web/lib/plugin-rows.js`,
         tested). Its 65 s quiet threshold is the registry's `QUIET_SECS`
         again.
     - Principles:
       - **GX1, GX2** **Done** (64927427): 202's NX1.
       - **GX3** `llm` bundles WebLLM, a model runtime. A
         `web-llm-integration`; `llm` keeps its HTTP adapters.
       - **GX4** Per-user data kept twice (notifications) or plugin-wide
         (follows): a plugin can't reach its own per-user data outside a
         user call. An owner-keyed route for jobs and events. **Done**
         (67ee3c54, 1119aab7, 36f5ac1c,
         [Settings, checks and storage](developing/plugins/settings-and-storage.md#storage)):
         `/api/v1/store/users/{user}/...` by the plugin's key, its own
         namespace only, and `GET /api/v1/store/users` (`Host::store_of`,
         `store_users`); notifications keeps preferences and digests once,
         as each user's; follows are kept per user.
       - **GX5** The name check exempts `homepage`. **Done** (8cd858ee,
         [Dashboard](../plugins/dashboard/docs/README.md)): `docker` and
         `kubernetes` stay common words.
       - **GX6** The name check skips `palantarr.sh` and `.github/`;
         `palantarr.sh` lists integrations by hand. **Done** (b3716fab,
         [The dev loop](developing/palantarr/dev-loop.md#local-kubernetes-minikube)):
         a plugin's settings are its own variables from its `values.yaml`,
         from the environment or `.env`; the check covers both, its
         exemptions named.
       - **GX7** The conformance crate lists every integration by hand.
         **Done** (f5e8d442): the list is `tests/integrations`', held to
         the plugin folders by `contract-held.test.mjs`.
       - **GX8** The SDK's `scheme` names 14 catalogues. Opaque in the
         contract, declared by each catalogue, the constants in
         `crates/titles`. **Done** (73d7a86d,
         [Contract](developing/plugins/contract.md#items-and-fields)):
         the shared ones in `palantarr_titles::scheme`, one plugin's its
         own constant; the name check exempts none in `crates/sdk`.
       - **GX9** The web demo shows `radarr-integration` films unlabelled.
         **Done** (6f70d8a5,
         [Architecture](developing/palantarr/architecture.md#repository-layout)):
         each one's subtitle says demo; `sync-fixtures.mjs --check` fails on
         an item from a plugin that isn't a demo one without it.
       - **GX10** Per-user UI state in shared `localStorage`. **Done** in
         part (3b50c36a,
         [UI and contributions](developing/plugins/ui-and-contributions.md)):
         the last page and the Plugins table's filters kept under the user's
         id (`web/lib/user-storage.js`); a screen's own through the host
         API's `storage(name)`. **Done** (cadd1a7a,
         [UI and contributions](developing/plugins/ui-and-contributions.md)):
         the library's and calendar's through `storage(name)`; the Pin filter
         reads a `by_media_type` view's `state.<type>` there.
       - **GX11** Inline styles in the UI; the drawer's look in
         `styles.css`. **Done** in part (70a4ff95,
         [Architecture](developing/palantarr/architecture.md#the-web-app)):
         the app's own markup names classes, an inline style kept only for a
         computed value; the drawer drawn in `linear.css`. **Done**
         (698ad966, [UI and contributions](developing/plugins/ui-and-contributions.md)):
         the plugin screens name `linear.css`'s helpers or their own
         `<style>`'s classes; a test holds them to it.
       - **GX12** About 30 in-source test modules allow `unwrap_used`.
         **Done** in part (073b8144): the allows dropped (clippy's
         `allow-unwrap-in-tests` covers test functions), helpers `expect`.
         The rest **Done** (6ff2cccc): readarr's, comic-series',
         kapowarr's, mylar3's, registry's, igdb's and tmdb's.
     - Optimisation:
       - **GO1** Every library page sends the whole library to every
         policy. Cache the filtered list per user, group, library version
         and policy set. **Done** (f2df1bd4,
         [Policies](developing/plugins/plugin-api-and-policies.md#policies)):
         the verdicts kept per user and group, until a library or a policy
         changes or the policies' lifetime passes.
       - **GO2** Each Range request repeats a lookup, a policy check and
         an asset listing. Memoize briefly; join the two fetches. **Done**
         (0eee0cff, [Policies](developing/plugins/plugin-api-and-policies.md#policies)):
         checked and listed together, an allowed download kept for
         `DOWNLOADABLE_FOR`.
       - **GO3** Each image job pulls the layer with every binary.
         **Done** (de6ce9ad, [Architecture](developing/palantarr/architecture.md#images)):
         each image builds from `binary-<image>`, its binary alone, cached
         by the workspace job in a scope of its own.
       - **GO4** The `rust` CI job compiles the workspace twice.
         **Done** (dd4313f9): in cargo-llvm-cov's `show-env`, one build
         serves the tests, doc tests, coverage and binaries; run as CI
         would in a container, `cargo build --bins` compiled no dependency
         again, and the CRAP check held.
       - **GO5** Blocking file work on the async runtime (recycle, walks,
         `download_to`). **Done** (a67421ab, 8bd66737, [Rust plugins](developing/plugins/rust.md)):
         the manager's walks, download listings, imports and recycling, and
         the inbox's walk, go through `blocking()`; `download_to` writes its
         file through a buffer on a blocking thread. In a component they
         run in place.
       - **GO6** Whole-library reads to answer for one item. **Done**
         (494ae07f, [Readarr](../plugins/readarr-integration/docs/README.md)):
         Readarr's one book read by its slug with its author alone;
         Audiobookshelf's recent and discover ask each library for its
         newest, and a search's authors at once; Kavita's count is its
         `Pagination` total; the inbox asks each type's importers at once.
         `kapowarr-integration`'s **done** (b5692f22,
         [Kapowarr](../plugins/kapowarr-integration/docs/README.md)): one
         volume by the query Kapowarr reads as a ComicVine id.
       - **GO7** Plugin UI and docs re-downloaded every time: no ETag.
         **Done** (563200b1, [Contract](developing/plugins/contract.md)):
         a UI or doc file is tagged by its bytes and a kept one is `304`,
         natively and in a component; the server passes `If-None-Match`
         and the tag through.
       - **GO8** Local image builds have no `target/` cache mount.
         **Done** (e3f08be0, [Architecture](developing/palantarr/architecture.md#images)):
         `workspace-build`'s target directory is a cache mount begun from
         `workspace-deps`'.
       - **GO9** The Wasm host recompiles every module, serially, on start.
         **Done** (e5348fb3, [Plugins](administering/plugins.md)): compiled
         components kept by module and engine hash, each loaded only if
         its sealed hash holds (the host's own); what a start didn't use
         is pruned; a start loads several at once.
       - **GO10** No `.dockerignore` for the deps layer; quadratic artwork
         de-duplication; `rust-windows` runs the full suite every push.
         `rust-windows` **Done** (5f29bd3e, [The dev loop](developing/palantarr/dev-loop.md)):
         on version tags, before the images. Open: the deps layer's ignore
         (one ignore file means `workspace-deps` joins
         `workspace-build.Dockerfile`, and `tools/lift-plugin.mjs` with it).
         **Done** (f2608426, [Architecture](developing/palantarr/architecture.md#images)):
         `workspace-deps` is `workspace-build.Dockerfile`'s `deps` stage,
         under its ignore file; the deps and one plugin image built by bake.

205. **Twelve-factor review, fifth pass, at a50dbb6** (2026-12-08).
     - **TF1** A restored install record is refused against a module
       already on disk with another hash. A module whose hash isn't its
       record's is fetched again by its source.
       **Done** (17bf9c4, [Docker](administering/docker.md#storage-and-upgrades)): one missing or another is fetched again.
     - **TF2** A restore onto fresh volumes is asserted nowhere. The
       Compose check installs an in-process demo plugin, backs up, `down
       -v`, restores in `docker.md`'s order and asserts it; `verify` the
       same with `existingSecret`. TF1's failing test at stack level.
       **Done** (ff6a709, 665b60c, [The dev loop](developing/palantarr/dev-loop.md)): Compose over another module of the plugin; `verify` in its namespace made again.
     - **TF3** The released chart is never deployed. On a tag, pin and
       package before `chart-stack`; `verify` installs the `.tgz` that is
       published.
       **Done** (bb806b8d, [The dev loop](developing/palantarr/dev-loop.md#before-a-push)):
       `package-charts` pins and packages once; `verify` installs those
       (`PALANTARR_CHART`), `publish-charts` pushes them unchanged.
     - **TF4** With the Kubernetes installer, a restore onto a new cluster
       loses store-installed plugins. Install records in the store,
       re-applied at start. When the installer is next touched.
       **Done** (0bafc4ff, [Kubernetes](administering/kubernetes.md)):
       `pod_plugins` keeps each image; at start a missing pod is deployed
       again, with the signature verified at install.
     - **TF5** The stack checks assert different things and run `check`
       unlike the docs. Compose asserts the Doctor healthy and runs both
       documented `check` forms.
       **Done** (ff6a709, [Docker](administering/docker.md#storage-and-upgrades)): one Doctor filter for both, `lib/doctor.sh`.
     - Before the first release: the docs say to back up before upgrading.
       **Done** (cce2d2a3, [Docker](administering/docker.md#storage-and-upgrades),
       [Kubernetes](administering/kubernetes.md#versions-and-updates),
       [Desktop](administering/desktop.md#desktop-app)): Compose and the
       chart said it at their upgrade steps; the chart's updates and the
       desktop app now say it too.

206. **Artwork's boundaries, and a dev stack of real media** (owner,
     2026-12-08). The library showed no covers: the local stack's items
     are the demo plugins' (no art by design) and LibriVox's (`image:
     None`, though each links its Archive item).
     - **Decided, artwork**: a cover comes from the plugin holding the
       item (its own art, streamed through `/v1/images`) or from the
       catalogue for its media type, matched by `external_ids` (its
       declared `artwork_schemes` and roles); the core asks the `artwork`
       providers in an admin's order and keeps no copy. Never every plugin
       that can find art, never one all-media artwork plugin, never a
       plugin reaching another's upstream.
       **Done** (ad7670c, [Artwork](developing/plugins/contract.md#artwork)): stated in the contract.
     - LibriVox names its Archive item as an external id (`iarchive`, in
       `palantarr_titles::scheme`); archive-org-integration offers
       `artwork` for that scheme, and streams its own covers through
       `/v1/images` instead of linking archive.org (principle 9).
       **Done** (65189b12, ad7670c, [Internet Archive](../plugins/archive-org-integration/docs/README.md#covers)):
       LibriVox's items, search results, lookups and discover lists name
       `iarchive`, as the Archive's items do; the Archive answers a cover
       reference for it, streamed from `services/img` when shown.
     - Conformance holds every plugin's item images to `/v1/images`
       references, or none.
       **Done** (e6cc752e, a9880d73, [Rust plugins](developing/plugins/rust.md)):
       library, search and lookup items; catalogues' own items, Suwayomi,
       RomM, the *arrs, Seerr and Kapowarr's search results fixed. Gutenberg's
       covers stream too (dff8f4d3). Still linking elsewhere: native
       managers' stored catalogue or import images.
       **Done** (632209af, 6f389646, 280c2970, 0bd46569, 391b1a1e, ced93495, [YouTube](../plugins/youtube-integration/docs/README.md#thumbnails), [Mylar3](../plugins/mylar3-integration/docs/README.md#covers), [Comicarr](../plugins/comicarr-integration/docs/README.md#covers)):
       discover answers are held to it too; YouTube streams its thumbnails,
       Mylar3 (`getArt`) and Comicarr (`/api/metadata/art`) their own
       copies of a series' cover (a search result they haven't has none);
       Seerr's discovered titles and TMDB's and IGDB's discover lists fixed.
       **Done** (31b40121, [Shared media storage](administering/storage.md#beside-the-media)):
       native managers keep no catalogue image; an item's is its art
       beside its files, streamed from their own `/v1/images`, or none
       for the core's artwork providers to fill.
     - Books, audiobooks, comics and music: a catalogue offering artwork
       each (by ISBN, by release), as TMDB does; with 180's breadth.
       Books and audiobooks **done** in part (2026-12-12,
       [Open Library](../plugins/openlibrary-integration/docs/README.md)):
       `openlibrary-integration`, keyless, a cover by ISBN streamed through
       its `/v1/images`; the SDK's `ArtworkResolveRequest::covers` is the
       one rule, the Archive's on it. Open: comics and music. A Wasm
       plugin followed no redirect (Open Library's covers and the
       Archive's images redirect): **done** (c7ee3cb9), its client follows
       them, each hop judged (`http::redirected`, the native rule).
       Music **done** (4f4166bf,
       [Cover Art Archive](../plugins/coverartarchive-integration/docs/README.md)):
       `coverartarchive-integration`, keyless, a front cover by MusicBrainz
       release (`musicbrainz_release`, now in `palantarr_titles::scheme`,
       Navidrome's) else release group (`musicbrainz_release_group`, its
       own), streamed through its `/v1/images`; MusicBrainz isn't asked.
       Open: comics.
     - **Decided, dev stack**: the local stack runs no demo plugins (they
       are the Pages demo's); it tracks real public-domain media through
       the whole loop (request, indexer, palantarr's downloader, import,
       the native manager's library, a media server's refresh), with 185.
       **Done** in part (40a46676, 06c06403,
       [The dev loop](developing/palantarr/dev-loop.md#real-media)): `up`
       runs no demo plugins; `deploy/dev/media.json`'s titles are requested
       through the API, and `verify` waits on them. LibriVox's and
       Gutenberg's are held; the film is fetched but not imported: Movies
       takes a finished download only under its `downloadsRoot`
       (`/media/downloads/movies`), and the HTTP downloader saves under
       `/media/downloads/http` (`remote.rs`'s `arrived`). Comics and
       games have no source for a public-domain file yet.
       **Done** (53f855f8, 9e7bd1c7, [Shared media storage](administering/storage.md#download-categories)):
       palantarr's own downloaders save a download in its category's
       folder under `/media/downloads`, a manager's category being its
       folder's name, so it lands in its `downloadsRoot`. LibriVox's ZIP
       link had a space the HTTP downloader refused, and the refusal was
       swallowed: the link is escaped, and a refusal is in the request.
     - **Decided**: 180's breadth (native managers for books, audiobooks,
       comics and manga) isn't gated on Movies in use; 204's GX6 goes
       ahead, `palantarr.sh` deriving its upstreams, Readarr as
       `READARR_*` (no legacy names).
     - **Decided, art beside the media** (owner, 2026-12-08): a native
       manager keeps a title's art with its files, so media servers and
       palantarr read one copy, and streams it through `/v1/images` from
       there. Where the format carries its own cover, that is the cover
       and nothing is fetched: embedded tags (music, audiobooks), an
       EPUB's cover, a comic archive's first page or `ComicInfo.xml`'s
       front cover. Otherwise each media type's usual sidecar names
       (films and series: `poster.jpg`, `fanart.jpg`, the season and
       episode images, beside `.nfo`; albums and audiobooks:
       `cover.jpg`; series of comics or manga: `cover.jpg`); games
       follow EmulationStation's layout (as its frontends do): a
       system folder's `gamelist.xml`, its media in `images/`,
       `videos/` and `manuals/` beside the ROMs, which the games manager
       reads as a datapoint and writes on import. Each manager's own
       knowledge, with one shared helper for writing sidecars.
       **Done** in part (0dcbe764, 31b40121, cfc7ddf0, 3cd4ffa3, a6286b0c,
       b7fa52b4, [Shared media storage](administering/storage.md#beside-the-media)):
       `palantarr_manager::art` finds a title's art by its names, writes
       it staged and never over a file there, and streams it from disk
       (an image, or a comic archive's own cover). Movies reads a film's
       poster and brings the one its release came with; TV a series
       folder's poster; Comics an issue's own cover (ComicInfo's front
       cover, else its first page; a CBZ's) and writes its series
       folder's `cover` from the first issue; Games reads a system's
       `gamelist.xml` (a ROM's name, year and art) and `images/`, and adds
       an imported game to it. Open: CBR and CB7 covers, audio and EPUB
       covers (no native manager for them). CBR's and CB7's **done**
       (d8c5d9e7, [Comics](../plugins/palantarr-comics/docs/README.md)):
       a CB7's entry unpacks when its solid block up to it is 32 MiB at
       most.
       **Done** (f68c8612, 2daaa6a3, 9773d81d, 7109d422, [Shared media storage](administering/storage.md#beside-the-media), [Artwork](developing/plugins/contract.md#artwork)):
       a plugin reads an `artwork` provider's image through the server
       (`GET /api/v1/plugin-images/{plugin}/{ref}` on the plugin port,
       `Host::plugin_image`): of a provider serving its media type, to a
       plugin whose need of `artwork` an admin approved; at most 16 MiB,
       nothing kept. `art::fetch` writes what a title's folder lacks on
       import, from the first provider with art in each role: Movies a
       film's `poster` and `fanart`, TV a series'. An item's own image and
       artwork go before a provider's, which fills only what's missing
       (library, search, calendar). A part has an optional `image`; TV
       reads a season's `seasonNN-poster` (or its own folder's poster) and
       an episode's `<file>-thumb`, and the inspector shows a part's.
       Season and episode images aren't fetched: `artwork` answers for a
       title only (assumed, owner to review). A manager's Home widget
       opens its type's library view.
     - A bounded image cache in the web pod, off by default, only if
       hotlinked or proxied sources start throttling.
     - Every library shows real covers, from open media.
       **Done** (13ef38df): in the static demo, thumbnails of open or
       public-domain art, each credited in its plugin's README. Without
       one, their art not open: *Nova the Squirrel* (CC BY-NC-SA), *Give My
       Regards to Black Jack* (its cover's licence disputed), and the
       made-up films.
       **Done** (73df0386, [HTTP directory](../plugins/palantarr-http-directory/docs/README.md)):
       on the dev stack, HTTP directory's files show the picture listed
       beside them, or their source's `cover`, streamed from its site. Three
       of the stack's files changed: a 1939 recording still protected in
       the US, a thesis with no picture, and a podcast whose directory took
       longer to list than a page is waited for.
       **Done** (6d6c0ccf, [Beside the media](administering/storage.md#beside-the-media),
       [Artwork](developing/plugins/contract.md#artwork)): a game or film
       no catalogue has art of gets its release's, which an indexer names
       by an id of its own and serves as `artwork`: HTTP directory's and
       GitHub's, by a source's or project's `cover`. `public_sources` holds
       both to the stack's own settings, live.
       **Done** (29f59790, [Videos](../plugins/palantarr-videos/docs/README.md#covers)):
       a video's cover is the picture beside it, its download's, or the
       artwork sources' by the ids its lookup gave; YouTube offers its
       thumbnails so.
       **Done** (33173937, dc361709, 32f470f5, [Videos](../plugins/palantarr-videos/docs/README.md#covers)):
       a video asked for by its URL is looked up, so the directory listing
       it gives its cover; a BMP is a picture (*Space Rocks*' title screen);
       TV asks by its release's ids too. No picture exists in the projects
       of *Castle*, *Tideline GT* and the test disc.

207. **Slow views** (owner, 2026-12-08). The library screens showed
     "Loading..." and then nothing; the Doctor answered after a long wait,
     all at once. Measured: one plugin whose upstream doesn't answer (a
     media server unreachable from the cluster) holds the library (12s,
     20s for one media type), the calendar (15s) and search to its
     timeout or the view's deadline, on every load; the page renders
     only once the whole answer is in.
     - A plugin failing to answer isn't waited on again: a view answers
       from its recent failure at once, and asks it again on a backoff
       until it answers (202's circuit breaker per upstream).
       **Done** (d4c705ef, [Contract](developing/plugins/contract.md)): the
       library with nothing kept, the calendar and search ask through a
       breaker per plugin and service; one timed out, unreachable or
       answering `5xx` fails the next views at once, "failing since", and
       is retried behind on a doubling wait.
     - The Doctor streams each check as it finishes; its page fills in.
       **Done** (f89d403d, [Plugin API](developing/plugins/plugin-api-and-policies.md)):
       `GET /api/v1/doctor` answers NDJSON, a line per check as it
       finishes, then `{health, checked_at}`; the page draws each row as
       it arrives.
     - Pages render their frame at once and each section as its call
       answers, never all at once behind the slowest.
       **Done** (53814f9a, [Library](../plugins/library/docs/README.md)):
       Home no longer waits for the Doctor; the library's frame, list and
       what's coming up each load on their own, and nothing because plugins
       didn't answer says so.
     - A LibriVox audiobook's Archive cover shows broken in the browser,
       though the server streams it.
       **Done** (c18e1555, [Security](administering/security.md#plugins)):
       a framed screen's requests go without the login; its images now
       come through the host as blob: URLs.
     - A media type's page showed failures from plugins not offering it
       (Plex on Books): its "Coming up" asked every calendar plugin.
       **Done** (9ce4a442, [UI and contributions](developing/plugins/ui-and-contributions.md)):
       the calendar takes `media_type`, as the library does, asking only
       the plugins offering it; a cover that doesn't load is the blank
       one.
     - Merged views scoped to media types ask only the plugins offering
       them (owner ruling).
       **Done** (55c0e253, [Plugin API](developing/plugins/plugin-api-and-policies.md)):
       calendar, library, library page and search take `media_types=a,b`
       and ask only the plugins offering one of them, never the rest; an
       artwork source is asked only about its offer's media types.
     - Contributions scoped by media type and setup (209): Requests,
       Library's types and Download.
       **Done** (ff8d6785, ea5e20ef, [Requests](../plugins/palantarr-requests/docs/README.md)):
       who takes requests for a type is the server's broker answer
       (offering it for the type, switched on, the admin's order), so the
       Request button and routing follow it; a view lists a type only
       where its `services` include one it `reads`; Download needs an
       `assets` offer for the item's type.
     - A plugin reading a merged view asks it for the media types it needs
       (owner ruling: "libraries.where(library => library.mediatype =
       'audiobook')"); the SDK host still sent the old `media_type`.
       **Done** (1f7466a6, [Plugin API](developing/plugins/plugin-api-and-policies.md)):
       the host's library, search and calendar take the media types and
       send `media_types`; the calendar widget, reports, the assistant
       and OPDS ask for theirs and filter nothing afterwards;
       `Kept::request` reads its types from the plugin's manifest.
     - Events crossed media types (owner ruling: "each plugin provide a
       list of the media it supports"): an arrival naming no type went to
       every media server, and Plex and Jellyfin refreshed every library;
       a download's end naming no type was every manager's to import.
       **Done** (d37b1d43, 2586d983, [Contract](developing/plugins/contract.md)):
       a plugin takes `media.available` of the types its manifest
       declares, one naming none is no one's; a media server rescans only
       the libraries of the title's type; a manager takes a download
       naming its type, or naming none, filed under its category.
     - Notifications announce `media.*` with no owner to every user,
       whatever their policies hide; the server's check (who may hear an
       event) isn't on the plugin API yet.
       **Done** (b55e3daa, [Plugin API](developing/plugins/plugin-api-and-policies.md)):
       `POST /api/v1/events/{id}/hearers` (`Host::hearers`) answers which
       users would hear an event live; a user's own notifications go only
       to them. A `media.available` naming no media type is refused.
     **Done** (every bullet).

208. **A download after its import** (owner, 2026-12-08: "what about
     p2p/torrent downloads that expect the media to be seeded?"). An
     import hardlinks a finished download into the library (a copy across
     filesystems, which the manager warns of), so a torrent seeds on from
     its own path with no second copy on disk; only a file already in the
     library is moved. Symlinks are never made or followed. The seed goal
     (the indexer's, else the manager's) goes to the client with the grab.
     Nothing happens after that:
     - A download that isn't seeded (HTTP, Usenet, a video site) keeps a
       second name in the downloads folder forever (a second copy where it
       was copied). Once imported, its client is asked to remove it
       (`download.remove`), or it is moved, not linked.
     - A torrent past its seed goal stays in its client and folder: the
       client says when it's done seeding, and the manager removes it
       then, keeping the library's link.
     - Whether a download seeds is its client's to say, not guessed from
       its protocol by the core.
     **Done** (bdb1cfa5, 414e5bf3, 59ee54a8, [Shared media storage](administering/storage.md#after-an-import)):
     `Download::seeding`, said by a client that seeds (qBittorrent: until it
     stops a torrent with a share limit met), none meaning it doesn't. Once
     an import is whole (TV: none of its files held), the manager asks the
     client that reported it to remove it (`download.remove`), files and
     all unless they're in the library: then, or once the scan finds it's
     done seeding; one gone from its client is forgotten, a failed removal
     said in history and tried again. Removing over moving keeps one rule
     for both cases and clears the client's own entry. Only downloads heard
     finishing are removed, not a scan's or a hand-over's (assumed, owner
     to review); qBittorrent's inactive-seeding limit isn't read, and no
     done-seeding answer is recorded in its corpus (assumed, owner to
     review).

209. **Contributions scoped by media type and setup** (owner, 2026-12-08:
     "it shows 'subtitles', is subtitles for audiobooks a typical
     thing...? or is this more cross contamination. [...] Are we building
     spaghetti?"; ruling: "when these components are scoped within a view,
     they should only have access to what that parent view can access
     anyway"). An audiobook's inspector showed Bazarr's subtitles panel,
     failing "url isn't set": a fill named no media type, the shell drew an
     item slot's fills by slot alone, and a plugin not set up still offered
     its fills.
     - An item fill is for its media types, a plugin not set up adds
       nothing, and a screen reaches only its parent's scope.
       **Done** (6604ea16, 35ec88eb, [UI and contributions](developing/plugins/ui-and-contributions.md)):
       `Fill::media_types` (its plugin's own by default, `"*"` for every
       type; a manifest naming none for an item fill is refused); a plugin
       not set up lists no view, fill, dataset or report and isn't asked
       for their data; a view for a type, or the inspector, makes one scope
       that everything drawn inside it is handed, and an item slot draws
       only its types' fills.
     - Every place the server picks plugins goes through one rule.
       **Done** (266a903a, [Security](administering/security.md#policies-what-a-user-sees)):
       `broker::serving` (offering the capability for the media types,
       set up, switched on) picks for the merged views, requests and their
       status, assets, the broker, artwork, a media type's services and
       the Doctor's required needs; "every type" is said, never an empty
       list. A policy covers its offer's media types and is told of those
       items alone; one failing or not set up refuses what it covers. A
       download's end is taken only for the client's types. The plugins
       list says why a plugin isn't set up.
     **Done** (every bullet).

210. **A request-first frontend** (owner, 2026-12-08: "How do users
     actually make requests? I'm envisioning a user facing frontend
     (backed by our custom frontend logic), and much like a plugin exposes
     reports, etc, it can expose optional frontends. the request frontend
     would be a hor/vert centered textbox, with a dropdown to select media
     type"). A user asked through the Request row action on the app's
     search; the Requests frontend only hosted the management view.
     **Done** (f8b733e0, [Palantarr Requests](../plugins/palantarr-requests/docs/README.md#the-requests-frontend)):
     the **Request media** view, a centred search box held to a media type
     someone takes requests for (the plugin's `types` route), each result
     saying whether it's in the library or asked for already, else
     **Request**; the Requests frontend opens on it, then **My requests**
     (the user's own only), approving and the rules staying in the app's
     **Requests** view.

211. **Browser tests against the deployed stack** (owner, 2026-12-08:
     "worried that despite supposed TDD and integration testing anything i
     actually try and use simply does not work"; ruling: Playwright, in
     `verify` only, a plugin's screen tests in its own folder, the skeleton
     and every screen's specs before any test body). The tests pinned the
     server, the plugins and the stack's HTTP answers, never a browser:
     every library showing every item, Search doing nothing in a frame and
     a backdrop behind a frame all passed them.
     - The skeleton: a pinned Playwright container run by `verify`, real
       Dex sign-ins (an admin and a user), helpers for a view, a plugin's
       frame and the page's errors; traces on failure, no retries.
       **Done** (a5e4b133, 713a63cd, [Browser tests](developing/palantarr/browser-tests.md)).
     - Every screen's specs, from plain use to pushing at its edges, as
       `fixme` entries. **Done** (fa3b915f): 1696 entries in 46 files;
       some 40 bugs found reading the screens, each with an entry.
     - The entries filled in: the every-screen smoke test first, then
       scope, then journeys. Read one by one (22a0d81c, 2026-12-29): of the
       1360 left, 541 were covered by another test and 569 weren't worth
       having, and went; those worth having most are written, and the
       `test.fixme`s left are the rest.
     - Principle 8 to say the UI is tested in a browser (the owner's
       wording to approve).

212. **Bugs the browser specs found** (2026-12-08, 211's reading of every
     screen, fa3b915f). Fixed in this order, each
     from a failing test, its entry filled in where it can run:
     1. Saves that send no body (`host.call` given the fields as its
        options): Activity's Remove and Discover's rules, Dashboard's tiles
        and groups, Notifications' Test and preferences, Custom CSS's Save.
        History puts `?limit=` in its path and never loads. Custom CSS is
        never applied outside its preview. Discover treats a failed rules
        read as none.
        **Done** (020a04e5, 0c54e60c, 4da99834, ead4c289, 57ba8b5c;
        [Browser tests](developing/palantarr/browser-tests.md)): every
        call sends `{ query, body }`, held by a test over every screen;
        History passes its filters as a query; a failed rules read is
        said, with Retry, and nothing saves over it; Dashboard and
        Notifications keep what a save or test said across the redraw.
        Each plugin's entries filled in. Custom CSS outside its preview
        **Done** (b2da6d4c, [Custom CSS](../plugins/custom-css/docs/operating.md)):
        `shell.style` applies trusted in-app stylesheets on load, and
        `custom-css` serves the caller's effective CSS at `app/effective.css`.
     2. Framed screens can't confirm, prompt or download (the sandbox
        allows scripts only): Requests' Decline, Resolve, Report, Removal;
        Reports' Save as yours, Delete, CSV. Host API dialogs and
        downloads, not a looser sandbox. A frame keeps its old colours
        after a theme switch; `host.image` reaches any plugin's images.
        Requests' Approve and Decline can be pressed twice, and fast tab
        clicks draw the wrong tab. Reports' preview has no latest-wins
        guard, a new report overwrites one of the same name, CSV cells can
        start a formula, and its widget blames the demo.
        **Done** (78ed6b0f, 2b3afc41, b60c3abb,
        [Views, screens and docs](developing/plugins/ui-and-contributions.md#a-plugins-screens)):
        the host's `confirm`, `prompt` and `download`, drawn by the shell
        (Requests, Reports and the Store use them; a web test forbids the
        bare ones); a frame re-sent the look on a theme change;
        `host.image` held to its own plugin's images and those the host gave
        it; Requests' decisions held while pending; Reports refusing a name
        clash unless replacing is confirmed, its preview latest-wins, CSV
        cells quoted against formulas, its widget's message.
     3. Links that go nowhere: Home widgets of MeTube, qBittorrent, the
        managers and the books demo. qBittorrent's Pause and Resume need
        only browse; MeTube's `add` skips its scheme check; Bazarr's
        Wanted skips age limits and matches films by title; the games demo
        shares one log between users without one.
        **Done** (6aa9575b, 4f074dca, 35f1306b, 60062654, 6c539ff8,
        bb61afe7, 2daaa6a3,
        [Bazarr](../plugins/bazarr-integration/docs/operating.md)): the
        widgets open their views (managers link to `#view?plugin=library&id=library&type=<type>`);
        Pause and Resume need manage_plugins;
        `add` checks the scheme; Bazarr's Wanted is asked of the policies
        (`runtime::visible`) and a film's panel is the one with its TMDB id
        among Bazarr's films of its title; a user's play log is their own.
     4. The shell: a settings import undone by the next change; a bad
        number clearing a stored setting; an unknown Doctor fill blanking
        the Doctor; a missing doc shown as the app's HTML; a public
        frontend demoting an admin until reload, its branding staying;
        `#constructor` and the like routed and saved; the palette hiding
        failures as "Nothing found", its Escape closing the inspector; the
        Users page reverting to the load-time group; a double Enter
        pinning twice; the dev identity shown while the server acts as
        another; the health light "Checking…" forever; `openExternal`
        without the scheme check; the update banner's name; dialogs
        without Escape or a focus trap; Plugins for a plain user; a
        frontend's Doctor polling; the frontend slug's case; the Store's
        `open=` link; Home's time range saving the whole layout.
        **Done** (78ed6b0f's `openExternal`, aeeb8e47, b220eb0b,
        57fd39af; specs 297bae58, [browser tests](developing/palantarr/browser-tests.md)):
        each as listed; the dev identity removed (the server ignores it);
        a locked user's boot reads only what the frontend reaches.
     5. Screens: Library's filter losing focus and text on reload, Show
        more without a latest-wins guard, a failure wiping the list,
        `open=` finding only the first page; Search's unknown `type=`;
        Calendar's failures shown as an empty month and named by id, its
        widget's default count, links by UTC date; Dashboard's undrawn
        `dashboard.tile` slot; the smaller label and limit mismatches.
        **Done** (cb09d76c,
        77deb4f6, 30beacba, 894909b9,
        [Calendar](../plugins/calendar/docs/operating.md)): each with its
        browser test. Dashboard's undrawn slot dropped (43282373);
        Reports' limit box holds to the 250 rows it shows (113f85ca).
     6. Found filling the entries in (2026-12-29), each with its browser
        test, which passes on a stack with the fix:
        - Withdraw was named only "✕", and pressed twice asked twice.
          **Done** (8a3a6372).
        - Age limits: a field rule that isn't one (`genres deny Horror`)
          was dropped and the rest said to be saved, so what it hid
          showed. Save pressed twice said the limits had changed since
          they were opened. **Done** (490878ab).
        - The Store's `GET listings` answered anyone signed in: the
          sources' addresses, and how each plugin is installed.
          **Done** (490878ab): `manage_plugins`, as its view.
        - The Store's Install and the Inbox's Import, pressed twice, did it
          twice. **Done** (490878ab).
        - A save once the session had ended said "Not saved: HTTP 400", not
          that they were signed out: the login answered the change it was
          sent on to. **Done** (d3382641): no call follows the login's
          redirect, and each says who's to sign in again.
        - Settings opened before the plugins were read said under Providers
          "No service has a live provider", and still did once they were.
          **Done** (d3382641).
        - Two presses making two changes, three times over: **Done**
          (2ab25498) for every screen, `el` holding a button until the work
          its handler returned has ended, and `held` in the host API
          ([UI and contributions](developing/plugins/ui-and-contributions.md)) for a
          listener added without it.
        - Ask, asked again before it had answered, showed the first
          question's answer over the second's. **Done** (7b324134).
        - MeTube's Download and Demo games' Log session did nothing in a
          framed screen, whose sandbox blocks submitting a form. **Done**
          (c31450f8): a button, and Enter in the box; a test holds every
          plugin's screen to it.
        - Calendar: an all-day entry was drawn a day early west of UTC, and
          Next pressed quickly could end on an earlier month's entries.
          **Done** (372b3393).
        - Saved settings and one user's data: no answer of the server's
          carries a stored secret, nor another user's preferences or CSS.
          **Done** (9d7afcb6): held by tests, nothing found.
     **Done** (every bullet).

213. **Library counts, and libraries still empty** (owner, 2026-12-08:
     "would like counts for media libraries. right aligned, low opacity.
     we sitll have no comics, no open files, no games, no movies").
     1. Each media type under Library in the sidebar shows its count
        (`/library/summary`'s total), right-aligned and dimmed; a type
        whose count failed shows none.
        **Done** (3ef160d7, [Using Library](../plugins/library/docs/operating.md)):
        asked at most once a minute, with its browser spec.
     2. The local stack's film: fetched (09:56) before 53f855f8 put a
        manager's downloads in its own folder, it sits in
        `/media/downloads/http` and Movies shows it "downloading" for
        good. A reset clears it. The manager never notices: a title whose
        download ended where it can't be imported stays downloading
        instead of being a problem to look at (with 184's manual import).
        **Done** (521e02c4, [Shared media storage](administering/storage.md#a-download-that-cant-be-imported)):
        a finished download outside the manager's folders, gone, or with
        no file it imports blocklists its release for the title fetching
        it (in its history) and searches again, its files left for a
        manual import; the scan handles a completed download it never heard
        of from the clients' queues, and lets go (unblocklisted) a release
        no client has any more.
     3. Comics, games and open files have no source in
        `deploy/dev/media.json`: comics need a public-domain issue and a
        catalogue that needs no key, games an open-licence game
        (IGDB is configured), open files an HTTP directory source of
        open files. Each licence checked by hand, never an uploader's tag.
        **Done** (ddd9859a, 19c532b1, [The dev loop](developing/palantarr/dev-loop.md#real-media)):
        the Internet Archive indexes comics (its `comics` collection's
        archives) and games (its software), holding neither; Comics asks
        for Hillman's *Pirates Comics* #2 (1950, a Digital Comic Museum
        public-domain issue) with no catalogue, Games for *Anarch* (CC0,
        its `LICENSE` in the zip fetched) by IGDB's id, and HTTP directory
        lists open directories as open files: RFCs, MIT PDOS's papers,
        Debian's and Ubuntu's ISOs, GNU Hello's releases (owner, 2026-12-08:
        a film is a movie, not a generic file; the internet is full of open
        directories), listed, never fetched; a title
        with no `item_id` is only listed. The SD profile is the movies'
        (`mediaTypes`), so a stack whose profiles are stored needs a reset.
        **And** (owner, 2026-12-08: "I expected games would be some of the
        open source content we identified before? gameboy games"): **Done**
        (5351968e, 0e9349d9, [The dev loop](developing/palantarr/dev-loop.md#real-media)):
        Games asks for *Shock Lobster* (zlib) by IGDB's id and *µCity*
        (GPL-3.0+, CC BY-SA 4.0 art; not on IGDB) as `uCity` on the Game Boy
        Color, each licence from its author's repository, found through
        HTTP directory over the Archive's items' listings: a source with
        `library` off only answers indexer searches. Open: *Tobu Tobu Girl*
        (MIT, CC BY 4.0 art; IGDB 57317), whose ROM is `tobu.gb` everywhere,
        so a search by its title finds nothing; a stack whose HTTP directory
        sources are stored needs a reset.
     4. Plex, the owner's, times out from the cluster (502), so the
        library's films and series from it are missing too.
        **Done** (db1cd13a, [The dev loop](developing/palantarr/dev-loop.md#real-media)):
        `up` let only an upstream given as an IP address through its
        plugin's NetworkPolicy; a name on a private address was blocked.
        A name is resolved at `up`, its addresses the policy's peers.
     5. Calendar's week widget failed while one calendar plugin hung: the
        merged view it reads waited the whole view deadline, and the
        widget's call ran out first (principle 3). **Done** (54d6af74,
        [Contract](developing/plugins/contract.md)): a merged view asked on
        the plugin port has half the deadline. `verify` also asked for two
        routes 310b4272 removed: fixed (c8986206).
     6. Games: a title whose releases are named otherwise (*Tobu Tobu
        Girl*'s ROM is `tobu.gb`) is never found by its title; Games could
        search by a title's other names (IGDB's alternative names) too.
        Games' default platforms have no Game Boy or Game Boy Color, so
        `.gb` and `.gbc` aren't known by extension and the folders are
        IGDB's ids (`game-boy`, `game-boy-color`).
        **Done** (f8daa934, [Games](../plugins/palantarr-games/docs/README.md)):
        IGDB's alternative names are a game's aliases; with no release its
        title found taken, Games searches by each in turn, and takes a
        release by any of its names. The Game Boy (`gb`) and Game Boy Color
        (`gbc`) are default platforms, and a request's platform is the one
        configured by the catalogue's name for it. *Tobu Tobu Girl* stays
        unfound: IGDB's other names for it are Japanese only, none `tobu`.
        What names it is where its ROM sits (the Archive's
        `TobuTobuGirlGame`, titled *Tobu Tobu Girl*): **Done** (30a81e27,
        [HTTP directory](../plugins/palantarr-http-directory/docs/README.md)):
        HTTP directory's indexer search now matches every query word against
        the file's name, URL and source name, as its library search does.
     7. Seeded too much (owner, 2026-12-08: "remove anarch"; "open files
        is now too heavy 430 files?? I just meant one or two examples"):
        a source listed its whole directory, with no way to name one file.
        **Done** (71929eb4, cc9ad689, [HTTP directory](../plugins/palantarr-http-directory/docs/README.md)):
        a source's `include` (a filename pattern, `*` and `?`, any case)
        keeps only the files it matches; the stack seeds RFC 1 and Debian
        12's netinst ISO, and no *Anarch*. A stack whose sources are stored,
        or with *Anarch* on its media volume, needs both cleared.
     8. `verify` (2026-12-08): *µCity*'s request failed, the server's item
        check stopped by IGDB refusing `uCity` as an id (422), and the
        Library's browser spec didn't parse (a stray test body after a
        fixme, cb09d76c). **Done** (e90cbdb2, ba4a7ea8): an id that can't be
        IGDB's is no game; the stray lines removed.
     9. NFO sidecars land at the library's root, not beside their files:
        `/media/library/<title>/` for `/media/library/<manager>/<title>/`
        (seen for Movies, Comics and Games).
        **Done** (282ee462, [Shared media storage](administering/storage.md)):
        the managers announced an arrival by their own library's names
        where `media.available` means the media root's; an arrival's folder
        and files now start with its library's folder. The media root is
        taken as the folder holding each manager's `libraryRoot`, no
        setting of its own (a `libraryRoot` that is the media root itself
        would need one).
    10. `verify` again (2026-12-08): the open files' RFC mirror (one listing
        of some 41,000 entries) outlasted a plugin call and `*-netinst.iso`
        matched three ISOs; the age check took any item a limited user saw
        as failing, where the real media has items rated for all ages; a
        fresh install's Doctor failed the managers' storage, their library
        folders not made until an import. **Done** (6483caf9, d6512e9b,
        8f9f78be): the open files are an MIT PDOS thesis and Debian 12's
        netinst ISO, each named whole; the check holds the user to what's
        rated for everyone; a missing library folder is made where its
        volume is mounted. Three browser specs time out (frontends' slug,
        reports' CSV downloads): **Done** (0df71d63): Settings now populates
        admin cards once `api.me()` answers when opened before boot finishes,
        and Reports' CSV specs wait for the preview to be non-empty before
        downloading.
    **Done**, every bullet.

214. **The docs' screenshots by Playwright** (owner, 2026-12-08, from
     211's plan: screenshots a layer of their own on the browser specs'
     selectors). `tools/screenshots/` drives a Windows desktop tool over a
     chrome-less Edge window and finds the sidebar by UI Automation: it
     runs on one machine only, and nothing tells when a screen has drawn.
     The same eight captures (`docs/assets/screenshots/*.png`, Home also
     `assets/screenshot.png`) taken by Playwright in the pinned container
     `tests/e2e/run.sh` uses, against the static demo (`app.html?demo=1`),
     1920x1080, dark; each screen reached and waited for through
     `@palantarr/e2e` and the specs' selector modules, never in the test
     run. `tools/screenshots/` then removed.
     **Done** (6983da37, ac59908f, 8b289807, [Browser tests](developing/palantarr/browser-tests.md#screenshots)):
     `./palantarr.sh screenshots` runs a separate Playwright lane
     (`tests/e2e/screenshots/`) in the pinned container against the moved
     `serve-demo.mjs` (`app.html?demo=1`, 1920x1080, dark), reaching and
     waiting for each screen through `@palantarr/e2e` and the selector
     modules, and `tools/screenshots/` is removed.

215. **UI redesign: library, item sidebar, calendar, navigation** (owner,
     2026-12-10). Five phases in order:
     - **Phase 1: one item sidebar** — **Done** (`83465732`, [Using palantarr](operating/using.md)):
       unified `showItem` and `showEntry` in `web/lib/item.js` with backdrop
       (or blurred darkened poster fallback) and overlapping 2:3 poster,
       actions directly under the title above the fold at 1920x1080,
       overview, kind-driven 2-column/full-width fields grid,
       aliases/variants/parts/files/`item.panel` fills, and collapsed-by-default
       "Details" block for external IDs, "From" and file paths.
     - **Phase 2: calendar** — **Done** (`68385a92`, [Calendar](../plugins/calendar/docs/operating.md)):
       in `plugins/calendar/ui/calendar.js` using EventCalendar's existing
       options (`dayMaxEvents`, `moreLinkContent`): max 3 entries per day +
       `+N more`, collapse >3 same-plugin entries on a day into
       `<media type name> · N` expandable to them, dynamic media type filter
       pills + All (persisted), coloured dot + readable text chips in both
       themes, and clicking opens the shared sidebar.
     - **Phase 3: library "Coming up"** — **Done** (`fe713026`, [Library](../plugins/library/docs/operating.md)):
       remove the trailing "Coming up, next 3 months" list in
       `plugins/library/ui/library.js`; add a persisted `Library | Coming up`
       switch on media-type pages showing upcoming entries soonest first in
       covers/table views with date where year would be, keeping only title
       filter + covers/table switch in Coming up and preserving
       partial-failure notices.
     - **Phase 4: sidebar navigation** — **Done** (`6d1140da`, `c6c8dc62`, `e39ebd46`, `99488a4e`, [UI & contributions](developing/plugins/ui-and-contributions.md)):
       additive `activity` view section in `crates/sdk` rendered as a
       collapsible "Activity" group between main and admin (persisted per
       user); move Dashboard, Reports, Activity and History views to
       `section: activity`; unify `palantarr-requests` into one listed
       "Requests" view with a "New request" button opening the `unlisted`
       request screen; compact pinned sidebar footer to at most two rows.
     - **Phase 5: finish** — **Done** (`336f29b7`, `0be5cb5e`, [Calendar](../plugins/calendar/docs/operating.md), [Library](../plugins/library/docs/operating.md), [Requests](../plugins/palantarr-requests/docs/operating.md)):
       updated operating docs beside each changed plugin, updated demo
       `contributions.json` and regenerated demo UI/doc copies and fixtures
       (`node .github/scripts/demo-files.mjs --check` and `sync-fixtures.mjs --check`
       pass). Its `check` failed in `rust` and `verify` on two browser
       specs, both outside 215: 218 takes them.

216. **The emulator's on-screen controls on a desktop** (2026-12-11, left
     unfinished by another session). EmulatorJS builds its virtual gamepad
     hidden, offers it in its settings only on a touch screen, and its
     buttons listen for touches only. **Done** (f5f09895,
     [EmulatorJS](../plugins/emulatorjs-integration/docs/operating.md)):
     an On-screen controls toggle, which follows EmulatorJS's own setting
     where it has one; a mouse or pen on the pad is passed on as touches.
     Its browser test is in `tests/e2e/specs`, with the rest of the
     emulator's, where 211 has a plugin's own screens in its `e2e/`.

217. **A miniplayer** (owner, 2026-12-11: "our viewer/players/stages 'dock'
     mode with expand/collapse is great, but how about a third option
     (miniplayer) which would be a resizable floating player within the
     ui"). The viewer overlay (`web/lib/viewer-overlay.js`) is full or
     docked; a third state floats over the app in a corner, moved by its
     head and resized from its edge, while the app is used beside it.
     - One overlay, three states by class, as docked is: the viewer's
       frame is never moved or remounted, so a game or video carries on.
     - Dragging or resizing over a framed viewer loses the pointer to the
       frame: the head and handle capture it (`setPointerCapture`) and the
       frame takes no pointer events while they move.
     - Kept within the window, on resize too; its corner and size kept per
       user and media type (audio small, video 16:9, a game its screen).
     - Esc and Back close only the full state, as docked; keyboard: the
       state buttons are buttons, and a moved or resized one by arrows.
     - Narrow screens: no floating; mini falls back to docked.
     **Done** (dc3b18ff,
     [Player](../plugins/palantarr-player/docs/operating.md)): as above. A
     player's own toolbar is inside its 16:9 default, so its video's
     controls show once it's made a little taller.
218. **Gemini's work, reviewed** (owner, 2026-12-11: "review all gemini
     work and ensure it meets our standards"): afe375d8..d80b65d7, 109
     commits, against CLAUDE.md, by five reviewers (security, contract,
     web, viewers, docs). **Done** (this item's commits):
     - Security: the asset grant had its own prefix under `downloads/`,
       which a user's download path could mimic, and answered HTML on the
       app's origin: it moved to `/api/v1/asset-grants/{token}`, served
       `sandbox`. Opening a viewer checked the policy on a plugin the
       caller named, not the viewer's. Discover's cache was shared between
       users. yt-dlp searched any address it was given (now public
       addresses on allowed hosts, with a time limit).
     - Contract: `ViewerVerb` and `ViewerOpen` fall back on a value a
       newer SDK adds, rather than failing the manifest. One content-type
       table, the SDK's (cbz and cbr by their registered types); a link
       viewer opens its own plugin's items only, so the media servers take
       `*/*` (RomM claimed every unknown file); their link is built once,
       in `crates/media-server`, needing `publicUrl`, the item encoded
       (Kavita's carries its real library). `shell.dock` gone; the
       `app/` stylesheet a user's is documented.
     - Licences: SNES dropped (snes9x isn't redistributable); every
       EmulatorJS file pinned by checksum, its licences and NOTICE in the
       image.
     - Reads: no range reads more than a chunk; zip entries past the
       probe's limit aren't listed; the directory listing serves stale for
       an hour at most, and evicts.
     - Silent failures: logged and shown in activity, library, calendar,
       the viewers and palantarr-videos; the viewers share one kit
       (`viewerLoading`, `viewerError`, `readWithProgress`).
     - palantarr-videos imports by hardlink or copy, never overwriting;
       YouTube uses the Data API (an optional key); the dev seed down to
       one video.
     - Docs: what moved; claims the code didn't make good.
     - `palantarr-videos` stays, the owner's call against "no new
       plugins until then" (Order).
     - CLAUDE.md's principle 12 (a539d6ea) stays, the owner's call.
     Open:
     - The viewers' e2e specs move to the plugins' own, with a save
       state's round trip; the emulator's core download shows real
       progress (needs the host's fetch with progress). **Done**
       (1dbce2a0, [browser tests](developing/palantarr/browser-tests.md)):
       the player's and emulator's specs in their plugins, on the kit's
       `openItem`/`openViewer`; the round trip found saves never kept:
       PUT, which a plugin's app doesn't take; a key encoded twice
       (32cbbcd3, `call`'s path is given as it is); a collection name the
       store refuses (8adac79c). And a stale deploy: the workspace build
       now compiles by the sources' checksums (85c9ee1f);
       `host.uiBytes(path, onProgress)`, in a frame too.
     - One ZIP reader for the reader and the emulator; `.viewer-*` CSS
       out of the core's `styles.css`; calendar, library and reports on
       `injectStyle`. **Done** (41328adb): `crates/zip-js`, served by
       both (the emulator's worker in classic form); the core keeps only
       the overlay's and the kit's `.viewer-*` rules.
     - Audiobookshelf's two link viewers need its items' types.
       **Done** (8f8f5fdf): a recording is `audio/*`, an ebook its
       format's type.
     - Activity's list names belong in the SDK; one TTL cache helper
       (LibriVox, activity); palantarr-videos onto `crates/manager`.
       **Done** in part (6579421c): `DISCOVER_LISTS` with labels,
       `palantarr_sdk::TtlCache`. palantarr-videos onto
       `crates/manager`: **left as is** (assumed, owner to confirm). It
       takes the crate's folder walk and asset helpers already; `Keeper`
       fixes a manager's media type at build time, where videos chooses
       its own per instance (its several libraries), needs `Fetched`
       (indexer grabs, which videos has none of) and `Importable`, and its
       import overwrites where videos' never does. Either videos becomes
       `video` with `variant` for its libraries, or `Keeper` splits into
       a base with the type at run time, across the four managers.
     - yt-dlp: DNS rebinding and redirects to private addresses.
       **Done** (cdda2b2b, [yt-dlp](../plugins/yt-dlp-integration/docs/README.md)):
       `palantarr-downloader`'s `Egress`, a proxy that resolves and vets
       each connection; yt-dlp's search and downloads go through it.
     - Tests: notifications' webhooks, CBR backfill; registry SVG
       screenshots the image proxy refuses; UI files' etag hashed once.
       **Done** (737a1c69, e9abbe23, c8fe19b3): `UiFile::file` tags a
       file on disk once per version; webhook refusals over the real save
       route (which let `127.1` and fullwidth digits through: hosts are
       parsed by the `url` crate now) and Comics' CBR cover backfill
       tested; an index's screenshots are PNG, JPEG or WebP
       (`index::screenshot_type`), as the image proxy passes no SVG.
     - 215's `check` drift and two failing browser specs.
     **Done**, every bullet (2026-12-12): `check` and `verify` pass
     (225 browser specs).

219. **The release's twelve-factor gaps** (review of 373541c3,
     2026-12-12; completes 205's TF3 and its back-up bullet).
     - **RF1** On a tag, `verify` deploys the packaged chart with
       `image.tag` set (`minikube-values.yaml`, `palantarr.sh`'s
       `--set image.tag`), which drops the digests: the release's pinned
       images are never pulled or run, and `check-chart-pinned.sh` only
       checks each has one. On a tag, `package-charts` holds every pinned
       digest to the `sha-<commit>` image `verify` runs (`imagetools
       inspect`); a chart with one digest swapped fails. **Done** (727ad417; untested against a real tag: assumes the version and sha tags share a digest).
     - **RF2** Compose's first start (the bundle's default plugins from the
       pinned index, signature-checked) is in no stack check: the Compose
       check blanks `PALANTARR_DEFAULT_PLUGINS`. On a tag it keeps them and
       asserts each installs verified, registers, and the Doctor is
       healthy; an index naming a missing digest fails. **Done** (727ad417; untested against a real bundle).
     - **RF3** The Upgrade sections (Docker, Kubernetes) say back up,
       `check`, upgrade, and that a rollback is the previous release plus
       that backup restored (the old image on migrated data is refused at
       best). `check` uses "the key the server uses" (env or key file). **Done** (904ecf96).

220. **General review at 373541c3** (2026-12-12), against the principles,
     DRY, KISS and TDD; anything already in this file left out.
     - Parity:
       - **MP1** The desktop app's viewers can't stream or run Wasm: grant
         URLs and the frame's `mediaOrigin` resolve against the page
         (`frontendDist`), not `localServerUrl`; Tauri's one CSP lacks
         `'wasm-unsafe-eval'`, `media-src` and `blob:`/`data:` connects;
         `app-policy.test.mjs` compares only shared directives. `api.js`
         exports the API's origin, `host.js` and the overlay use it, the
         Tauri CSP is no narrower than a viewer frame's (a test built from
         `framePolicy`). **Done** (37bb2231).
       - **MP2** (204's GP1, Done, doesn't hold) The first plugin to
         register still sets a field's label, flags and options
         (`merge_fields`; `kind_conflicts` compares kinds): Movies'
         `status` is owned/wanted where Radarr's is its release state;
         `genres` sorted/grouped or not, labelled "Categories" or
         "Subjects"; `platform` options in Games, none in RomM;
         demo-games' `genre`; 11 hand-rolled `Field::new("year"|"genres")`.
         Conflicts on kind, label, flags and options; the constructors
         used everywhere; the *arrs' state is `release_status`. **Done**
         (eea776f1; 43d5318e: Komga's and Suwayomi's status is
         `release_status` too, Mylar3's and Comicarr's is `monitored`, whose values every manager says the same). Two
         plugins giving one field different meanings still aren't caught: a
         manifest declares no meaning, and each may know only some of a
         field's values, so different values aren't a conflict.
       - **MP3** Kavita offers `artwork` and answers 501; conformance
         passes it. Drop the offer; an offered service answering
         unsupported fails conformance. **Done** (461c9023: Kavita no longer offers artwork).
       - **MP4** One count, two ids: Sonarr's item `episodes` vs its
         dataset's `episodes_have`; comic-series' `issues`/`have` vs
         `issues_total`/`issues_have`; Kapowarr re-declares four of
         `comic_series::fields()`. One `count_fields()` each. **Done** (60e7ceb7).
       - **MP5** Dataset sizes in GB (Radarr, Sonarr, Lidarr), MB
         (Kapowarr, RomM) and bytes (Movies, Games, comics; TV both):
         `Field::size()` in bytes everywhere, formatted by Reports. **Done** (60e7ceb7).
       - **MP6** (204's GP14, memory half) One 64M limit for every plugin;
         yt-dlp merging formats likely needs more. Each plugin declares
         its resources once; `plugin-files.mjs` emits Compose's. Measure. **Done**
         (eea776f1; 52b34e35: 512Mi holds, two downloads at once merging
         700 MB each work at 192Mi and one is killed at 128Mi; c3d3a75a:
         768Mi, two YouTube videos at once taking 642Mi in deno, and one
         killed at 512Mi).
       - **MP7** `desktop/tauri.conf.json`'s version is a second copy:
         drop it (Tauri 2 takes the crate's). **Done** (6eb5f6f4).
       - **MP8** Datasets and reports declare `needs` two ways (about 100
         `Some("browse")`, the manager's `None`): one SDK default. **Done** (60e7ceb7).
       - **MP9** Radarr's dataset has `available`, Sonarr's doesn't: a
         shared arr-client field. **Done** (60e7ceb7).
     - Documentation:
       - **MD1** The changelog stopped at 2026-12-08 (viewers, the media
         API, TV navigation, the miniplayer, the calendar, webhooks, asset
         grants, the viewer plugins). Write them; `check-changelog` fails
         a `feat` since its last change with no Unreleased line. **Done** (5bea0cdd, held by `check-changelog`).
       - **MD2** security.md says viewer frames have no network; they
         have same-origin connects, Wasm, workers and gamepad; asset
         grants' unauthenticated Ingress (and auth nginx) are in no doc.
         A viewer-frames paragraph and an asset-grants trust boundary. **Done** (2e4021d1).
       - **MD3** No viewers guide: the contribution table, the contract's
         routes (`/v1/open/{viewer}`, `/v1/settings/test/{id}`), its
         hand-kept manifest fields and services (`progress.write`,
         `sidecar.write`, `release.score`). A Viewers section; the
         manifest row links the reference; `check-contract-docs` holds
         every SDK route and `service::` const to the guides. **Done** (2e4021d1).
       - **MD4** `palantarr-videos` has no registry index entry; nothing
         checks: `registry-index.mjs --check` fails a plugin folder with
         none. **Done** (8165e5c8).
       - **MD5** 199 and 200 stay in the Order and the Roadmap though
         every bullet is Done or Deferred: `isDone` counts Deferred; drop
         the Order's Done paragraph. **Done** (this commit: 200 to the Roadmap's Done).
       - **MD6** The CLI reads media through `/api/v1`: `search`,
         `library` and `calendar` through `/api/media/v1`. **Done** (60e7ceb7).
       - **MD7** Bearer tokens: Compose ties them to the CLI's audience;
         the chart has two switches. One `auth.bearerTokens` (`enabled`,
         `audiences`, the CLI's by default), Compose's
         `PALANTARR_OIDC_EXTRA_AUDIENCES`, both documented. **Done** (60e7ceb7).
       - **MD8** The host API table lacks `branding`, `doctor`,
         `refresh()` and `pinToHome`: a test holds `createHost`'s keys to
         it. **Done** (1f14677c).
       - **MD9** (218's docs, Done, doesn't hold) The player's README
         still docks audio in the shell; the reader's lists CBZ/EPUB/PDF
         where it takes CBR and images, and its manifest writes MIME
         literals the SDK never emits; videos' extensions disagree with
         `is_video_file`. READMEs name formats without lists; `accepts`
         from SDK constants. **Done** (60e7ceb7).
       - **MD10** Stale: the changelog links the removed Chaptarr guide;
         emulatorjs' README restates its Dockerfile's version and cores;
         `PALANTARR_TARGET_MAX_GB`'s default in three places; yt-dlp's
         "after 10 seconds". **Done** (5bea0cdd for the Chaptarr link; the rest with this note's commit).
     - Code quality:
       - **MQ1** A failed progress read starts the player or reader at the
         beginning, then saves over the real place (two copies of the
         catch). One viewer-kit `savedProgress`: a notice with Retry, and
         no saving that session. **Done** (70c7a185).
       - **MQ2** (204's GC10, Done, a second path) The SDK queue drops a
         failed `download.completed`/`failed` emit unlogged (no import):
         one `emit_logged` for both. **Done** (6b9d0a89).
       - **MQ3** Wasm builds drop warnings and age-restriction's audit
         (`let _ = (who, audit)`), and 34 hand-written cfg'd tracing
         pairs: `palantarr_sdk::log` and an `audit` writing tracing
         natively, a structured stderr line in Wasm. **Done** (d3706c79; c55ba00e:
         what a plugin or its crates say through `tracing` itself is logged
         in Wasm too).
       - **MQ4** yt-dlp's Wasm artifact checks healthy and fails every
         download: a process-bound plugin lists no Wasm artifact. **Done** (eea776f1; since
         fa43cf11 it runs hosted, through the launcher).
       - **MQ5** Eleven plugin screens say "Couldn't load" with no Retry
         or log, five build their own: one `host.failed(message, err,
         retry)` (today's `viewerError`) everywhere. **Done** (8c128e9e, 30c225e0).
       - **MQ6** (204's GC6, Done, third bullet) `mediaTypes().catch(()
         => [])` and kin in six plugins and the shell: through
         `readAll`/`failureNotice`. **Done** (60e7ceb7).
       - **MQ7** (204's GC3, in part) Kavita's and TMDB's discover lists
         fail as empty: into `Discovered.failures`. **Done** (d3706c79).
       - **MQ8** The store shows a failed host status as "disabled":
         `host_error`, shown. **Done** (60e7ceb7).
       - **MQ9** Resetting custom CSS answers OK when nothing was deleted. **Done** (39dc7467, 4e50125f).
       - **MQ10** "Which results are saved" four times (Archive,
         Gutenberg, LibriVox), a store failure as none: `Kept::marked`. **Done** (d3706c79).
       - **MQ11** `BrokerRequest` built field by field 29 times: a
         builder. **Done** (d3706c79).
       - **MQ12** The manager's `single_chunk_stream` copies
         `AssetStream::whole`. **Done** (76b0d22e).
       - **MQ13** Dead code: fields parsed and dropped (Audiobookshelf,
         Navidrome, Grimmory, RomM, HTTP directory's count);
         `normalize_title`, `esc`, `shortDate`, `getPublicFrontend`. **Done** (d3706c79).
       - **MQ14** Unlogged early returns under "what fails is logged"
         (`art.rs`), and a malformed bundled index dropping palantarr's
         own signer silently (`start.rs`). **Done** (d3706c79).
     - Patterns:
       - **MX1** The server reads progress payloads (range, cursor checks)
         and asks every progress plugin for everything, then filters
         (principle 10). An optional `items` on the query, plugins
         filter; the checks are the SDK's `ProgressUpdate::problems()`. **Done** (663b68d5).
       - **MX2** The emulator keeps a user's saves in the plugin-wide store
         as `{user}::{key}` (principle 5, 204's GX4): `user_store()` with
         the bare key. **Done** (fe4b997d).
       - **MX3** Discord and Slack webhook URLs (secrets, scrubbed from
         logs by the plugin) are `Url` settings: stored unsealed, sent to
         the browser (principle 6). Such a URL is the channel's `secret`. **Done** (312c3423).
       - **MX4** The server's `CAPABILITY_LABELS` counts `progress`,
         `assets`, `queue` and some 20 more as "other": label by a name a
         registered manifest offers. **Done** (e4055e7a).
       - **MX5** (204's GX6, Done, `RELEASED` left) `palantarr.sh` lists
         plugins (`RELEASED`, `DEMOS`): from a `values.yaml` marker;
         `plugins.sh check` fails a plugin-id literal there. **Done** (d3706c79).
       - **MX6** `tools/record-upstream.sh` hand-lists integrations, URLs
         and credentials (exempt from the name check): each integration's
         `tests/upstream/record.env`. **Done** (d3706c79; run since
         against a seeded Kavita and Komga, f4b71a9b, 1de1d5c5).
       - **MX7** (188's X5, Done "for docs") The name check skips
         `docs/developing/` and `.tpl`, `.hcl`, `Dockerfile`,
         `.template`, `.txt`, and allows a gone `tools/demo/`: scan them,
         fail an allowance that matches nothing. **Done** (d3706c79).
       - **MX8** The server special-cases `media.available` needing a
         media type: `events::needs_media_type(kind)` in the SDK. **Done** (e4055e7a).
       - **MX9** The server branches on its two installers in seven
         places: an `Installer` trait. **Done** (e4055e7a).
     - Optimization:
       - **MO1** Opening a viewer has every progress plugin read its whole
         upstream library (Plex, Jellyfin, Audiobookshelf, Komga): MX1's
         `items`. **Done** (663b68d5; 1d3ef22f: Kavita too, held to a
         real one's answers). Home's Continue and the shelves did the same
         at every view: they ask once, for what was `taken_up` (d043bc4e;
         56a5020b, each held to a real server), as does Activity's retention
         unless a rule goes by size alone (a211dbe5). Plex, whose filters can't be
         tried without an account, still reads its whole library for it, at
         most every 30 s; Jellyfin, its series.
       - **MO2** Library listings open archives on the async runtime
         (`populate_asset_types_in` per item; each page turn re-lists the
         archive; `read_file_range`): asset types kept at scan or import,
         archive reads on `runtime::blocking`. **Done** (9aa58631; games keep
         theirs, a listing names files only).
       - **Scans that read every file whole**: Games' got a limit and a
         setting (5657902a); Comics' had neither. **Done** (1937a337: the
         shared part is `crates/manager`'s `Reading`; a file no title is kept
         for keeps its hashes too, or a scan out of time read it first again
         and never got past it). Movies, TV, Videos, NFO and Fingerprinter
         read headers and fixed-size parts only.
       - **MO3** Every `up` rebuilds, reloads and restarts every image (a
         build stamp in the shared base): the stamp through the chart, only
         changed images loaded and rolled. **Done** (15f75855).
       - **MO4** iOS and Android build on every code push: on tags and
         pull requests touching `desktop/`. **Done** (6df0782e: on a push too, since main takes pushes).
       - **MO5** A library deep link pages through the whole library:
         `library/page` filters by one key. **Done** (d3706c79).
       - **MO6** Each navigation waits on `/media-types`, `/plugins` and
         `/contributions`, then screens ask again: the host answers from
         the shell's cache. **Done** (4342abdd).
       - **MO7** A web-only change runs the whole Rust pipeline: a
         `rust=false` output (`web/assets/demo/` still counts). **Done** (6b54afdc).
       - **MO8** The unpaged `/api/v1/library` serves one demo screen:
         delete it and `host.library`. **Done** (d3706c79; the authors
         and overviews OPDS search lost by it are back, eea776f1).
       - **MO9** (204's GO10, Done) Artwork de-duplication is still
         quadratic (`Vec::contains`): a `HashSet`. **Done** (dd1a8a95).
       - **MO10** The `wasm_host` test compiles outside the coverage
         build: after `show-env`, timed. **Done** (d3706c79).

221. **Security review at 373541c3** (2026-12-12), against
     [Security](administering/security.md); `cargo audit` clean (unmaintained:
     `instant`, `paste`, `proc-macro-error`; unsound: `glib` 0.18.5,
     desktop). **Doc**: contradicts security.md.
     - High:
       - **SE1** Any GitHub repository can get a signature palantarr
         trusts as its CI: `images.yml` is `workflow_call` and signs the
         caller's code, and Fulcio's SAN names the called workflow; trust,
         `ExpectedSigner` and admission check issuer and SAN only. Pin the
         source-repository extensions (`1.3.6.1.4.1.57264.1.12`, `.5`,
         ref `.14`) everywhere; refuse to sign unless `github.repository`
         is palantarr's. A cert whose SAN matches and source repo doesn't
         fails. **Doc** **Done** (17553c67; the admission policy pins the repository (the deprecated .1.5 claim under both engines) but not the ref, and policy-controller's CUE hasn't run against a real one).
     - Medium:
       - **SE2** On ingress-nginx, the unauthenticated `-asset-grants` and
         `-public` Ingresses pass a client's `X-Auth-Request-*` beside the
         login secret (web nginx adds the secret, clears nothing), and
         raw `..` paths reach any `/api` route. Blank the headers there;
         400 for dot segments. Exploit suspected. **Done** (65df245c, by the server and the web app's nginx).
       - **SE3** `http://localhost:1@evil.example/p.wasm` counts as local
         and skips verification under `auto` (host read from text): parse
         with `url`, refuse userinfo. **Done** (17553c67).
       - **SE4** A plugin that is off can still send
         `download.completed`/`failed`/`stalled` (the manifest alone is
         read): `broker::serving(...).ready`. **Doc** **Done** (cf35b0cb).
       - **SE5** A plugin that is off still contributes screens and
         datasets, and gets users' grants (`registry.live()`): through
         `admitted` and the provider switch. **Doc** **Done** (cf35b0cb; an off plugin's subscribed events and UI files are not yet gated).
       - **SE6** A framed plugin can fetch other plugins' images with the
         login: `given` takes image paths from route params and its own
         `call()` answers. Only core answers and the shell's context.
         **Doc** **Done** (89c651cf; `showItem` still trusts the screen's object).
       - **SE7** `script-src 'self'` covers every plugin's JS, served
         same-origin as `text/javascript`: one HTML injection plus an
         `srcdoc` frame runs an unsigned plugin's code as the app. Serve
         plugin UI files as `text/plain` (the shell imports by `blob:`).
         **Doc** **Done** (89c651cf).
       - **SE8** A brokered grant carries the provider's approvals, not
         the caller's (A borrows B's `acts-with.manage_plugins`): cap at
         the caller's scope, or document. Suspected (design). **Done** (d3f3482f).
       - **SE9** The installer's admission policy doesn't limit the image,
         the NetworkPolicy's spec or `externalIPs`: trusted registries by
         digest, `podSelector`/`from` constrained, `externalIPs` refused. **Done** (12c393d9; verify's assert_installer).
       - **SE10** Main builds bind no version and stand in for a release:
         `version=main-<sha>`; versioned installs refuse unbound
         signatures (with SE31, SE34). **Done** (7a891ea2; ghcr's artifacts refused until main signs again).
       - **SE11** The Wasm build compiles dependencies in the job holding
         `id-token: write` (any `build.rs` signs as main): build without
         the token, sign in a job that compiles nothing. **Done** (17553c67; the images job still runs docker bake where it signs).
       - **SE12** Wasm tables are outside the memory cap (1,000 × 1M
         elements a call): budget them in `table_growing`. Suspected. **Done** (df4bb178).
     - Low:
       - **SE13** Registration URLs may carry a path or query (blind GETs
         to private hosts): refused. **Done** (d3f3482f).
       - **SE14** `POST /events/{id}/hearers` takes an unbounded id list
         (user enumeration without `manage_users`). **Done** (d3f3482f).
       - **SE15** An index's `wasm` may be `file://` or loopback,
         unverified; the sha256 mismatch message is a hash oracle. **Done** (d3f3482f).
       - **SE16** Repointing a setting keeps secrets inside stored lists.
         **Doc** **Done** (d3f3482f).
       - **SE17** A key file under `/data` is accepted. **Doc** **Done** (d3f3482f).
       - **SE18** The Windows key ACL check counts read rights only;
         `given_key` skips it. **Done** (d3f3482f).
       - **SE19** The Secret manifest is written 0644. **Done** (d3f3482f, 0600).
       - **SE20** `who()` trusts the headers when `require_auth` is on with
         no secret (only startup prevents it). **Done** (d3f3482f).
       - **SE21** `PALANTARR_REQUIRE_AUTH=1` or `TRUE` means no login. **Done** (d3f3482f).
       - **SE22** The write guard passes requests with neither
         `Sec-Fetch-Site` nor `Origin`; bodiless POSTs skip 415. **Done** (d3f3482f).
       - **SE23** GETs with side effects (viewers, `doctor?fresh=true`)
         skip the origin check. Suspected. **Done** (d3f3482f).
       - **SE24** Plugin DNS egress has no `to:`. **Doc** **Done** (75b3ca2f).
       - **SE25** A framed screen's `download()` needs no user action. **Done** (0d75d605).
       - **SE26** Relative plugin image URLs send same-origin GETs
         (`/oauth2/sign_out`). **Done** (0d75d605).
       - **SE27** An html widget's `//evil.example` link opens in the
         app's tab. **Done** (0d75d605).
       - **SE28** Images are signed before the stack checks. **Doc** **Done** (75b3ca2f, security.md).
       - **SE29** A `v*` tag signs any commit, even off main. Suspected. **Done** (75b3ca2f).
       - **SE30** Identity patterns are loose: `tags/v.*` crosses `/`;
         `tags/v*` matches `vtest`. **Done** (75b3ca2f).
       - **SE31** Bundle/DSSE signatures skip version binding. **Done** (7a891ea2; a bundle's version from its DSSE subject, from cosign's source, no real fixture).
       - **SE32** A `PALANTARR_PLUGINS_DIR` module inherits a stale signed
         trust row. **Done** (d3f3482f).
       - **SE33** `*.` and `*.com` pass as outbound rules. **Done** (d3f3482f).
       - **SE34** Kubernetes installs with no `version` skip its check. **Done** (7a891ea2).
       - **SE35** Dex's root filesystem is writable. **Done** (75b3ca2f).
       - **SE36** The bootstrap Role can get and patch every Secret. **Done** (75b3ca2f).
       - **SE37** The admission policy isn't in force for the pre-install
         hook. Open (owner): the image policy, not the installer's, as a
         hook of lower weight outlives `helm uninstall`, and Kyverno takes a
         moment to enforce a new one. **Done** (documented in security.md: a release's chart pins its images by digest (RF1), so the first install's hook runs the signed bytes; the policy isn't made a hook (it would outlive uninstall)).
     - Info:
       - **SE38** security.md's plugin-port route list is incomplete;
         `/store/users/{user}/…` needs no grant. **Doc** **Done** (760fdd34; the SDK's FakeServer still accepts any write by id).
       - **SE39** Saving a secret-bearing list clears top-level secrets
         (fails safe). **Done** (d3f3482f).
       - **SE40** Index-derived artifact fetches reach private hosts and
         reflect the status. **Done** (d3f3482f).
       - **SE41** `wasm_sha256` is optional. **Done** (d3f3482f).
       - **SE42** IPv6 gaps: SIIT, Teredo, `100::/64`, `2001:db8::/32`.
         Suspected. **Done** (d3f3482f).
       - **SE43** Keys in custom headers may follow cross-host redirects
         (the native client strips only `Authorization` and cookies).
         Suspected. **Done** (d3f3482f).
       - **SE44** Protocol-relative artwork URLs pass. **Done** (d3f3482f).
       - **SE45** The image proxy applies no policy. **Done** (d3f3482f).
       - **SE46** Compose's `plugins` network isn't internal. **Done** (75b3ca2f, security.md).
       - **SE47** 8081 binds `0.0.0.0` and serves health without a key. **Done** (75b3ca2f, security.md).
       - **SE48** Public frontends serve any fill of an in-scope plugin.
         **Doc** **Done** (0d75d605, security.md).
       - **SE49** Framed screens may leak through DNS-prefetch hints.
         Suspected. **Done** (0d75d605).
       - **SE50** Viewer frames have same-origin `connect-src` and
         `wasm-unsafe-eval` (with MD2). **Doc** **Done** (0d75d605, security.md).
       - **SE51** `${{ }}` in `run:` (not attacker-set). **Done** (75b3ca2f).
       - **SE52** The admission policy admits any image ever signed
         (rollback). **Done** (75b3ca2f, security.md).
       - **SE53** A doc's `needs` path check is case-insensitive text.
         Suspected. **Done** (d3f3482f).
       - **SE54** The image proxy sends no CSP. **Doc** **Done** (d3f3482f).
       - **SE55** Reserved device names lack `COM¹-³`, `LPT¹-³`, `CONIN$`,
         `CONOUT$`. **Done** (d3f3482f).
       - **SE56** Per plugin the host can hold 16 × (128 + 16) MiB. **Done** (d3f3482f).
       - **SE57** Whether `serde_norway` limits YAML aliases is unchecked.

222. **Every plugin hosted, outside programs included** (owner,
     2026-12-13): every plugin should be able to run hosted, as Wasm.
     yt-dlp-integration can't (Python, its own HTTPS, ffmpeg to merge,
     a JavaScript runtime for YouTube; MQ4 made it native-only).
     Preferred: a Wasm build of its container (container2wasm: an
     emulated CPU and Linux inside the module), the sandbox intact and
     yt-dlp, ffmpeg and the JS runtime unchanged.
     - Spike first, on the same downloads: container2wasm against
       `componentize-py` (yt-dlp's requests through the host's HTTP, no
       ffmpeg). Measure module size, start-up, download and merge time,
       memory, the sites that work, and what networking the host must
       give (c2w's wants sockets). Decide from the numbers. **Done**
       (2026-12-14): container2wasm is unworkable: 68-160x slower (a
       6 MB download 106 s against 1.6 s; `--version` 36 s), a wasip1
       module the host can't run, about 1 GiB a call, a TTY, and raw
       network egress past the allowlist. componentize-py runs yt-dlp's
       Python through the host's HTTP, byte-identical and at native
       speed for single files, but has no ffmpeg or JavaScript runtime
       (no merges, no YouTube, the plugin's main source), wants 96 MiB
       and work past the 60 s call, and a kept set of patches (ssl,
       sockets). So the fallback below, the owner's ruling when
       container2wasm won't do; its approving and running is 226's.
     - If neither will do: a plugin declares outside programs it
       depends on; vendored where possible, else the user supplies
       them (e.g. the exes beside palantarr on Windows), the plugin
       saying what's missing. Not a host that runs any program a plugin
       names: the programs are declared and approved. **Done** in part
       (5943851e): the manifest's `programs` (argument templates, an optional
       download per platform), approved and launched as 226 says;
       yt-dlp-integration declares yt-dlp, ffmpeg and deno. Left:
       vendoring the downloads, and the plugin launching through it.
     - The plugin launching through it, and vendoring. **Done** (fa43cf11,
       [Programs](administering/plugins.md#programs)): yt-dlp-integration
       builds for `wasm32-wasip2` (a `cdylib`, listed in the index); its
       process code is `src/native.rs`, marked native-only, which
       `plugins.sh processes` now passes over. Hosted it launches yt-dlp
       with the same template values (`download_values`) as it runs it
       natively; a download's launch id is kept in its store and the `queue`
       job follows it (progress from `--newline --progress`), remove stops
       it, search and the Doctor check launch too; no launcher or an
       unapproved program fails saying what to approve where. A program's
       `get` (its own file, an optional `size`) is fetched when an admin
       approves it with no path: public internet only, size and SHA-256
       held, kept under the launcher's folder by plugin and program,
       logged, the source and size shown in the approve row. yt-dlp names
       its 2026.10.26 single-file builds per platform. Left: ffmpeg and
       deno from their archives (below); the desktop's launcher is still
       to be made (226's held `embedded.rs` call, with
       `keeping_programs_in(<data>/programs)`); a hosted download is
       followed each queue run (30 s), not live.
     - **Done** (000558d7), vendoring from archives
       ([Programs](administering/plugins.md#programs)): a `get` may name a
       `member`, the program's path inside a `.zip`, `.tar.xz` or
       `.tar.gz` (the kind by the URL's name). On approval the archive is
       fetched under the same rules (public internet only, its size and
       SHA-256 held), that one member unpacked as it streams (`zip`, `tar`,
       with `lzma-rust2` and `flate2` already in the tree) and kept,
       runnable, the archive removed; a member that isn't a plain path is a
       manifest problem, one missing, a link, a folder or past 512 MiB is
       refused. The approve row and the log name it. yt-dlp-integration
       names BtbN's ffmpeg 8.1 builds (Windows and Linux, x86_64 and arm64;
       none for macOS) and deno 2.9.8's zips. Left: live following, as
       above.
     - **Done** (74267c25), the desktop's launcher
       ([Desktop app](administering/desktop.md#desktop-app)): the embedded
       server is given one (`start::Given::launcher`, none in
       `palantarr-server`), keeping what it fetches in `<data>/programs`
       (portable: `<exe_dir>/data/programs`), so a hosted yt-dlp-integration
       launches there.
     - **Done** (98ee22b1), live following
       ([yt-dlp](../plugins/yt-dlp-integration/docs/README.md)): hosted, a
       `queue` run follows its downloads for up to 45 s (past its 30 s
       interval, inside the call's 60 s), asking each launch every 500 ms
       and recording a job as its progress moves, so the next run takes
       over within the scheduler's 5 s tick; no contract change. A download
       removed while followed is stopped before it's forgotten and let go
       (its launch record gone), not recorded again. The SDK's `FakeServer`
       drives a launch's output (`launch_writes`, `launch_exits`).
     - **Done** (98ee22b1, every bullet), each part above.
     - **Done** (6cd6d79d, cfbae3e1), yt-dlp gone stale
       ([yt-dlp](../plugins/yt-dlp-integration/docs/README.md#a-newer-yt-dlp)):
       2026.10.26's challenge solver failed on YouTube's player and formats
       were missing; 2026.12.12's (0.9.0) doesn't. A failure of that kind
       says a newer yt-dlp is needed and where to give one, held to what
       old ones wrote (`tests/failures.json`).

223. **A faster dev loop** (owner, 2026-12-13): waiting on `verify`
     after every change is too slow. No worktrees.
     - `verify` keeps a local media cache: every run starts from an empty
       namespace and downloads its seeded titles again from the internet
       (up to its 30-minute wait). A cache on the minikube node, shared
       by `verify`'s namespaces, holds them; an empty-disk run
       (`verify --media`) before a push. **Done** (15f75855): a cached
       `verify` 578 s, from 862 s.
     - The HTTP downloader checks the data it already has: a file at
       the destination that is the download (its size, a hash where the
       source gives one) is complete, not refused or fetched again.
       **Done** (a5863d3d).
     - 220's MO3: `up` builds, loads and restarts only changed images.
       **Done** (15f75855): an unchanged `up` 137 s, from 739 s.
     - The full check is about 19 minutes, 14 of them CRAP's step (the
       tests under coverage in a Linux container): its compile is about
       a minute and its tests about a minute and a half. Time the rest
       (doc tests, the report over 433 binaries, the code analysis, the
       bind mount), then cut what costs. **Done** (2a109a61): measured, its
       parts were about 2.6 minutes; the code analysis's 642 runs each
       writing through the Windows bind mount were the rest. Written in
       the container and copied out once: 844 s to 162 s. One Linux build
       for the whole job isn't needed for it.

224. **The emulator keeps a user's in-game saves and settings** (review
     ME1, agreed by the owner 2026-12-13): emulatorjs-integration keeps
     only menu save states, each overwriting the last (one key a game).
     EmulatorJS starts with its databases and `localStorage` off, the
     frame's storage a stand-in held in memory: in-game saves (SRAM,
     memory cards) and its settings (remaps, core options, shader,
     volume) are lost on close.
     - In `host.user_store()`, by user: `sram` one a game (written into
       the emulator's file system before the core starts, read back when
       the core writes it and on close, by the pinned 4.2.3's own calls);
       `settings` one a user, backing the `localStorage` stand-in (loaded
       before start, written back debounced); `saves` as numbered slots.
     - Each capped; listed and deletable by the user; a failed write on
       close logged and said; the operating doc says what's kept, where.
     - Not: importing an existing `.srm`, or sync with other frontends.
     **Done** (018dc168): `sram`, `saves` (`{game}:{slot}`, the menu's slot)
     and `settings` in the user's store, each capped; listed and deleted
     under Saves (`POST …/delete`: the app is GET and POST only). The save
     file goes in on `start`, before the first frame, then
     `loadSaveFiles`; it's sent on `saveSaveFiles` and on close. Closing a
     viewer now waits for its screen (`palantarr:closing`, at most 15 s); a
     failed save holds it once, with a Retry.

225. **The app as server or client, on desktop and Android** (review ME2,
     agreed by the owner 2026-12-14). The desktop app embeds the server
     (portable too); a phone has none, and nothing asks which it is.
     - A first-run choice, in the app only (never a container): this
       device is the server, or connect to one. Keeping an offline copy
       while connected comes later.
     - Android embeds the server as desktop does. Settle first: wasmtime
       on aarch64 Android; the server's lifetime (a foreground service?);
       cleartext loopback in the WebView; scoped storage (a Directory
       setting through the system's folder picker and a host bridge, not
       an absolute path).
       **Spiked** (7e05f9c1, [Android spike](developing/palantarr/android-spike.md)):
       the server with `plugin-host` builds for `aarch64-linux-android`
       unchanged (NDK r27c, 130 s, 25.0 MB stripped, the Wasm host 9.5 MB
       of it); Cranelift's JIT stays (apps hold `execmem`; only `execve`
       from app storage is barred), wasmtime 51 has the fibers' PAC fix;
       not yet run on a device. The server lives in the activity's
       process, so it pauses when the app is cached: a foreground service
       (`dataSync` while there's work, `specialUse` to keep serving).
       `https://tauri.localhost` to `http://127.0.0.1` isn't mixed
       content; cleartext is permitted app-wide (client mode needs LAN
       `http` anyway), with `ACCESS_LOCAL_NETWORK` at targetSdk 37. A
       Directory is the SAF tree URI through a storage bridge, the Wasm
       host serving that preopen from it; `MANAGE_EXTERNAL_STORAGE` the
       fallback outside Play. To build: the server linked on Android and
       checked on a device, the generated project's config, a Kotlin
       plugin (service, SAF bridge), the server's storage bridge and a
       WASI filesystem over it.
     - The portable app works offline: plugins from a first online
       start; the emulator's assets a Directory setting (check first
       whether its Wasm build has cores in-app at all).
     - Tests: `the_app_offers_server_or_client_on_first_start`, the
       embedded server starting in an Android build,
       `a_portable_app_starts_offline_with_its_plugins`.
     **Done** (3918b7cb), the desktop's first-run choice and offline start:
     the app serves an endpoint on loopback from launch (`desktop/src/device.rs`,
     `GET`/`PUT /v1/device`), its address and a per-launch token given only
     to the app's own pages (`__PALANTARR_SHELL__.device`), so the page asks
     over HTTP, no Tauri command. Nothing starts until chosen; the choice is
     `device.json` in the data folder, changed under Settings → This device;
     a client starts no embedded server (`PALANTARR_DESKTOP_REMOTE_ONLY`
     gone). Offline already held: installed modules load from
     `<data>/plugins`, fetched only when missing; now tested on a portable
     folder with the source gone. A phone, with no endpoint yet, is a client
     remembered in `localStorage` (`web/lib/device.js`). Left: Android's
     server and its choice, the emulator's assets as a Directory setting,
     an offline copy while connected.
     **Done** (5dcc3f25), Android's server and its choice: the app links the
     server with `plugin-host` on Android too, its data in the app's own
     folder, the same `/v1/device` endpoint and first-run choice (server,
     client, client keeping a copy; no UI change, it's offers-driven); no
     launcher there (`embedded::launcher`: no `execve` from app storage).
     Run on the emulator (x86_64, API 35; `./palantarr.sh android-run`,
     [Android spike](developing/palantarr/android-spike.md#5-on-the-emulator)):
     `/healthz` answers, `demo-books` hosted and answering, the server
     alone 10.3 GiB `VmSize` (bionic's reserves) +4 GiB per call's linear
     memory, the app's process 31.7 GiB / 307 MiB RSS. HTTPS panics:
     `rustls-platform-verifier` isn't initialised on Android, so no
     default plugins. Debug builds keep one signing key and Gradle's cache
     in volumes. Left: the generated project's config (the verifier's
     Kotlin component and JNI init, network security config,
     `ACCESS_LOCAL_NETWORK`, the `dataSync` foreground service, all in
     `desktop/gen`, uncommitted), an arm64 device, the storage bridge, the
     emulator's assets as a Directory setting.
     **Done** (84de1c30), Android's HTTPS, network config and foreground
     service, with nothing in `desktop/gen`: the app's Tauri plugin
     (`desktop/android`, crate `palantarr-android`) carries a Kotlin library
     whose manifest merges into the generated one: `INTERNET`,
     `ACCESS_LOCAL_NETWORK`, cleartext permitted app-wide (replacing the
     verifier's own config), the `dataSync` service and its permissions.
     It initialises `rustls-platform-verifier` over JNI before the server
     starts, its Kotlin half the AAR at `Cargo.lock`'s version: on the
     emulator an `https` fetch answers, self-signed and expired
     certificates are refused, nothing panics. While this device is the
     server (`device::Watcher`, `it_says_when_it_starts_and_stops_serving`)
     the service runs with a notification and a Stop (the server drains,
     then the process ends); the first start asks for notifications (and
     the local network on Android 17). Backgrounded with the screen off,
     the process stays `fg-service` and `/healthz` answers;
     `./palantarr.sh android-run` checks the service.
     [Android spike](developing/palantarr/android-spike.md#5-on-the-emulator).
     Left: an arm64 device, the storage bridge, `specialUse`
     "keep serving" (the owner's call), the
     registry's index unreadable while the repository is private (no
     default plugins anywhere).
     **Done** since (db5ce272), the notifications' icon, made from the logo
     by `assets/icons.sh`
     ([Android spike](developing/palantarr/android-spike.md)); the storage
     bridge is 264.
226. **A launcher in the server** (review ME3, agreed 2026-12-14). A plugin
     declares it needs one; the user approves a pinned program and an
     argument template whose slots take only ids, paths and cores the
     server checked: no shell, no plugin value ever a flag. Kept in
     `plugin_capability_grants`, revocable; every launch logged.
     - Offered only where the server is the user's own machine, never in
       a container; in client mode, launches go to the app's embedded
       server. Desktop runs a process, Android fires an intent (approved
       the same way). The core names no program.
     - Tests: `a_launch_needs_the_users_approval`,
       `a_launch_argument_cannot_become_a_flag`,
       `a_container_server_offers_no_launcher`.
     **Done** in part (5943851e), the desktop's: a server has the launcher
     only when it's built with `AppState::with_launcher` (no setting turns
     it on); an admin approves a
     program with its path, pinning its SHA-256 and declared templates;
     `POST /api/v1/launches` fills slots (`id`, `path` under a Directory
     setting, `choice`, `url`) and other approved programs' paths into a
     template, runs it without a shell, logs it, and keeps its output;
     status and stop.
     **Done** (74267c25), the desktop's launcher: `start::Given::launcher`, set
     only by the desktop app's embedded server, keeping fetched programs in
     `<data>/programs` (portable: `<exe_dir>/data/programs`); `palantarr-server`
     passes none. Left: Android's intents, client mode's launches to the
     embedded server (225).
     **Done** (bde0a035), Android's intents and client mode's launches
     ([Programs](administering/plugins.md#programs)): a program may declare
     its Android app (`Program::android`, additive: a `package` and
     `intents`, each an action, activity, data URI and string extras whose
     keys are the manifest's, values literals or slots checked as a
     template's). The app's launcher on Android starts apps
     (`Launcher::starting_apps`, the Android plugin's `signer` and
     `startIntent` called through `run_mobile_plugin`): approved with no
     path, pinning the package and its signing certificates' SHA-256; a
     launch fires the intent and answers `exited`, logged `app started`.
     The grants say `apps` and each program's `package`. A launch runs where
     its plugin runs: with a copy kept the page and its plugins are the
     embedded server's, which has the launcher (pinned,
     `a_copy_kept_here_launches_on_this_device`); a client keeping no copy
     has no plugin here, and its server's page says to keep a copy. On the
     emulator Settings' app-details intent launched through
     `POST /api/v1/launches`. Left: a plain client launching on this device
     (its server's plugin or page reaching this device's launcher: a trust
     boundary, the owner's call), a launch while the app is in the
     background (Android's limits), an arm64 device.
227. **Ways to play as viewers, ordered, with fallback** (review ME4,
     agreed 2026-12-14). Each way is its own plugin's Launch viewer:
     `emulatorjs-integration` (browser), `retroarch-integration` (this
     device through 226, configuring cores, options and paths),
     `sunshine-integration` / `wolf-integration` (streamed, each its own
     tool). One generic preference orders viewers per media type, per
     user and device; an unavailable one is skipped, several hosts are
     ordered instances. Each plugin's own check says what's missing; the
     core detects nothing.
     - Tests: `a_viewer_that_is_unavailable_falls_back_to_the_next`,
       `the_order_is_kept_per_user_and_device`.
     **Done** in part (ec42094d), the core's: a viewer may name one of its
     plugin's declared checks (`Viewer::check`, additive); the server
     answers `GET /api/v1/viewers/{plugin}/{viewer}/available` from it (the
     Doctor's kept answer). The order is the user's settings'
     `viewer_order[device][media_type]`, viewer keys; the device a random id
     kept in the browser's (or app's) storage, `palantarr.device`. Opening
     tries the item's viewers in it, skipping one whose check fails (or
     whose opening does), said with why; none, an error naming each. Your
     settings → Ways to open moves them up and down; the inspector's picker
     puts one first. Left: `retroarch-integration`,
     `sunshine-integration` and `wolf-integration` themselves, each with
     its check; a check per item (a core for this system) if one needs it.
     Those plugins are 260's (the owner to agree) and their streaming 268's:
     nothing of its own is left here.
228. **Client mode keeps saves in step** (review ME5, agreed 2026-12-14;
     after 225): 229's first user, not a sync of its own. The emulator's
     `sram`, `saves` and `settings` follow the user, keep-both on a
     conflict (the device's as its own slot, the user told); pulled
     before a game starts, sent on close and every few minutes.
     - Tests: `a_save_changed_on_both_sides_keeps_both`,
       `a_save_made_offline_uploads_when_back_online`.
     **Done** in part (716beeb8), the plugin's: emulatorjs-integration declares
     `sram`, `saves` and `settings` in `user_collections`, following the
     user, `keep_both`. Its app lists a `<key>#conflict-<time>` copy with
     `conflict: { of, at }`, reads and deletes it, keeps it over its
     document (`POST {collection}/{copy}/keep`), never writes it. Saves
     lists it as "from another device, <time>": a state loads like a slot;
     an in-game save kept is given to the running game; settings stay the
     server's until the copy is kept, used from the next launch.
     ([EmulatorJS](../plugins/emulatorjs-integration/docs/README.md))
     **Done** (bd41717e), client mode's: with a copy kept (229), the web
     UI runs a pass (`POST /api/v1/sync/now`) before any component viewer
     opens (waiting 15 s at most, then opening this device's copy, said)
     and after one closes; every few minutes is the 30 s loop. Generic: no
     viewer or plugin named. `a_save_made_offline_uploads_when_back_online`
     (desktop: pulled before start, saved offline on close, uploaded when
     back). A server behind a login: **Done** (de907eb1, 232); the emulator
     itself with the server out of reach: **Done** (0da4ac7f, 248,
     [EmulatorJS](../plugins/emulatorjs-integration/docs/README.md)).
     Nothing is left.

229. **The core syncs per-user documents between an app and its server**
     (review ME6, agreed 2026-12-14; replaces 228's own sync). It moves
     the core's `plugin_data` rows by owner, collection, key and version,
     never reading one (principle 10); a plugin couldn't, needing every
     plugin's user data (as with backup and restore).
     - In client mode the app's embedded server copies the user's
       documents to and from the server it follows; offline writes queue
       locally; conflicts by version (`Expect`).
     - Plugins declare per collection in the manifest: follows the user,
       or stays on this device; and its conflict rule: keep both (the
       default), newest wins, or ask the plugin (a merge endpoint given
       both copies).
     - For: progress, bookmarks and notes, watched/read marks, ratings,
       favourites, follows, lists, requests made offline, preferences and
       theme, home pins, 227's viewer order, inbox read state, 228.
     - Not: files for offline use (230); outside tools' changes (they
       need idempotency keys; later).
     - Tests: `a_document_written_offline_reaches_the_server_when_back_online`,
       `a_device_only_collection_never_leaves_the_device`,
       `a_conflict_keeps_both_by_default`, `newest_wins_where_declared`,
       `a_merge_rule_asks_the_plugin_with_both_copies`,
       `the_server_never_reads_a_synced_document`.
     **Done** in part (a1b1a9c8), the core's, server to server: the store keeps
     each user's last change per document (`plugin_data_changes`, by
     trigger; a deletion is a version too). `GET /api/v1/sync/changes` and
     `PUT`/`DELETE /api/v1/sync/docs/{plugin}/{collection}/{key}` (the
     user's own, at a version) move stored text, never read; a
     `device_only` collection is neither sent nor taken. A server with
     `PALANTARR_FOLLOWS` (and `PALANTARR_FOLLOWS_TOKEN`, passed on) pulls
     then pushes every 30 s from its cursors, a write made offline waiting
     in the change log; conflicts by the manifest's `user_collections`
     (`keep_both`: the device's copy at `<key>#conflict-<time>`;
     `newest_wins`; `ask_plugin`: `POST /v1/collections/{c}/merge`).
     ([Following a server](administering/configuration.md#following-a-server),
     [Following the user](developing/plugins/settings-and-storage.md#following-the-user))
     **Done** (bd41717e), client mode setting it: connecting, the desktop app
     may keep a copy (`device.json`'s `keep_copy`); its embedded server
     then follows that server (`start::Given::follows`, not the
     environment) and the page talks to it. `GET /api/v1/sync/status`
     (last tried, last in step, changes waiting, the last error) and
     `POST /api/v1/sync/now` (a pass at once), shown in Settings → This
     device with Retry and in the sidebar's badge.
     ([Desktop app](administering/desktop.md#desktop-app))
     **Done** (c92fa538), the user's settings following too (227's viewer
     order with them, per device inside it): `user_settings.written_at`
     stamps each top-level key when it's written or removed; a pass sends
     the settings and stamps to `POST /api/v1/sync/settings`
     (`SyncedSettings`), the server merges them by top-level key (the one
     written last; a tie, the greater as JSON text) and answers its own,
     merged back the same way. Nothing below a top-level key is read.
     `a_viewer_order_set_on_one_device_follows_the_user`.
     ([Following a server](administering/configuration.md#following-a-server))
     The user's token, for a server behind a login: the app signs in by
     the device flow (`desktop/src/sign_in.rs`; de907eb1, 232). Nothing is
     left.
230. **Keep offline, an offline library, and the client's artwork** (review
     ME7, agreed 2026-12-14; after 225, beside 229).
     - Keep offline: the app's embedded server, over HTTP, fetches an
       item's assets through `/api/v1/downloads` (`download_media`, the
       policies), keeps them in its data folder by plugin, media type and
       item, and checks on start they're still there; the user sees and
       removes them, with sizes.
     - The offline library: the listing as last seen online. Offline,
       `available` is playable from here (kept, or the local library);
       the rest greyed; the `available` filter is "Available offline".
     - Artwork on the client (owner, 2026-12-15; principle 9's line): a
       held title's art is its sidecar beside the media, never copied to
       a cache; a kept item carries its sidecar art with its files, and an
       unkept item offline shows a placeholder. The one cache is for
       titles not held (wanted, requested, upcoming), a source's image
       scaled to a thumbnail, bounded, least recently used evicted, and
       an entry dropped once its title is imported (its art then written
       beside it). Never shared back to the server.
     - In the browser: the same in OPFS, with a service worker and
       persistent storage asked for; bounded by quota, so for books,
       comics, audio and ROMs. Files saved through 65's Download panel
       stay outside it.
     - Tests: `a_kept_item_plays_with_the_server_unreachable`,
       `a_kept_item_whose_file_is_gone_is_not_available`,
       `offline_the_library_shows_unkept_items_unavailable`,
       `available_offline_filters_to_kept_items`,
       `the_artwork_copy_stays_under_its_cap`,
       `a_full_size_image_is_scaled_to_a_thumbnail_before_it_is_kept`.
     **Done** (bc19e1a2), the desktop's keep offline and offline library: a
     following server given a data folder keeps a copy
     (`crates/server/src/offline`, `Follow::keeping_in`, set by
     `start::state`). A pass takes the server's merged library every 10
     minutes (`followed-listing.json`); this server's library page adds it,
     `available` true only for an item kept with every file there, and
     says so (`LibraryPage::available_here`, additive): the library reads
     "Available offline" / "Not on this device", the rest greyed. `PUT
     /api/v1/kept/{plugin}/{media_type}/{item_id}` fetches the item's
     files through the server's `/api/v1/downloads` into
     `kept/<plugin>/<media type>/<item>`, its art in `art/` beside them,
     whole or not at all, with step and bytes; `GET /api/v1/kept` lists
     them with sizes and what's missing (checked on start and when listed
     or served), `DELETE` removes one. For a plugin not running here, the
     downloads endpoints (assets, file with `Range`, grants) answer from
     what's kept, so a viewer installed on the device plays it offline. A
     kept item's art is served from beside it; an unkept one's is passed
     through to the server, never kept, and offline is a placeholder. The
     inspector's **Keep offline** (the shell, for the followed server's
     items) and Settings → This device's list with **Remove**.
     ([Desktop app](administering/desktop.md#desktop-app))
     Left: a kept item's bundle (`.zip`); the browser's OPFS copy; the
     user's requests offline (a plugin's documents, with no core list to
     take: the core can't name them); art of titles only the server's live
     search or Discover shows (not in the listing or calendar, so passed
     through and not cached).
     **Done** (199abd11), kept items' folder names safe on every system: each
     of plugin, media type and item id is percent-encoded all but
     lowercase letters, digits and `-_.~`, in lowercase hex
     (`palantarr_sdk::file_names::folder_name`), so a device name (`CON`,
     `nul.txt`, `COM1`, `LPT9`) is escaped, a last dot too, and two ids
     never share a folder where case is ignored; the reserved names are
     one list, `file_names::windows_reserved`, which file-ops' path
     templates use too; a kept or downloaded file's own name gets a `_`
     before a device name and loses a last dot or space.
     **Done** (6f472885), the listing in every merged view, and long ids: on a
     server keeping a copy, the library summary (the nav's counts), the
     media types and search take the followed server's items as last seen
     too, through one function (`offline::listed`, the library page's as
     well): counted as available only when kept here, a type only the
     followed server has listed with its plugins there and served here as
     a library and search (the listing now keeps the server's media types),
     and search finding them as the library's text search does
     (`library_page::Needle`). A folder name past 255 bytes
     (`file_names::NAME_MAX`) is cut short, never inside an escape, and
     ends `%%` and a SHA-256 prefix of the whole id, so it's never another
     id's; a kept item's id is read from its record, never its folder.
     ([Following a server](administering/configuration.md#following-a-server))
     **Done** (e4c29d42), the calendar offline and the not-held artwork cache:
     the listing takes the server's calendar too (30 days back, 120
     ahead), merged into this server's calendar by
     `offline::listed_calendar`, beside `listed`. Art passed through for a
     title held neither there (`available`) nor here (kept) is kept as a
     thumbnail (`offline/art_cache.rs`: JPEG, 342 px on the longest side,
     in `art-cache/`), answering when the server can't be reached; past
     `PALANTARR_ART_CACHE_MB` (200) the one read least lately goes, and an
     entry goes once its title is held there or kept here (worked out
     again at each listing, keep and removal). A held title's art is never
     copied. Scaling is the `image` crate (JPEG, PNG and WebP read, JPEG
     written; the server's only). (`a_cached_thumbnail_answers_offline`,
     `an_entry_is_dropped_once_its_title_is_held`,
     `offline_the_calendar_shows_the_followed_servers_upcoming_titles`)
     ([Following a server](administering/configuration.md#following-a-server))
     **Done** (8e794890), kept converted: a setting of the device keeps what
     its server can convert as it plays converted, in place of the file, for
     a device that can't play every file. A plugin says a conversion can be
     kept whole (`MediaAsset::keepable`) and lists its parts
     (`parts.json`, `AssetParts`); the core knows no format.
     **Done** (74e2bac9), a kept item's files in one `.zip` with the server
     out of reach.
     ([Desktop app](administering/desktop.md#desktop-app))
     Requests made offline are decided (79c83af3, 237): said, and what was
     typed kept, not queued.
     Left: the copy in a browser. The desktop and Android apps keep one, so
     it's for an iPhone, and waits with mobile (the Order's Deferred). It's
     a second offline server, in a service worker: the shell and the
     plugins' screens from its cache; `/kept`, the listing, art, assets and
     grants with `Range` from OPFS; documents written offline and sent when
     back; each copy its user's, in a browser others may sign in to; https
     only. Principle 4's one UI holds only if it answers the same API.

231. **Tags: every item taggable, the library filtered by them across
     media types** (owner, 2026-12-14, answering 190's groupings gap).
     - Groupings are both: a catalogue's collections (a film series, a
       franchise) and ones users make.
     - Every item is taggable. A tag is a prefix and a value; a plugin
       declares its prefixes per media type (films: `director`, `cast`,
       `writer`; books: `author`, `illustrator`; and so on), as the
       generic way to carry such metadata. A catalogue's collection is
       a tag too (`collection`).
     - The whole library is filtered by them ad hoc, across media types:
       `genre:horror` shows horror of every type, `author:xyz` everything
       by one author.
     - Built on what exists: declared fields of kind `Tags` (`genres`,
       `authors`, `subtitles`) are the tags, a field's id its prefix.
       The core matches prefix and value as opaque strings (principle
       10); a type that declares no such prefix has nothing matching.
     - Assumed: users' own tags are per user (keyed by `User::id` and
       the item's `external_ids`), under one prefix, `tag`; prefixes are
       singular (`genre`, `author`), renamed outright; values match
       whole and case-insensitively.
     - Following (owner, 2026-12-14): a user follows a tag (`director:x`,
       `studio:y`, `collection:z`), each follow with its own mode, chosen
       by the user: notify of new titles, add them to the user's requests,
       or only show them (Discover, the calendar). An enum, per follow.
     - Parts: 1, the contract, the library's tag query and users' own
       tags; 2, plugins fill their prefixes; 3, the UI (tags as links,
       the query in the library's search, tagging an item); 4,
       following; 5, demo media that shows it.
     - Prefixes are shared by meaning across media types, never per type
       (owner, 2026-12-14: "games? studio? author?"), so one filter finds
       a person's or company's work of every type: `author` wrote it
       (a book's author, a comic's or film's writer), `artist` drew or
       performed it (a comic's artist, a book's illustrator, music),
       `studio` made it (a film's production company, a game's
       developer), `publisher` put it out; `director`, `cast` and
       `narrator` stay as their types have them.
     - Part 5, the demo (owner, 2026-12-14): public-domain works that
       share a tag across media types, so `genre:horror` or
       `author:"Mary Shelley"` returns a book, its audiobook, a film and
       a comic together. Candidates, each checked public domain (US, and
       noted where elsewhere differs) and its source recorded: Frankenstein
       (the novel, a LibriVox reading, the 1910 film); Dracula and
       Nosferatu (1922); Sherlock Holmes (stories, readings, silent
       films); golden-age horror comics now public domain; a public
       domain recording of Danse Macabre for music. Real works, so
       the demo plugins' labels still say "demo" (the convention), and
       from the same open sources as the demo data already uses.
       Covers too, under item 32's rule (art only where its licence
       allows redistribution, credited): today's demo items carry none,
       so the Pages demo shows letters. Each public-domain cover is a
       small committed file under `web/assets/demo/`, referenced like any
       artwork, so the Pages snapshot renders it. The snapshot script
       makes them (owner, 2026-12-14): `demo-files.mjs` fetches each demo
       item's cover from its licensed source, scales it to a thumbnail,
       writes it (a file, not base64 in the JSON: smaller, a readable
       diff, cached by the browser) and points the item at it; `--check`
       fails on a missing or stale one; a source not on its list of
       licences is refused, and each cover's credit is written with it.
     - **Done** (94759b2b), part 1: the SDK's `tags` fields have singular
       ids (`Field::genre()`, `author()`, `subtitle()`, and plugins'
       `tags` and `languages` as `tag` and `language`; igdb's
       `platforms` left, as `platform` is an enum), with constructors
       for `director`, `cast`, `writer`, `illustrator`, `artist`,
       `studio`, `developer`, `publisher`, `collection` and `tag`. The
       library page's `q` takes `<prefix>:<value>` terms
       (`genre:horror author:"Ana Bell"`): a prefix a declared
       filterable field's id, ignoring case; the value whole, ignoring
       case, quoted for spaces; terms ANDed, a repeated prefix too, and
       with `filter.<field>`, one list; any other word (`Re:Zero`) the
       text search. Facets count a field's values over the other
       terms, across the types asked (none: all). Users' own tags:
       `GET /api/v1/tags` (`{tags}`), `PUT`/`DELETE /api/v1/tags/{tag}`
       with `{media_type, external_ids}`, kept per `User::id` against
       each id (`user_tags`); the server declares `Field::tag()` on
       every page and adds the user's tags after a plugin's. The demo
       cuts terms alike (`web/lib/library-page.js`, the shared corpus);
       `api.userTags()`, `api.tagItem(tag, item, on)`.
       ([Items and fields](developing/plugins/contract.md#items-and-fields))
     - **Done** (2db16117), part 2, films and series: TMDB's lookup asks
       `credits` (films) and `aggregate_credits` (series) in its one
       call: a film's `director`, `cast` (top-billed 10), `writer` (its
       writing crew), `studio` (production companies) and `collection`;
       a series' `cast` (top-billed 10 over every season), `writer` (its
       creators) and `studio` (networks, then production companies); at
       most 10 names a prefix, recorded answers re-recorded for the
       three lookups. Movies and TV keep a lookup's tags with the title
       (`Described::catalogue_tags`: the catalogue's fields that are
       lists of names, replaced prefix by prefix), so the library shows
       them without asking again; a title only scanned isn't looked up
       and has none. Radarr: `studio` and `collection` (its listing
       names no credits); Sonarr: its network as `studio`; Plex: what
       its listing names, `director`, `writer`, `cast` (its few), `studio`,
       `collection`; Jellyfin: every studio as `studio` (its listing
       isn't asked for people). `studio` is a tag everywhere, so the
       film and series types agree.
       ([TMDB](../plugins/tmdb-integration/docs/README.md))
     - **Done** (fd0d42bd), part 3: in the inspector each value of a
       `tags` field is a link, `#view?plugin=library&id=library&q=<prefix>:<value>`
       (the view by media type that reads the library), which opens the
       root over every type with that query, kept as its own; Back
       returns. The library's search box shows the query's terms as
       chips (× or Backspace takes one out), takes a whole term typed
       and followed by a space or Enter, and offers, as a combobox,
       the prefixes (the page's filterable fields) and then their
       values (the facets' counts; `tag:`, the user's own too); a term
       still being typed counts once finished. Nothing matching, it
       names the terms that match nothing alone (each asked by
       itself), or says they match nothing together, each with
       Remove. An item takes the user's own tags (`own_settings`, and
       an item with external ids): added with theirs offered, taken
       off, both at once, a failure undone and said with a Retry. One
       parser: `queryTerms`, `termText`, `typedTerms` and `suggest`
       (`web/lib/el.js`, the host API's, so a framed screen has them),
       read by the demo's page too; `userTags()` on the host API. The
       demo's two films carry `tag` values.
       ([Library](../plugins/library/docs/operating.md))
     - **Done** (2db16117), part 2, books, comics, games and music: prefixes
       shared by meaning across types (`author` who wrote it, `artist`
       who drew or performed it, `publisher`, `genre`, `collection`),
       `narrator` for audiobooks (`Field::narrator()`, three plugins).
       Audiobookshelf: `author`, `narrator`, `collection` (each series,
       its number cut), `publisher`, `genre`; Readarr/Chaptarr: the same
       but `publisher`; LibriVox: `narrator` (each section's readers);
       Grimmory: `author`, `collection`, `publisher`, `genre`; Komga
       (series' books' credits) and Kavita (a looked-up series only; its
       list has no metadata): `author` (writers), `artist` (pencillers,
       inkers), `publisher`, `genre`; MangaDex: `author`, `artist`
       (included in the one answer, corpus re-recorded); Suwayomi:
       `author`, `artist`; Comics and Kapowarr, Mylar3, Comicarr
       (`palantarr-comic-series`): `publisher` a tag, Comics' series its
       `collection`; RomM: `collection` (franchises and collections);
       Lidarr: `artist` (an artist's own name); Navidrome: `artist` a
       list (OpenSubsonic's `artists`, else Subsonic's one), `genre`
       likewise. IGDB's platform list is its own id, `released_on`, apart
       from a held copy's one `platform` (Games reads it). Left: IGDB's
       `studio`, `publisher` and `collection` need its query's fields
       widened and its corpus recorded again from an account; the
       Archive's `subject` the same; RomM's companies don't say who
       developed or published. Demos: comics and manga `author` and
       `artist`, so `author:` and `genre:classic` cross types.
     - **Done** (2db16117), part 2, shared prefixes and the games and Archive
       catalogues: films and series write as `author` (TMDB's writing
       crew and a series' creators, Plex's writers, Movies and TV), so
       `author:` finds a writer's books, comics and films together; the
       SDK's `writer()`, `illustrator()` and `developer()` are gone, and
       nothing declares them. IGDB's one query asks
       `involved_companies.company.name` (with `.developer` and
       `.publisher`), `collections.name` and `franchises.name`: a game's
       developers are its `studio`, its publishers `publisher`, its
       collections then franchises `collection` (corpus re-recorded for
       the game queries only). Games keeps a lookup's tags with the game
       and declares `studio`, `publisher` and `collection`. The
       catalogues' name lists are one helper,
       `palantarr_catalogue::tag_names`. The Archive's `subject` isn't
       taken: its recorded answers' subjects are uploaders' keywords as
       much as genres (`1903`, `Edwin S. Porter`, `Youtube`, `32C3`,
       `PR`, Library of Congress headings like `Sisters -- Drama`), so as
       `genre` they'd be noise.
       ([IGDB](../plugins/igdb-integration/docs/README.md))
     - **Done** (93090c8d), part 4: a capability, `catalogue.tagged`
       (`CatalogueTaggedRequest`: prefix, value, media type or any,
       `since`, limit; answers `CatalogueResults`, merged), offered by a
       catalogue that sets `Catalogue::TAGGED` and kept by its cache
       (`CatalogueCache::kept`). TMDB answers `director`, `cast` and
       `author` (a person's combined credits; `author` their writing
       and created series), `studio` (discover by every company of that
       name), `collection` and `genre`; IGDB `studio`, `publisher`,
       `collection` (then franchise) and `genre`; recorded answers for
       each. Requests keeps tag follows per user (`tag-follows`,
       `{prefix, value, media_types, mode}`, mode `notify`, `request`
       or `show`): `POST tags/follow` (again: the mode changed),
       `tags/unfollow`, and `GET follows`' `tags`, each with what was
       last found and its failure. The `follows` job asks for each due
       follow (25 a run, each every 12 hours, titles since it was
       followed), remembers what each has seen, and on a new title emits
       `follow.titled` to its follower (Notifications says it), opens a
       request in their name (by their group's rules then, waiting for
       an approver, its message the follow), or does nothing. A
       catalogue limiting palantarr or refusing its key isn't asked
       before its `retry_after` (an hour without one): the others are
       asked by name meanwhile. Requests offers `discover` (an
       `upcoming` list) and `calendar` of the caller's followed titles,
       each marked when held (the library asked by the tag). The UI: a
       `tag.action` slot beside each tag link (the inspector; the
       library's chips when it runs in the app), Requests' **Follow**
       with the three modes, and the Following tab's Tags, the mode
       changed or removed there.
       ([Requests](../plugins/palantarr-requests/docs/README.md#following-a-tag))
     - **Decided, a follow's requests go straight through** (owner,
       2026-12-15): "follows should auto approve their requests, no
       friction"; a user who wants to pick and choose follows to be told
       or to see, not to have it asked for. Choosing the request mode is
       the follower's approval, ahead of each title.
     - **Done** (926c239e), a follow's requests go straight through: a
       request a follow opens is sent to its manager at once, decided by
       its follower, whatever `autoApprove` says; the group's access
       rules, the quotas and an open request for it still hold. The job
       sends it on Requests' own account, naming the follower: the
       server's `requests` and `requests/allowed` take `for_user`
       (`RequestFor`; `host.request_for`, `host.request_allowed_for`),
       with no grant, for a plugin with `request` approved for the
       item's media type, of a user it keeps something for (any, acting
       with `manage_users`) who signed in and may request. Their
       policies are checked, the item described by the plugin taking it
       as the server, which then asks it with no one's grant. A title the
       rules or policies refuse is kept on the follow as refused (why,
       **Refused** on the Following tab) and not asked again; one that
       fails otherwise is the follow's error, and the job's.
       ([Requests](../plugins/palantarr-requests/docs/README.md#following-a-tag),
       [Plugin API](developing/plugins/plugin-api-and-policies.md))
     - **Decided, public domain anywhere** (owner, 2026-12-15): the demo
       keeps a work or cover public domain in the US whatever its status
       elsewhere (Nosferatu's poster, Frankenstein #12's cover).
     - **Done** (9245aa1f), part 5: public-domain works sharing tags across
       types, so `author:"Mary Shelley"` finds a book, its reading, a
       film and a comic, `author:"Bram Stoker"` and
       `author:"Arthur Conan Doyle"` a book, a reading and a film, and
       `genre:horror` every type but games. Demo books adds Dracula and
       The Adventures of Sherlock Holmes (Gutenberg) and offers
       `audiobook`, three LibriVox readings with their `narrator`;
       Demo manga & comics adds Briefer's Frankenstein #12 (1948, public
       domain in the US, not renewed); a new demo, `demo-films-music`,
       has the 1910 Frankenstein, Nosferatu (1922) and Sherlock Holmes
       (1916) with `author`, `director`, `cast`, `studio`, and a 1915
       Danse macabre (`music`, `artist`). An adaptation's `author` is its
       writers and the source's (Nosferatu's original intertitles named
       Stoker's novel); `collection` is the work. Each source and status
       is in its plugin's docs page. Covers, only where the image itself
       is public domain (ten: three first editions, three LibriVox
       covers, three film posters, the comic's): a title's `cover` is
       served by its plugin (`cover/<type>/<id>.jpg`, passed on from its
       source), and `demo-files.mjs` fetches each from a listed source
       (`lib/demo-covers.mjs`: Commons, English Wikipedia's PD-US
       uploads, the Archive, each with its licences; anything else
       refused), scales it in a pinned Alpine container to 200×300 at
       most, and writes it under `web/assets/demo/images/<plugin>/` with
       its credit beside it; `--check` fails on a missing, stale or
       orphaned one. In the demo a plugin's image is its copy there
       (`pluginImageUrl`, `loadPluginImagesFrom`).
       ([Demo films & music](../plugins/demo-films-music/docs/README.md))
     - **Done** (4feb9f1e), demo covers served by their plugins: a live demo
       plugin fetched each cover from its source on every request, so a
       stack's covers (and `verify`'s screens) hung on Commons and the
       Archive answering. Each thumbnail and its credit now live in the
       plugin's `covers/<type>/<id>.jpg`, compiled in
       (`palantarr_demo_catalogue::covers!`, `include_bytes!`: native and
       wasm32-wasip2 alike) and served with an `ETag`, never fetched
       (`Demo::cover_problems` holds titles and thumbnails to each other).
       `demo-files.mjs` writes thumbnails there and copies them to
       `web/assets/demo/images/` for the static demo; `--check` fails on a
       missing, stale or stray one in either. In the demo an `<img>` a
       screen makes with `el` of a plugin image loads the static copy
       beside the app, so it holds under Pages' `/<repo>/`.
     - **Done** (161359b0), scanned titles' tags: a native manager's scan
       (Movies, TV, Games, Comics: `Scans::scan_library_with`) looks up
       each title kept with the catalogue's ids and no lookup answered
       (`Described::wants_details`) by those ids, the lookup a request
       has (`catalogue.lookup`), and keeps its tags, prefix by prefix,
       and what the title lacked (overview, date, link, genres, rating,
       other names and ids), its title and year its own
       (`Described::detailed`, `Collection::look_up_details`). Each
       lookup is one of the scan's `CALLS_PER_SCAN`, after identifying
       (one `Asking` threaded through `scan_root`; a by-ids answer
       identifying had is reused); the rest wait for later scans, as
       does everything once the catalogue limits palantarr or refuses
       its key, and the outcome says "Looked up the details of n of m
       title(s); k waiting on …". An answered lookup (with the title or
       without) marks it (`looked_up`), so later scans don't ask again;
       a request's lookup still replaces its tags. No catalogue set up
       or offering it (`Unanswered::Unoffered`): asked once a scan,
       nothing marked or waiting.
       ([Movies](../plugins/palantarr-movies/docs/README.md))
     - **Done** (926c239e, every bullet), each part above.

232. **The app signs in to a server behind a login** (owner, 2026-12-27).
     The device flow the CLI has, in a crate both use; the app's own client
     (`palantarr-app`), so it's revoked apart from the CLI's.
     - Connecting, the app learns from the server that it needs a login and
       where, shows the code and the address to open, and says each step.
     - Tokens are sealed in the app's data folder, never in the browser or
       a log; refreshed before a pass; a refused refresh says "sign in
       again" and leaves what's kept usable offline.
     - Tests: `a_copy_follows_a_server_behind_a_login`,
       `a_token_is_refreshed_before_it_expires`,
       `a_refused_refresh_asks_to_sign_in_again`,
       `the_tokens_never_reach_the_page`.
     - **Done** (de907eb1, every bullet): the device flow is
       `crates/device-login`, shared by the CLI and the app; the web app
       says where the app signs in at `/app-login`; tokens are sealed in
       `logins.sealed`. Not offered behind `auth.external`. Untried: the
       real app window, a provider other than Dex.
       ([The app's sign-in](administering/users-and-login.md#the-apps-sign-in))

233. **Groups an admin makes, and offline apart from download** (owner,
     2026-12-27).
     - Admins add, rename and remove groups and choose each one's
       permissions; `admin`, `user` and `guest` stay as they are. A
       group with users isn't removed until they're moved.
     - `keep_offline` beside `download_media`: the first keeps a title
       inside the app, which can remove it; the second gives a file to
       take anywhere. The server enforces both; it isn't copy protection.
     - Tests: `a_group_an_admin_made_has_only_its_permissions`,
       `keeping_offline_needs_no_download_permission`,
       `download_is_refused_to_one_who_may_only_keep`,
       `a_group_with_users_is_not_removed`.
     - **Done** (de907eb1, every bullet): groups are kept in the store under
       stable ids, and nobody gives a permission they don't hold; removing
       one never widens a frontend. Keeping has its own `/keep` routes;
       either permission plays. A device's settings sync needs
       `own_settings`.
       ([Groups](administering/users-and-login.md#groups-and-permissions))

234. **Kept titles look after themselves** (owner, 2026-12-27; 230's next
     step).
     - An asset has a version, opaque, changing when its bytes do; a kept
       title whose server copy changed says so and is kept again.
     - Rules on a device: keep what I asked for as it arrives, and what
       has a tag; under a size limit, on unmetered networks only if asked.
       A title kept by hand is never removed by a rule.
     - An archive is kept once, not also entry by entry; a new copy
       replaces the old only once whole.
     - Tests: `a_replaced_file_shows_the_kept_copy_out_of_date`,
       `a_requested_title_is_kept_when_it_arrives`,
       `a_rule_stays_under_its_limit`,
       `a_title_kept_by_hand_outlives_the_rules`,
       `an_archive_is_kept_once`.
     - **Done** (79c83af3, every bullet): `MediaAsset.version` and `inside`;
       each copy in its own folder, `kept.json` naming the current one;
       the `requested` service; rules in `keep-rules.json`, followed
       after each pass. An archive is kept as its parts when all are
       listed. A server that gives no version has a replaced file noticed
       by its size alone. Untried: a phone on mobile data.
       ([Desktop](administering/desktop.md))

235. **Setup, profiles and invites** (owner, 2026-12-27; on custom
     frontends).
     - One app and one codebase everywhere; what a device is (client,
       client with a copy, server) is a setting, asked by a setup wizard
       on first start and changed later (owner). One question a screen,
       in plain words, the likely answer first, Back always there; no
       word a newcomer wouldn't know.
     - Client: type an address or scan the invite's QR code. An address is
       taken as people write it (`home.example.com`, no scheme), tried
       over `https` first, and a wrong one says what's wrong and what to
       do. Then sign in, then done; keeping a copy is the default on a
       phone and a handheld, explained in one line.
     - Server: a choice for those who want it, never the way in by
       accident; says what it means for the device.
     - A profile is a frontend with who it's for: its screens, media types,
       group and offline rules. Plugins contribute ready-made ones, so the
       core names no media type.
     - An invite is a link and a QR code naming the server and the
       profile, no secret in it: the app opens it, signs in, and lands
       there. Signing in stays the provider's job.
     - The app suggests what suits the device (large controls with a pad,
       unmetered only on a phone); the user's own choice always wins.
     - Tests: `setup_takes_an_address_without_a_scheme`,
       `a_wrong_address_says_what_to_do`,
       `a_scanned_invite_fills_in_the_server`, `an_invited_user_lands_in_their_profile`,
       `an_invite_holds_no_secret`,
       `a_profile_shows_only_its_media_types`.
     - **Done** (985b0030, every bullet): the wizard (`web/lib/setup*.js`,
       `/v1/device/probe`), invites (`/invite/<slug>`, the QR code made
       and read in the app), profiles (`media_types` and `keep` on custom
       frontends, enforced through `User::types`), expected groups
       (`PUT /api/v1/users/{id}/expected`). Untried: a real camera, a
       handheld. No e2e spec yet.
       ([Desktop](administering/desktop.md),
       [Users and login](administering/users-and-login.md))

236. **`device-sync`: a device's folders in step with the server** (owner,
     2026-12-27; an exception to "no new plugins until movies").
     A plugin on the device's server, for programs outside palantarr. It
     names none of them.
     - Builds on: `crates/server/src/offline` (kept files and their
       ranges), `crates/server/src/follow.rs` (versions, bases, both kept),
       `crates/store/src/plugin_data.rs`, `crates/file-ops`,
       `crates/server/tests/common/followed.rs`,
       `tests/stack/tests/wasm_host.rs`.
     - Hosted, in the sandbox, which already opens the folders an admin
       sets and no others. The device's user installs it: never handed over
       by the server followed, whose later versions would hold the folder.
     - A folder in a list of settings is opened as one alone is.
       `a_folder_in_a_list_is_opened_only_when_set`.
     - Kept files on the plugin API, for an approved plugin and a user who
       may download. `an_unapproved_plugin_reads_no_kept_file`,
       `one_who_may_only_keep_has_nothing_placed`.
     - Kept titles copied to a folder and layout per media type.
       `a_kept_title_is_placed_in_its_folder`,
       `a_large_title_goes_on_where_it_stopped`,
       `a_placed_file_the_program_changed_is_not_replaced`,
       `an_executable_is_not_placed`,
       `a_full_disk_leaves_the_old_file`.
     - Files a user keeps, past a document's 1 MiB: bytes by digest beside
       the store, named by an ordinary document (path, digest, size), in
       backups too. `a_file_over_a_documents_limit_is_kept`,
       `bytes_not_matching_their_digest_are_refused`,
       `a_backup_holds_users_files`.
     - Following moves them, bytes before the document naming them, and
       only for the server and user they belong to.
       `a_files_bytes_arrive_before_its_entry`,
       `another_servers_user_gets_none_of_these_files`.
     - Saves both ways, by what's on disk, what was last agreed and what's
       stored, never by clocks: `the_same_change_on_both_is_no_conflict`,
       `a_wrong_clock_decides_nothing`,
       `a_save_changed_on_the_device_reaches_the_server`,
       `a_save_changed_on_both_keeps_both`,
       `a_file_still_being_written_waits`,
       `a_file_open_in_a_program_is_left_and_said`,
       `names_that_differ_only_by_case_are_both_kept`.
     - Following carries a document's deletion, so the plugin deletes one
       only when asked to everywhere, never for a missing file.
       `a_deleted_file_is_not_deleted_elsewhere`.
     - A followed server is not trusted with the disk:
       `a_hostile_server_writes_nothing_outside_the_folder`,
       `a_link_out_of_the_folder_is_never_followed`,
       `a_folder_kept_by_another_is_refused`.
     - Its page shows each folder's step, progress, what waits and why, and
       conflicts to settle.
     - Assumed, owner to review: placing needs `download_media`, saves
       `own_settings`; in a conflict the program keeps the device's; titles
       are copied, not linked; programs aren't placed; an unchanged copy
       goes once its title isn't kept; 64 MiB a file and 5 GiB a user;
       looked at every 60 s.
     - Not: Android, a watcher, links, known programs' presets, the in-app
       emulator's saves, merging; other transports (an
       `<tool>-integration` later, if wanted).
     - **Done** (6b84453b, a92b2b18, 37749d5d, every bullet), and a server put
       back from a backup is noticed, and given back what it lost.
       ([Device folders](../plugins/device-sync/docs/operating.md)) Not
       yet tried on a real device.

237. **A device with a copy has its server's screens** (found 2026-12-27:
     the copy's own server runs only library, calendar and search, so
     someone on it can't make a request).
     - The plugins of the server followed appear on the device: their
       screens, actions and forms, asked of that server while it's
       reachable, as the user signed in there; its permissions and
       policies hold. One that also runs on the device answers here.
     - Offline, a screen that needs the server says so and what still
       works; none disappears.
     - A request made offline waits and goes when back (229's queue where
       the plugin's documents allow it), or says it can't.
     - Tests: `a_request_is_made_from_a_device_with_a_copy`,
       `a_screen_that_needs_the_server_says_so_offline`,
       `a_plugin_on_both_answers_from_the_device`,
       `the_servers_permissions_hold_through_the_copy`.
     - **Done** (79c83af3, every bullet): `crates/server/src/followed` takes
       the followed server's screens each pass and passes on a fixed list
       of routes, for the device's own user alone. Its screens always run
       framed and see its server's views, not the device's. A request made
       offline isn't queued: the screen says so and keeps what was typed.
       ([Desktop](administering/desktop.md))

238. **A copy gets its plugins from its server** (owner, 2026-12-27; found
     on the emulator: the registry couldn't be reached, so the app had no
     plugins, and offline no library, reader or player).
     - A plugin says it's for devices (a manifest flag: the library, a
       viewer) and serves its own hosted build (`GET /v1/module`), so its
       server has it however it runs, pod or in process. Additive: one
       without it is simply not offered.
     - A device keeping a copy installs those from the server it follows,
       as its user, with progress and Retry, and updates them when the
       server's change; removed with the copy. It never asks a registry
       for them. A device that's the server itself installs as before.
     - Code from another machine: the host's sandbox, framed screens unless
       its signature proves it, and no folder, outside host or acting
       right that wasn't approved on the device.
     - Tests: `a_copy_installs_its_servers_plugins`,
       `a_copy_works_offline_with_no_registry`,
       `a_module_changed_there_is_updated_here`,
       `a_servers_module_gains_nothing_unapproved`,
       `a_plugin_with_no_module_is_not_offered`.
     - **Done** (70f00934, every bullet): `for_devices` in the manifest and
       `GET /v1/module`; the server lists them at `/api/v1/modules` (needs
       `keep_offline`); a copy installs them each pass, held to their
       digest. Also fixed: reinstalling over a running hosted plugin, a
       framed reader's range requests with no login. Left: 241.
       ([Security](administering/security.md))

239. **The app's journeys as a script, and the guides' screenshots from
     them** (owner, 2026-12-27; a walk through setup by hand on the
     emulator found three faults the browser specs can't see).
     - Builds on: `tests/e2e` (the browser specs and their screenshots),
       `compose.yaml`.
     - Playwright drives the installed app's own WebView on the emulator,
       with a throwaway server and demo plugins beside it:
       `./palantarr.sh android-e2e`, one command here and in a workflow.
     - Journeys: set up by address and by invite, with and without a
       login; the library drawn with the app's look; a title kept, then
       opened with the server stopped; its place back on the server after.
     - Setup and invites also as ordinary browser specs, so `verify`
       covers them without an emulator.
     - The workflow runs it on demand, not on each push; a
       failure keeps its trace, screenshot and the device's log.
     - Screenshots are a lane of their own on the same steps (as 214),
       demo data only, phone-sized, written to `docs/assets/screenshots/`
       and used by a guide for someone invited: get the app, connect, keep
       a book, read it offline. Retaken by command, never by the tests.
     - Tests: `setup_opens_the_app`, `a_framed_screen_has_the_apps_look`,
       `an_invite_opens_its_profile`,
       `a_kept_title_opens_with_the_server_stopped`.
     - **Done** (58d5571c, 0bd05737, every bullet).
       ([Browser tests](developing/palantarr/browser-tests.md),
       [On a phone](operating/phone.md)) Not yet tried on a real phone.

240. **The desktop app's own window, tested and filmed** (owner,
     2026-12-27: Playwright wherever it solves it; the owner's own desktop
     automation toolkit is the glue for the rest, and is improved where it
     falls short). Left: the guide videos.
     - Builds on: `tests/e2e/android` (239's journeys),
       `desktop/tauri.conf.json`.
     - Windows: Playwright over the WebView's debugging port, on 239's
       journeys.
       **Done** (c9ab4797, [the installed app](developing/palantarr/browser-tests.md#the-installed-app)):
       `./palantarr.sh windows-e2e`, and what a window alone has: its title,
       and nothing left running once it's closed.
     - Linux, whose WebView has no such port: the toolkit installs the
       package, opens it, goes through setup and closes it. **Done** another
       way (`desktop/linux/starts.sh`): the package's window over WebDriver,
       in a container, through setup, each time it's built.
     - Guide videos, demo data only: recorded and narrated by the toolkit,
       or by Playwright where a page is all there is to show, from one
       script per guide, so a changed screen means a rerun, not an edit.
     - A gap met is fixed in the toolkit, not worked around here; it's
       pinned to a release of it.

241. **A place reached offline is kept, and sent on** (2026-12-27, from
     238: a kept book opens with the server away, but where the reader got
     to is refused and lost, against what setup promises).
     - Builds on: `crates/server/src/viewers.rs` (progress),
       `crates/server/src/follow.rs` (what waits to go, and sending it),
       `crates/server/src/offline/playing.rs`.
     - The device keeps the place of a kept item, for its user, and answers
       with it while the server is away.
     - Sent when the server answers again; it survives the app closing.
     - Places set on both since: the one reached later wins, by when it was
       reached, not when it was sent. A finished title stays finished
       unless started again later.
     - The reader and player say nothing of it unless keeping it fails.
     - Tests: `a_place_reached_offline_is_kept`,
       `a_kept_place_is_sent_once_the_server_answers`,
       `the_later_place_wins`, `a_kept_place_survives_a_restart`.
     - **Done** (0e823895, every bullet): a place is a document of its user's in
       the server's own collection, on every server; a device's goes with
       the pass that sends any document, and the server says which stands,
       by when each was reached, the device's clock put right. A refused
       one is said in the sync status and holds up no other
       ([Following a server](administering/configuration.md)). Not checked:
       in the real app.

242. **An upgrade to the same name destroys the old file** (review,
     2026-12-27, reproduced). An import always writes over what's at its
     destination, and what's replaced is recycled only when its path
     differs: with a template that has no {quality}, television's, comics'
     and games' defaults, the old file is gone for good, against the docs.
     - Builds on: `crates/file-ops/src/recycle.rs`,
       `crates/file-ops/src/transfer.rs`, `crates/manager/src/files.rs`.
     - Whatever is at the destination is recycled before it's replaced, in
       the shared code, for every manager and for a subtitle; if it can't
       be, nothing is replaced and it says why.
     - Not when the destination is the source already (an import repeated,
       or a hardlink of it): nothing is recycled and nothing changes.
     - On Linux that repeat also leaves a hidden staging link behind, which
       holds the space after the file is deleted: none is left.
     - A scan replaces a held file only with a better one, by the title's
       profile: today it imports whatever is in the downloads folder again
       each time, so two downloads of one title swap for ever and the worse
       can win (found in 242's review, 2026-12-27).
     - Tests, each manager on its default template:
       `an_upgrade_to_the_same_name_recycles_the_old_file`,
       `a_file_that_cannot_be_recycled_is_not_replaced`,
       `importing_the_same_file_again_changes_nothing`.
     - **Done** (d85d8c11, every bullet): whatever is at an import's destination
       is in the recycle folder, whole, before one rename replaces it, for
       every manager and for subtitles. A scan takes the best file waiting
       for a wanted title (television: for each episode), and replaces a
       held one only below its cutoff and with one its profile takes as
       better, judged on what each file was read to be; what it leaves is
       in its skipped ([Replacing a file](administering/storage.md#replacing-a-file)).
     - A file a person picks over a better one stays; nothing empties the
       recycle folder (owner, 2026-12-28).

243. **The rest of the review of 2026-12-27.**
     - The project status page says what was last run here and when, by
       commit (check, verify, the live suite), not that CI's word is it.
     - The README says palantarr is experimental, that its native managers
       find, download, rename and replace files, and that the demo, images
       and releases aren't out yet.
     - The scope page says what's so of playing and reading.
     - Which media types a release search is for leaves the SDK
       (`IndexerSearchRequest::search_kind`) for the plugins (principle 1).
     - Principle 2 stands (owner, 2026-12-27: keep to the principles where
       possible), and a check holds it: a plugin depends on the SDK and the
       library crates principle 11 allows, never on the server, its store
       or API, or another plugin. Its words say so.
     - **Done** (bd5e173f, 51502652, d85d8c11, and the status page's last
       runs, every bullet).

244. **The managers in use, on open media and their defaults** (owner,
     2026-12-27: the repo's own open media, not a personal library). 242
     hid behind a test that changed a default.
     - Builds on: `tests/e2e-integration/src/fixtures.rs` (the open media,
       by digest), `tests/managers-live/tests/movies_library.rs` and
       `tests/managers-live/tests/open_movies.rs`,
       `tests/managers/tests/managers_import.rs`, `crates/file-ops`.
     - A library built from the open media the tests already fetch, in the
       messy shapes real ones have: duplicates, bad names, sidecars, a
       file being written, read-only folders, two disks.
     - A games scan takes "Kestrel 2" for "Kestrel": a file is matched when
       its name holds the title (found in 242).
     - Every manager on its shipped settings through a long run of what
       people do: scan, request, import, upgrade, the same again, rename,
       delete, restart midway; with the real download client and media
       server containers the live suite uses.
     - After every step no file is lost: each byte that was there is in
       the library or the recycle folder, by its digest.
     - A run is reproducible from its seed; a loss is a failing test.
     - **Done** (51dedecf, 5f18e791, a40866a4, every bullet): seeded runs of every
       native manager in the ordinary tests, shown to catch 242, and Movies
       with real open films. They found no byte lost since 242, but titles
       of one name mixed up, a stray file on Linux and history repeating.
       ([The long runs](developing/palantarr/architecture.md))
     - Real files in all four; films and episodes through qBittorrent into
       Jellyfin, comics into Komga. Games beside a real server left out: it
       would test only that server's reading.
     - What it left for the owner is decided and done in 249.
245. **How a library is shown is the user's to set** (owner, 2026-12-27:
     "configurable view options, basic level would be zoomable grid, other
     views like list would be good too").
     - Builds on: `plugins/library/ui/library.js` (covers, the table, the
       state kept per media type), `web/lib/user-storage.js`.
     - The covers' size is a slider, resizing them as it moves.
     - A list beside the covers and the table: small art, the title, what
       it's by, and its details.
     - Options: titles under covers or not; which details the list and the
       table show. What's coming up is shown the same ways.
     - Kept per media type, for the user on that device. A framed screen
       kept nothing (a device's library is always one): `storage(name)`
       works there too.
     - Not in it: pinching to zoom, art of another shape than a cover's,
       an admin's defaults.
     - **Done** ((3601216e, every bullet).
       ([Library](../plugins/library/docs/operating.md))

246. **Get the app** (owner, 2026-12-27: does the web interface link to the
     apps?). Nothing does: an invite says to use the app, not where it is.
     - Builds on: `web/invite`, `web/nginx.conf.template`, `palantarr.sh`
       (`android`, `linux`).
     - A page open without signing in, linked from the invite, the user
       menu and the landing page: this device's file first, its steps, its
       size and checksum, and a code for a phone to scan.
     - The files are the deployment's own, from a folder it serves: no
       public release needed, and the app matches its server.
     - A platform with no file says so.
     - Before the app goes to others: a signing key of the owner's (a
       later change of key means installing again), and the Linux
       package's GPL terms. The owner's to do.
     - Tests: `the_file_for_this_device_comes_first`,
       `a_platform_without_a_file_has_no_link`, and in the browser a file
       downloaded with no login that matches its checksum.
     - **Done** (345e07db, every bullet but the signing key and the
       terms, the owner's).
       ([Offering the app](administering/desktop.md))

247. **Shelves: in progress, finished, recently added** (owner,
     2026-12-27). Where someone got to is kept (241) but only ever read
     one item at a time.
     - Builds on: `crates/server/src/places.rs`, `crates/sdk/src/payloads/library.rs`
       (`Progress::merged`), `plugins/library/ui`.
     - The user's places as a list, the plugins' `progress` merged in,
       the latest first; on a device offline too.
     - A shelf is a saved filter over the library, for any media type: in
       progress, finished and recently added built in; a user's own from
       a tag or a filter they've set.
     - Rows above each library, a Continue widget on Home.
     - What someone opened and when, each time, isn't kept, only the
       last: a history is a record of its own, off until turned on.
     - Tests: `what_was_started_and_not_finished_is_in_progress`,
       `a_shelf_shows_only_what_its_user_may_see`,
       `shelves_open_offline`.
     - **Done** (a92b2b18, 3c45ced6, every bullet; no history, as said).
       ([Library](../plugins/library/docs/operating.md))

248. **A kept game plays with the server away** (found 2026-12-28: the file
     is kept, the emulator that opens it is the server's).
     - Builds on: `plugins/emulatorjs-integration`,
       `crates/server/src/offline`, `crates/server/src/followed`.
     - A viewer declares the files of its own it needs to open an item
       offline; keeping a title fetches them once, by digest, shared
       between titles, and the device serves them and the viewer's screen.
     - About 2 MB a console, counted in what's kept and shown.
     - Saves made offline are held on the device and sent after, by the
       rules a user's files already follow (236).
     - The core names no emulator: any viewer may declare its files.
     - Tests: `a_viewers_files_are_kept_once_for_two_titles`,
       `a_kept_title_opens_with_its_viewers_server_stopped`,
       `a_save_made_offline_reaches_the_server`.
     - **Done** (0da4ac7f, every bullet), more simply: the emulator is a plugin
       that runs on devices ([Plugins for devices](developing/plugins/contract.md#plugins-for-devices)),
       its files in its module (about 9 MB, once a device, not counted in
       what's kept). No viewer declares files, and the core is as it was.
       225's emulator assets as a Directory setting aren't needed.
       Test: `an_emulator_runs_offline_and_a_save_made_there_reaches_the_server`.
       Tried by hand in Chrome with the server stopped, not on a phone or a
       Deck. It found that a hosted manager handed over no file: fixed
       (6311e88b).
       ([EmulatorJS](../plugins/emulatorjs-integration/docs/operating.md))

249. **What a scan does where it can't tell** (owner, 2026-12-28, of 242's
     and 244's questions).
     - Builds on: `crates/manager/src/arrivals.rs`,
       `crates/manager/src/moved.rs`, `crates/manager/src/review.rs`.
     - A file deleted by hand is shown missing, and not fetched again until
       it's asked for.
     - A download any of several titles of its name may be is a person's to
       pick, as is a comic of another year than the one of its name.
     - A game's region isn't part of its name when a request or a download
       is matched to a wanted one. Two regions in the library stay two.
     - As before: films found by a scan aren't upgraded unless monitored,
       the recycle folder is never emptied, and a worse file a person
       picked stays.
     - Tests: `a_file_deleted_is_missing_and_not_fetched_again`,
       `a_download_either_of_two_films_may_be_is_a_persons_to_pick`,
       `a_comic_of_another_year_is_a_persons_to_say`,
       `a_game_kept_with_its_region_is_the_one_requested`,
       `nothing_empties_the_recycle_folder`.
     - **Done** (9c2dffe9, every bullet).
       ([Storage](administering/storage.md#a-file-deleted-by-hand))

250. **Away from the server** (found 2026-12-28, trying 248 offline, and
     left by 225).
     - Builds on: `crates/server/src/offline`, `desktop/android`,
       `web/lib/followed.js`, `web/lib/taken.js`.
     - Android goes on fetching what's kept with the app out of sight and the
       phone locked, by 225's foreground service, and says so.
     - A part of a page that needs the server is a line with a Retry, not
       the page's error.
     - Settings, This device asks again once signed in, so "sign in again"
       goes.
     - Tests: `a_title_goes_on_being_saved_with_the_phone_locked`,
       `titles_a_rule_keeps_one_after_another_are_one_fetching`,
       `web/tests/followed.test.mjs`, `web/tests/taken.test.mjs`.
     - **Done** (4f958058, 05aff7d8, every bullet). On the x86_64 emulator, not
       on a phone.
       ([Android](administering/desktop.md#android))

251. **Which copy is played** (owner, 2026-12-28: several plugins with a
     Play, a dropdown when more than one).
     - Builds on: `web/lib/viewers.js`, `web/lib/item.js`,
       `crates/server/src/media/merge.rs`.
     - The picker beside Play has an entry for each copy a viewer in the
       app can open, beside the links to other apps.
     - Where someone got to is the title's, whichever copy they play.
     - A copy kept on the device is the one played there.
     - Tests: `web/tests/viewers.test.mjs`,
       `a_merged_item_says_what_each_copy_opens_as`.
     - **Done** (a63f9f57, every bullet).
       ([Using palantarr](operating/using.md))

252. **Played through a media server that converts it** (owner, 2026-12-28:
     a stream from Plex or Jellyfin, inside palantarr).
     - Builds on: `crates/media-server`, `crates/server/src/downloads.rs`,
       `plugins/palantarr-player`, `tests/integrations-live/tests/emby_and_jellyfin.rs`.
     - A plugin lists, beside a file, the same converted as it plays: only
       to play, never downloaded or kept. HLS, whose parts are small files a
       hosted plugin can answer, and which can be sought in.
     - A grant for it opens its parts too.
     - The player plays the file as it is, and converted when the browser
       can't.
     - The core knows neither HLS nor a server.
     - **Done** (a63f9f57, every bullet). Jellyfin's against a real one; Plex's
       against a stand-in only, there being no Plex in the live tests.
     - A copy kept on a device can be converted: **Done** (8e794890, 230).
       ([Player](../plugins/palantarr-player/docs/operating.md))

253. **Playing goes on in the background** (owner, 2026-12-28).
     - Builds on: `plugins/palantarr-player`, `web/lib/viewer-overlay.js`,
       `desktop/android`.
     - The lock screen and a headset's keys show and control what plays.
     - Android's foreground service is up while the app plays, as it is
       while it saves (250). Sound first; a film's with the screen off too.
     - **Done** (c74e774b, every bullet), on an emulator.
       ([Player](../plugins/palantarr-player/docs/operating.md))

254. **A film in a window of its own** (owner, 2026-12-28).
     - Builds on: `plugins/palantarr-player`, `web/lib/frame-policy.js`,
       `desktop/android`.
     - A button for the browser's picture-in-picture, where it has one.
     - The Android app's own, which its WebView hasn't.
     - **Done** (c74e774b, every bullet), on an emulator.
       ([Player](../plugins/palantarr-player/docs/operating.md))

255. **Device folders suit any device and program** (owner, 2026-12-28: a
     generic sync, its paths the user's to set; games both ways first).
     - Builds on: `plugins/device-sync`, `crates/server/src/offline`,
       `crates/sdk/src/plugin_api.rs`, `desktop/linux.Dockerfile`.
     - A layout takes any field the title declares (`{platform}/{file}`,
       `{author}/{title}/{file}`): `{title}`, `{file}` and `{id}` are all it
       has, and many programs look in a folder per kind.
     - A folder in the list can be for the titles with one value of a field
       only, for a program that names its folders its own way.
     - A shared folder both ways, files new on either device included,
       tried end to end; what's over the limits (64 MiB a file, 5 GiB a
       user, 5,000 files) is said on the page, by name.
     - A current AppImage.
     - Android, which 236 left out: 264.
     - No program's or device's name in it: neither presets nor paths.
     - **Done** (283b81ac), Android aside: the layout, the value and the
       limits. ([Device folders](../plugins/device-sync/docs/operating.md))

256. **Games finds a collection as it's laid out** (review, 2026-12-28;
     owner: a folder's name shouldn't matter).
     - Builds on: `plugins/palantarr-games/src/names.rs`,
       `plugins/palantarr-games/src/config.rs`,
       `plugins/palantarr-games/src/scan.rs`, shelves (247).
     - A platform knows its usual folder names (`psx` and `ps1`), and more
       platforms are there by default, NES among them.
     - A scan says which folders it knew no platform for: they're skipped
       with nothing said (principle 12).
     - Its platforms in the sidebar: 263, for any library.
     - A scanned game's platform is corrected on its page (259).
     - **Done** (01105607): every other bullet.
       ([Games](../plugins/palantarr-games/docs/README.md))

257. **The emulator's saves and files** (review, 2026-12-28).
     - Builds on: `plugins/emulatorjs-integration/src/lib.rs`,
       `plugins/emulatorjs-integration/ui/keep.js`,
       `crates/manager/src/assets.rs`.
     - One game open in two browsers: the last to save wins, with nothing
       said (`put_kept` expects any version). Reproduced first, then both
       are kept, as a device's copy is.
     - A zipped ROM: the docs say it isn't opened, the assets list what's
       inside. Tried, and whichever is wrong is fixed.
     - In-game saves as ordinary files, for Device folders to carry like any
       other (owner, 2026-12-28): a file for each game, its folder and
       extension the user's to set. What another program makes of one isn't
       checked, nor converted. Done: `plugins/emulatorjs-integration/src/files.rs`,
       on `crates/file-ops/src/steps.rs`, which Device folders shares.
     - SNES by bsnes (GPL-3.0; owner, 2026-12-28; 218 dropped it):
       **blocked** on a core that keeps a save. Tried, 2026-12-28:
       EmulatorJS 4.2.3 has none; 4.3.0-pre's stops at its first frame
       (built without Asyncify, EmulatorJS's issue 1227); the nightly's
       runs, at a steady 60 fps, but keeps no battery save, a save state
       ends the game (`co_serializable` isn't defined), and its address has
       no fixed content. Next: a stable release whose bsnes saves, and the
       plugin moved to it. Building the core here, patched, is the other
       way: a modified core to maintain.
     - More systems (2026-12-29), of those EmulatorJS 4.2.3 knows,
       those below tried with free homebrew unless said. Master System and Game
       Gear are in, by SMS Plus GX. PC Engine, WonderSwan, Lynx, Atari 2600
       and 7800 play too, and wait only for Games to know their platforms.
       Not taken:
       - DS and Nintendo 64: a state is 6.5 MB and 16.8 MB, over the store's
         1 MiB; two of the six Nintendo 64 games tried also crash.
       - Neo Geo Pocket, whose core keeps an in-game save where EmulatorJS
         doesn't read it.
       - Virtual Boy, which plays, PlayStation and Saturn, not tried: their
         files' extensions (`.vb`, `.cue`, `.bin`) are others' too, for 259.
       - Atari 5200: a menu program runs, the one game tried does not start.
       - Mega Drive, 32X, Mega CD, 3DO, arcade: non-commercial cores.
       - ColecoVision, PC-FX: a BIOS that can't be shipped. Jaguar and the
         Commodores: such a one inside the core. Amiga: not tried.
       - PSP, DOS: threads, which the viewer's frame doesn't give.

258. **One use case at a time, all the way** (owner, 2026-12-28: broad but
     shallow, and nothing battle tested).
     - Builds on: `tests/e2e`, `tests/e2e-integration`, `tests/stack`.
     - Proposed, the owner to agree: scenarios on the shipped images, each a
       fresh install, set up in the UI, the whole flow, then a restart, an
       upstream down and an update, its files checked by digest:
       (a) games on a second device (255), (b) films and TV from request to media
       server, (c) someone keeping the managers they have, (d) a family's
       books and comics on a phone. New breadth waits for the first ones.
     - (a) **Done** on the built images, the device a second server in a
       browser ([A second device](developing/palantarr/e2e-tests.md#a-second-device)):
       `./palantarr.sh second-device`. Not covered: the app's own window, an
       update from one version to another, a login.
     - Found by (a), **Done**: Sync now reads the server's library again
       (`POST /api/v1/sync/now?look=true`), which waited ten minutes.
     - (b) **Done** on the built images
       ([Films and TV](developing/palantarr/e2e-tests.md#films-and-tv-from-request-to-media-server)):
       `./palantarr.sh films-and-tv`. Not covered: one season or episode by
       itself, the real catalogue, a converted file, an update from one
       version to another.
     - Found by (b), **Done**: a library Jellyfin found empty; a title
       arriving with the media server down; a series' files on Jellyfin and
       on Plex (Plex's against a stand-in only); an episode's number twice in
       its file's name; blocklist entries lost when a title's downloads
       failed together; releases blocklisted because their source was away.
     - (c) **Done** on the built images
       ([Beside the managers someone has](developing/palantarr/e2e-tests.md#beside-the-managers-someone-has)):
       `./palantarr.sh own-managers`. What it leaves is 267.
     - (d) **Done** on the built images
       ([A family's books and comics](developing/palantarr/e2e-tests.md#a-familys-books-and-comics-read-on-a-phone)):
       `./palantarr.sh family-reading`. What it doesn't cover is listed there.
     - Found by (d), **Done**: an age limit that didn't hold on Home, when
       asking, on a comic's own rating, or on the files of Komga,
       Audiobookshelf, Jellyfin and Plex; Komga's books not opening in the
       Reader; a book's place moving with the screen; Activity not keeping
       up; a signed-out device saying so late. What's left is 267.
     - The live suite run on current code: the status page says it hasn't.
     - Clean clips and screenshots written to a folder, apart from the
       tests. What edits them stays out of the repo (owner).

259. **What a file is, said by a plugin** (owner, 2026-12-28:
     `palantarr-fingerprinter`).
     - Builds on: `crates/probe` (its `kinds`), tags (231),
       `plugins/palantarr-games/src/identify.rs`.
     - Decided: a plugin, not a crate, says what kind of file each one is,
       for every media type, and tags it. Others go by the tags. People
       correct them. Another can take its place. Later an emulator's plugin
       says which tagged media it opens.
     - Proposed, the owner to agree: a capability, files in and tags out,
       with a confidence and why; answers kept until a file changes; for a
       game its header, then folder, then extension; `kinds` moves behind
       it. Tags and corrections are kept outside it, a correction before
       any detection and through rescans. With it away, imports go on by
       folder and are asked again. A viewer accepts a tag as it does a
       content type, opaque to the core.
     - 183's "no identifier plugins" stands: it's about which title a file
       is, not what kind.
     - **Done** (37f401e9): every bullet.
       ([Fingerprinter](../plugins/palantarr-fingerprinter/docs/README.md),
       [the contract](developing/plugins/contract.md))
     - Assumed, the owner to review: the "Proposed" bullet as built; a
       correction is the whole deployment's, made by who manages plugins; it's
       kept by the manager, so replacing the manager loses it (261); it moves
       no file and keeps the title's id; files of one size and the same first
       and last 64 KiB share one; a folder of a platform the owner added
       stands before a tag; a game's file in no platform's folder is taken
       into the library when its header says whose it is, never by its
       extension alone.
     - Not read: FLAC, Huffman, Zstandard, older and parented CHDs; add-ons
       (32X, Mega CD). Not tried on a real disc image or a large library.

260. **A plugin per emulator** (owner, 2026-12-28; later, after 259).
     - Builds on: `crates/server/src/launcher.rs`, 226, 227.
     - Proposed, the owner to agree: thin `<tool>-integration`s on one
       shared crate, launching on the user's own machine first; streaming
       is 227's.
     - A program's approval pins its digest, so each update of an emulator
       is approved again. That's a security control: loosening it is the
       owner's call.
     - Many systems share `iso`, `chd`, `cue` and `bin`: a program takes the
       `platform:` tags (259).

261. **Plugins in repositories of their own** (owner, 2026-12-28; before the
     repository is public).
     - Builds on: `tools/lift-plugin.mjs`, `docker-bake.hcl`,
       `crates/conformance`, `desktop/src/embedded.rs`.
     - Decided: logical groups, in one repository or several, as defaults of
       this one; the core's plugins can be replaced by others'.
     - The swap test: **Done** (899ee275, a751d90b, e74926d3): with the library replaced
       by a plugin of another id (`tests/other-library`), the merged library
       and Home's links work on a real server, and the sidebar, Home, Back
       and search in a browser. A link names what it reads
       (`#view?reads=library`), not a plugin.
     - A replaced plugin's storage goes to the one that replaces it, once an
       admin says so: **Done** (8863daac,
       [Taking over from another plugin](developing/plugins/settings-and-storage.md#taking-over-from-another-plugin)).
     - The same test for `palantarr-requests`: **Done** (55fe3bb4): with another
       requests plugin in its place, what a user asks for reaches the item's
       plugin, is listed as theirs and told to the channels, and an item's
       and a search row's action are the new one's.
     - The contract is steady enough (measured 2026-12-29, every version of
       `contract.schema.json` compared by shape): since 2026-12-15 it only
       gained, 66 additions and nothing taken away or changed, so a plugin
       built on an older one still fits. What moves together with plugins is
       the shared Rust crates, which each repository pins and takes when it
       wants.
     - Agreed: this repository with the everyday plugins; integrations;
       managers and downloaders; players and emulators (others' programs,
       with licences and images of their own). The store lists each one's
       registry.
     - The three repositories: **Done** (2026-12-30), private, each lifted
       from 365df0e2 and passing its own checks there on this machine
       (`check.sh rust web supply-chain`). Their first commit skips CI.
     - Open, the owner's: two settings before their CI can run
       ([In a repository of its own](developing/plugins/rust.md#in-a-repository-of-its-own)).
     - Agreed: the switch-over (59 plugins go, 19 stay, every default one
       among them). A deployed release keeps working: its index is its own,
       by digest. In this order:
       1. An index names others, each with its signer: **Done** (b50e73f4,
          [The store](../plugins/registry/docs/README.md)).
       2. A group's repository publishes its images and Wasm components
          signed. By
          `images.yml`, called at a commit, under names of its own (a
          package takes pushes from the repository that made it), which the
          chart's admission policy and installer then trust. **Done**, not
          yet run on GitHub
          ([In a repository of its own](developing/plugins/rust.md#in-a-repository-of-its-own)).
       3. A release's index takes in the groups' own of their newest
          release, each plugin by digest with its signer (`pin-digests.mjs`):
          **Done**; it does once `registry/index.yaml` names them (5).
       4. Each group is lifted again at that commit and has published.
       5. Then here: their folders, crates and tests go, `registry/index.yaml`
          names their registries, and what's generated from the folders
          follows. To settle with it: container plugins in `compose.yaml`
          (theirs come from their own repository), and the browser scenarios
          and `verify --media` that run on their plugins.
     - Before the first: `lift-plugin.mjs` takes a group with the crates only
       it uses; a pinned way to depend on the shared crates (160 publishes
       them); each repository's own CI, images and registry; conformance
       against the server's last release and its main, so either side's
       break shows: **Done** (5c82b674, 8a9516bd), proven on an export.
       ([In a repository of its own](developing/plugins/rust.md#in-a-repository-of-its-own)).
       A group's tests go with it (`tests` in `tools/lift-groups.json`);
       what stays names none of its plugins.
     - Open: a store's index and packages that need a login. Today the
       store and the server read both with none, so a private registry's
       index, signature check and components fail; pods pull with the
       chart's `image.pullSecrets` already. The smallest generic way:
       - An `indexes` entry gains two optional fields: `token`, a secret,
         sealed as any other; and `packages`, the one package registry's
         host it's also for. The index's own text never says where a token
         goes. Not for a `file://` index.
       - The store sends it as a bearer to the index's own origin only
         (redirects elsewhere without it), icons and screenshots included.
       - `HostInstallRequest` gains an optional `token`, set by the store
         when the artifact's host is `packages`. The server gives it, as
         Basic, to that registry's token realm (`oci::fetch_token`) alone,
         for the signature check and the component. It's kept sealed with
         the install's record, for a component fetched again, and is in no
         answer or log.
       - Default plugins, installed before the store runs: a deployment
         names their tokens in `PALANTARR_PLUGIN_INDEX_TOKENS`, from a
         Secret, in the order of `PALANTARR_PLUGIN_INDEXES`.
       - Tests: a registry and an index that answer 401 without it, an
         install and a restore through both, and no other host sent it.

262. **How palantarr is described** (owner, 2026-12-28; the wording is
     theirs).
     - Builds on: `web/index.html`, `tests/e2e/specs/landing.spec.mjs`, the
       README, and 261's swap test, which its last sentence needs.
     - "One home for all your media. Watch, read, listen and play, using the
       apps you already run or palantarr's own. Every part is a plugin you
       can swap."
     - **Done** (6ba2c0ac): the README, the landing page and the docs. Its
       last sentence is proven by 261's swap test.

263. **A library split by a field its plugin names** (owner, 2026-12-28).
     - Builds on: `crates/sdk/src/media.rs`, `web/lib/nav.js`,
       `crates/server/src/library_page.rs`, shelves (247).
     - Any plugin's media type can name one of its declared fields to be
       browsed by; the sidebar lists that field's values under the library,
       each opening it filtered. The core knows it as a field.
     - Each user can turn it off, for each library.
     - **Done** (ccdd90ef).
       ([Library](../plugins/library/docs/operating.md))

264. **Device folders on Android**, in a folder the user grants the app
     (from 255; mobile waits, so after the Order's).
     - Builds on: `docs/developing/palantarr/android-spike.md` (its section
       4 chose this), `crates/server/src/plugin_host/wasm/context.rs`,
       `crates/file-ops/src/steps.rs`, `desktop/src/embedded.rs`.
     - A granted folder has no path. The plugin host serves it to the plugin
       as a directory, by a WASI filesystem of its own (wasmtime-wasi's
       takes real files only), so the plugin and its rules stay as they are.
       About 2,000 lines, most of them that.
     - Not a private copy the app keeps in step with the folder: two
       comparisons in a row can store one save over another unasked. Not
       access to all files.
     - In order: that filesystem against a fake folder, with Device folders'
       own tests run through it; the app's side; Choose folder and Grant
       again on the page.
     - To settle: a rename over a taken name (no hard links there); a
       revoked grant read as "can't be read", never as empty; the speed with
       5,000 files. Android won't grant `Android/data`, `Download` or the
       storage's root.

265. **Every library plugin names what it's browsed by** (owner, 2026-12-28).
     - Builds on: `crates/sdk/src/media.rs`, `web/lib/nav.js`,
       `crates/conformance/src/lib.rs`, 263.
     - A check over every plugin's manifest fails one offering a library that
       names no field; where they name different ones, most win.
     - On by default; hidden for a user from the sidebar itself.
     - Changed (owner, 2026-12-29): the field named is one with a short,
       settled set of values, genre, platform or publisher, not author or
       artist.
     - **Done** (92fa0da5, 286361df).
       ([The contract](developing/plugins/contract.md))

266. **Requests: part of a title, and a page that keeps up** (found by 258's
     films and TV, 2026-12-29).
     - Builds on: `plugins/palantarr-requests/ui/request.js`,
       `plugins/palantarr-requests/src/ask.rs` (it takes `parts` already),
       `crates/sdk/src/events.rs`.
     - The Requests page asks for a whole title only: let someone pick its
       parts (a season, an episode, an issue), for any type that has them.
     - Its statuses are read once, as it opens: follow them while it's open.
     - **Done** (2026-12-29), both: `request.parts` lists what a plugin takes
       requests for in parts, TV offers it, and each choice is a request of
       its own ([Requests](../plugins/palantarr-requests/docs/README.md)); an
       open page follows its requests. Comics, Sonarr and the rest don't
       offer it yet.

267. **What the scenarios left** (found by 258's (c) and (d), 2026-12-29).
     - Builds on: `crates/server/src/media/breaker.rs`,
       `crates/manager/src/title.rs`,
       `plugins/kavita-integration/src/lib.rs`,
       `plugins/komga-integration/src/lib.rs`, `tests/e2e/scenario`.
     - **Done** (`2d88c1ab`):
       A plugin that's back is still said not to answer, for up to half a
       minute: a call past the wait is given the old failure while the retry
       runs behind it. Any answer of a plugin should have its other failures
       tried again.
     - **Done** (`c14bd0a2`):
       A title an outside manager files while the media server is down is
       never told to it: only palantarr's own managers say
       `media.available`. Assumed: said when a request becomes available,
       whoever filed it.
     - **Done** (`c3f5a036`):
       A search says it failed when the only indexer that didn't answer is
       one not set up.
     - **Done** (`29e0e83a`):
       A title held without catalogue ids shows in a search as not held.
       Asking for it finds the one held; the search should say so too.
     - **Done** (`f4b71a9b`):
       Kavita's titles have no rating: it's only in each series' own
       metadata. A failed metadata request is hidden, too.
     - **Done** (`1de1d5c5`):
       Komga lists its first 500 series, and doesn't say so.
     - **Done** (`1e9424c5`):
       A title read on two devices apart: the later place wins, and the
       other is dropped without a word.
     - **Done** (`a3348f02`):
       Discover's titles carry no rating, so an age limit can't go by it.
     - **Done** (`cf1b0c25`):
       Steps the scenarios share (`caughtUnderWay`, `fetched`,
       `endedSince`) are written twice.

268. **A session: a plugin's output shown here, input sent back** (owner,
     2026-12-29; after 259, and 260's programs on the user's own device).
     - Builds on: `crates/sdk/src/contributions.rs` (`Viewer`), 226, 227,
       `crates/server/src/downloads.rs` (its grants),
       `deploy/helm/palantarr-plugin`.
     - Decided: one library of everything, opened in palantarr where it can
       be. What's too much for a browser has a plugin as its backend. The
       core sees a provider of output and a receiver of input, never what
       runs behind it; the rest stays in the plugin.
     - Assumed, the owner to review: a third way a viewer opens, beside a
       component and a link. The core knows whose session it is, that the
       policies allow its item, that it's alive, and that it ended; how many
       run at once is the plugin's to say. One player, the shell's, for any
       plugin's session: picture, sound, keys, pointer, pads. Saves follow
       the user as files do now.
     - Assumed: compressed video over WebRTC, set up over the app's own
       HTTP, so no plugin brings a player or a protocol of its own.
     - To find out first: how it's reached through a login and from outside
       the home (UDP, a relay); a graphics card and input devices for a
       plugin's container, as chart values any plugin may set; whether an
       existing streaming server can be the first backend.
     - Not only games: old software and discs, documents and models only
       their own program opens, a tool for the files here. So a pointer,
       a keyboard, a clipboard, a window that resizes, and sharp text, not
       only motion. A session is of an item or of a tool the plugin names;
       a whole remote desktop isn't the aim.
     - First proof: a made-up plugin streaming a test picture and a page of
       text, echoing input, held by conformance, before any real backend.
     - Tried (2026-12-29), throwaway: Selkies in a container without
       privileges, in a sandboxed frame. An emulator with a homebrew game
       and a disc player with Java menus both ran headless with picture,
       sound, keys and a pad: 20 to 45 ms from key to picture on one machine,
       0.5 to 1.7 CPUs and up to 0.5 GB a session, the video encoded in
       software. Not tried: a demanding game, a real network, pad or phone,
       several at once, a login in front of it.
     - Changed by it: a WebSocket on the app's own port first; WebRTC, which
       held up far better on a poor network but needs a port or a relay,
       as an option.
     - The frame sends no login, so a session's stream has a short-lived
       grant in its path, as an asset's has; the server and the proxies pass
       WebSockets for those only. The player is palantarr's own.
     - A plugin ends its idle sessions: one goes on after its page has gone.
     - **Built** (2026-12-29, [Sessions](developing/plugins/sessions.md)):
       the contract, the server's grants and WebSocket pass-through, the
       proxies, the player, the chart's `runs` options and the made-up
       plugin (`plugins/demo-sessions`), held by conformance and browser
       specs. The clipboard and choices are 272's (g). Left: a session of a
       tool rather than an item, WebRTC as an option, saves.
     - **First backend** (2026-12-29,
       [VLC integration](../plugins/vlc-integration/docs/README.md)): a
       decrypted Blu-ray or DVD with its menus. 1080p in software: most of a
       processor and about 350 MB a disc, 33 ms from key to picture on one
       machine. A downloaded disc's folder is imported whole (1937a337). It goes
       on where it was left, with its sound, subtitles and chapters as
       choices, and a Blu-ray's image is read through the server where its
       library isn't mounted. Not done: a graphics card for the encoding; a
       DVD that isn't mounted here, which its libraries can't be fed.
     - **Second backend** (2026-12-30,
       [Dolphin integration](../plugins/dolphin-integration/docs/README.md)): a
       GameCube or Wii game, its saves and four saved moments each user's own.
       Tried in a browser with a free GameCube game (*Blockdude*): its picture,
       the keyboard, a gamepad, a moment saved and there the next time, two users
       at once. About 460 MB and a third of a core a game that asks little of
       it, drawn without a graphics card.
       - Not tried: a Wii game, for want of a free one; a game's own save to a
         memory card, but in tests; a demanding game's speed; the server
         fetching Dolphin itself (the browser tests' stack was given it).
       - Not done: a second Wii player; a Wii Remote held sideways; a graphics
         card.
       - Assumed, for the owner's review: Debian's package of Dolphin, not the
         project's own AppImage. Changing is one entry in its `src/package.rs`.
       - Open (owner undecided, 2026-12-30, left as it is): the image is about
         600 MB unpacked without Dolphin, nearly all of it libraries. Either
         they're fetched with Dolphin once approved, and what a game may do is
         checked then instead of in the build, or they're a base image shared
         with the VLC integration and later emulators.
     - Found: a plugin's framed screen can open a WebRTC connection to any
       address, which no frame policy stops
       ([security](administering/security.md)).
     - Test disc: the organisation's `big-buck-bunny-bluray`, whose release is
       replaced by each push, so a pin of its checksum moves with it.
     - The disc plugin's listing has screenshots of it in palantarr (owner,
       2026-12-29): the disc's menu, its popup menu over the film, the film.
     - **Done** (ab99ca3b), the public demo, which can't run a session: it shows a
       recording of one, said to be that, with what a real one needs. Any
       item's session can have one
       ([The demo](developing/palantarr/browser-tests.md#the-demo)); the
       test disc's is the first.

269. **Emby** (owner, 2026-12-29).
     - Builds on: `crates/emby-client`, `plugins/jellyfin-integration`,
       `tests/e2e/scenario`.
     - `emby-integration`, the third media server: what the other two do
       (library, playing here, watch state, rescans, age limits) and no
       more than Emby itself offers.
     - Done: `emby-integration`. The two servers' plugins are
       `crates/emby-client` (a2a69987), each saying only what its server does
       differently; Emby's answers are recorded from a real 4.10.3.0, and the
       live test runs both servers, converting included
       (`tests/integrations-live/tests/emby_and_jellyfin.rs`).
     - Not done: writing watch state back (new to both), whether a server has
       Premiere said in the Doctor, recommendations under an age limit.
     - Found out (Emby 4.10.3.0 in a container, no key, asked what
       `jellyfin-integration` asks; held against that plugin's code and
       recorded answers, not a Jellyfin run beside it):
       - Same: the `Authorization` header and API keys, a bad key's 401;
         the library listing and its filters, search, newest, counts,
         recommendations; pictures; a file by range; subtitles beside it;
         a series' episodes; the libraries' list; all three rescan calls;
         `OfficialRating`.
       - Differs, ids: whole numbers, not GUIDs. Any other in `Ids` is a
         500, or for a GUID the libraries themselves: only numbers are
         asked for.
       - Differs, watch state: a listing says `PlayCount` 0 and no
         `LastPlayedDate` unless `Fields` has `UserDataPlayCount` and
         `UserDataLastPlayedDate`.
       - Differs, converting: `SubtitleMethod=Drop` is a 400, so it's left
         out. A piece's address has only its number and session, not its
         start and length, and a piece is a 404 until its session's
         playlist was asked for.
       - Differs, rescans: a folder told of is scanned after a delay, 90 s
         unless set (`LibraryMonitorDelaySeconds`); a refresh of the
         library had the title in a second. An empty library's first title
         came by its folder too.
       - Differs, the link to a title: `#!/item?id=…&serverId=…`, the
         server's id from `System/Info`.
       - Watch state the other way: works on Emby (played, unplayed, with
         a date, a position, and a session reported as a signed-in user;
         one reported with the API key is taken and kept nowhere).
         `jellyfin-integration` only reads, so writing is new to both, by
         `progress.write`.
       - Age limits: a user's own limit holds in listings (`Ids` too) and
         search; unrated titles pass unless blocked too. By the API key,
         `Users/{user}/Items/{id}` and a title's file are answered
         whatever the limit: palantarr's policies are what hold there.
         Recommendations under a limit weren't tried.
     - Found out, the paid tier (Emby Premiere, by its
       [feature matrix](https://emby.media/support/articles/Premiere-Feature-Matrix.html)
       and the server's answers):
       - Not needed for anything above: all of it, converting included,
         answered without a key.
       - Kept for it: hardware conversion (`System/Info` says
         `HardwareAccelerationRequiresPremiere`) and HDR tone mapping, so
         converting is by processor; downloads and sync, live TV and DVR,
         intro skipping, webhooks; full playback in some of Emby's own
         apps, a minute without it.
       - Whether a server has it: `Plugins/SecurityInfo`, `IsMBSupporter`.
         `Registrations/{name}` answers unregistered for any name, so it
         proves no feature exists. The plugin says it where converting is
         set or slow, and in the Doctor, as a note.
     - Shared: a crate for the two (as `crates/arr-client` is for the
       *arrs; `crates/media-server` stays what Plex shares too), of the
       items' shapes, listing, search, recommendations, watch state,
       assets, converting and rescans, each server giving its name, id
       form, extra fields, piece address and link: about 800 of
       `jellyfin-integration`'s 1,030 lines without tests, moved.
     - Each plugin's own: manifest, settings, docs, dataset, those
       differences, and for Emby the Premiere note: about 250 lines.
     - Size: medium. The move first, Jellyfin's tests unchanged; then the
       plugin, its corpus, seed and scenario; writing watch state a step
       of its own.
     - Proof: conformance, and the Films and TV scenario against a real
       Emby in a container.

270. **The demo opens real media** (owner, 2026-12-29).
     - Builds on: `web/lib/api.js` (demo mode), `web/assets/demo`,
       `.github/scripts/demo-files.mjs`, `deploy/dev/media.json`.
     - Decided: the page's own demo, no server and no hosted instance. Each
       visit is its own, set up with open and public domain media; nothing is
       shared between visitors, or kept once the visit ends.
     - Play, Read and Listen open a real file in the real viewers: a few
       small ones per media type (a book, a comic, a film, an audiobook, a
       game), their licences shown.
     - **Done** (6d0459d2, 6030d419): seven titles, 10 MB, built with the site
       and never committed; which, and how:
       [The demo](developing/palantarr/browser-tests.md#the-demo).
     - What a visitor changes (a request, a follow, a place, a setting) shows
       for that visit only: today writes do nothing, and settings stay in the
       browser.
     - **Done** (6d0459d2): one stand-in for the server, `web/lib/demo.js`.
     - What needs a server says so.
     - **Done** (6d0459d2).
     - A short clip of a streamed session, which needs a server: its place is
       the sessions' route in `web/lib/demo.js`.
     - Tests: the demo's browser specs open one item of each media type.
     - **Done** (82cc5a33): `./palantarr.sh demo`.

271. **Your own data, kept by you** (owner, 2026-12-29). A user has no way
     to take what's theirs. Each user's own, under their own control: backing
     up the server is another matter, and no part of this (owner).
     - Builds on: `crates/store/migrations/0001_init.sql` (what is kept per
       user), `crates/server/src/followed` (a device's copy of it),
       `plugins/device-sync` (files, not records).
     - **What it's for** (owner): a friend plays a game on someone's server,
       the server and its owner are gone for good, and the friend still has
       their saves, and everything else of their account's: all of it goes,
       a save is one kind. A kind of data added later is in it by default,
       held by a test that fails for one that isn't. Nothing in it may need
       that server, or palantarr:
       - Files are as another program reads them, named by their title in
         plain folders (a game's own save, not a record of ours around it). What only
         palantarr keeps (places, history, tags, lists, settings) is JSON,
         and also in a common format where one exists.
       - A copy goes out soon after something changes, not only on a
         schedule.
       - Someone with something to lose and no copy of it is told so, once,
         where they'd see it, with the way to make one.
       - Tests: play, save, delete the server, then open the save from the
         copy in another emulator; and on a new server, the whole account
         is as it was.
     - First, **Download my data** in Your settings: one archive of a user's
       own settings, places, history, lists, tags, requests and files (saves,
       notes), as JSON and the files as they are, its format documented.
       Never a secret or a linked account. **Bring it back** puts one onto
       this server or another, matching titles by their external ids, and
       says what it couldn't match.
     - A plugin's data is in it without the server knowing what it is.
     - **Done** (0c106298, 756413a8, be6c540f, 9264772e, 7be5215b), both of
       these: [Your data](operating/my-data.md), and
       [what a plugin says](developing/plugins/settings-and-storage.md#what-a-user-takes-with-them).
       **Done** (a6d66a0d): what goes by title is in tables too, and films and
       books as other programs import them
       ([Taking it to another program](operating/my-data.md#taking-it-to-another-program)).
       Left:
       - each table imported where it's meant for, by hand: the columns are by
         those programs' own pages;
       - a series as another program imports it: only how far into it is
         kept, not when each episode was seen;
       - a save from it opened in another emulator, by hand.
     - Then **a copy kept in the user's own storage**: in Your settings each
       user links their own account (everything goes, unless they leave
       something out), picks how often and how many
       to keep, sees when the last one was made or why it failed, runs one
       now, brings one back, and unlinks. Nobody else sees the link or
       chooses for them. A capability to store files at a destination, the
       account the user's.
     - Its first plugin is `rclone-integration` (owner, 2026-12-29), over
       rclone's own API: one plugin for every cloud drive, WebDAV, S3 and
       SFTP, a destination per user, encrypted by their password if they
       give one.
     - Linking is done in the app, never on the server's machine. Storage
       with an address and a password is a form. A cloud drive needs a
       sign-in: Google has one by code, for an app's own files only, and
       Dropbox shows a code to paste (read 2026-12-29); either takes
       registering palantarr with it once. Which of them rclone can be
       handed the result of is the first thing to try.
     - Media isn't in it: it's files, and theirs to copy.
     - **Done** (b3581758, e185a508, 4ef90a7b, ec9c5415): copies in a user's
       own storage ([Your data](operating/my-data.md#copies-in-your-own-storage)),
       and [rclone](../plugins/rclone-integration/docs/README.md) under them,
       proven over WebDAV, SFTP, S3 and SMB, encrypted ones too. **Done**
       (97e6025b, 5d1b2414): what's left out of a download or a copy. Left:
       - copies that send only what changed: each is whole;
       - Dropbox and Google Drive tried with a real account, and signed in
         to without a token pasted, which takes registering palantarr with
         them.


272. **The contract, reviewed before the plugins move out** (owner,
     2026-12-29: what it gained, and the gaps to get ahead of; before 261's
     first move).
     - Builds on: `docs/developing/plugins/contract.schema.json`,
       `crates/sdk/src/problems.rs`, `crates/sdk/src/registration.rs`,
       `crates/server/src/registry.rs`, `crates/server/src/accounts.rs`,
       `crates/server/src/downloads.rs` (an asset's grants).
     - What it gained since 2026-12-14, by what it's for: device plugins and
       offline (228, 230, 238, 248), programs as files or Android apps
       (226), sessions (268), what a file is (259), browsing by a field
       (263), whose account a plugin's is, asking for parts (266). Nothing a plugin
       had was taken away.
     - **Before the split**, while both sides still change in one commit:
       - (a) Nothing holds it to additions only: the page says so, no check
         does. CI compares the schema with the last one: a field, type or
         value gone, or newly required, fails. **Done** (433e2d73).
         ([Manifest rules](developing/plugins/contract.md#manifest-rules))
       - (b) Neither side knows what the other has. Both say `v1`, so an
         older server drops a field it doesn't know, in silence. For
         `personal` that shows one user's data to everyone; a `session`
         viewer is just missing. A plugin names what it can't do without,
         as the SDK reads it from its manifest; a server that lacks one
         refuses it, saying which, and the store says so before installing.
         The server's answer to a registration says what it has. **Done**
         (e39764e6; it holds what a manifest declares, not what a plugin
         answers). ([Of different ages](developing/plugins/contract.md#of-different-ages))
       - (c) `for_devices`, `offered_to_devices` and `needs_shared_folders`
         are three switches for one choice, and can contradict: one field.
         **Done** (a245c4d9): `on_devices`.
         ([Plugins for devices](developing/plugins/contract.md#plugins-for-devices))
       - (d) `Program` is a thing to run, or a set of files that isn't one:
         the files are declared on their own. **Done** (e207f6ba): `file_sets`.
         ([File sets](developing/plugins/plugin-api-and-policies.md#file-sets))
       - (e) A plugin's stored data has no version: a newer plugin's data
         read by an older one, or a move to a replacement (261), is up to
         each plugin. **Done** (a6e0bfdd, 884f6a21; the move, 8863daac).
         ([The data's version](developing/plugins/settings-and-storage.md#the-datas-version))
     - **For the plugins planned next**:
       - (f) A plugin can't read another's file. A session's plugin finds it
         by the path its owner names, on a volume both mount: nothing held by
         a media server elsewhere can be streamed. It reads an item's assets
         through the server, for the user it acts for, with a need an admin
         approves (268, 260).
         - **Done** (f510c748, the demo's use of it 2516df91): a need of
           `assets`, the item's policies asked as for a download, in parts;
           `FileAddress` gives a program a loopback address
           ([Reading an item's files](developing/plugins/plugin-api-and-policies.md)).
       - (g) A session can't say where someone got to, or offer choices (a
         disc's sound and subtitles, an emulator's save and load), and takes
         no text or clipboard: a place is kept for a component only (268).
         - **Done** (2516df91): `place`, `choices`, and `takes` with text,
           paste and copy ([Sessions](developing/plugins/sessions.md)). The
           [disc player](../plugins/vlc-integration/docs/README.md) uses
           `place` and `choices`. Left: the browser specs of the deployed
           stack, not run.
       - (h) A plugin has one upstream account, an admin's, so one user's
         places and suggestions. Each user's own link, its secret sealed for
         them alone, is what 271's own storage needs, and a media server
         with several people on it.
     - **Later, additions whenever they're wanted**:
       - (i) `library` is one answer of everything, 64 MiB at most, sent
         whole when one title changes: pages, and what changed since.
       - (j) A job answers when it's done, with no progress on the way
         (principle 12).
       - (k) Nobody can remove a user, so a plugin is never told to forget
         one.
       - (l) A plugin's labels are in one language.
     - Assumed, the owner to review: (b) by names, not a number, as a
       capability is; (c) and (d) changed outright, nothing being released.

273. **Media on several disks, other machines and cloud storage** (owner,
     2026-12-29; not to start yet).
     - Builds on: `crates/manager/src/config.rs`,
       `crates/file-ops`, `plugins/palantarr-http-download`,
       `docs/administering/storage.md`, 271.
     - **What it's for** (owner): a games folder, its ROMs and saves both, is on
       another machine and managed from here, where it is. Also several
       local disks, S3, cloud drives. Managing files in place, no second
       copy: `device-sync` (236) copies, and is another matter.
     - Found (review, read and not run): a native manager has one
       `libraryRoot`, one `downloadsRoot` and one `recycleDir`, so two folders
       of one media type take a second copy of the plugin; links in a library
       aren't followed. A share the system mounts may work already: not
       tried. Across filesystems an import copies, and in-process a copy
       that outlasts its call's deadline fails; `check_storage` fails there.
     - Proposed, the owner to agree, in this order:
       - (a) A mounted share as a library, tried and documented. The share
         being away marks nothing missing; slow reads fail no scan; a dropped
         write leaves no half file; a save in use there isn't written over.
         - **Done** (5657902a, 1937a337, f16fa5d5,
           [Storage](administering/storage.md)): tried on an SMB share with
           Games and EmulatorJS. A library of 1,200 games is scanned in a
           minute by names and headers, whole files left unread; one plays in
           the browser. A save another program left is there when its game
           opens, saves go both ways, and one changed on both sides is kept
           twice. The share going away marks nothing missing.
         - **Done** (76b0d515, f9f914ad): writing there. The suites of the
           file crate, the managers and EmulatorJS pass on a share, but for
           what needs a symlink or a folder's permissions, given the mount
           options in [Storage](administering/storage.md). A file being
           replaced could be lost when the share refused the rename: it's
           put back. A server that goes away half way through a write leaves
           the old file, no half one once it's back, and the import says why.
       - (b) Several folders a manager, on any disk, a setting saying which
         takes new files. Each has its own recycle folder and Doctor check;
         an import links where the folder shares the download's disk.
       - (c) S3, WebDAV and cloud drives through 271's `rclone-integration`,
         not a plugin each. It speaks SMB and SFTP too (owner), so a share
         nobody mounted is set up there as well, by its address and login:
         no share support of our own. To settle first: a mount the deployment makes
         (managers unchanged, but a container needs more privileges and the
         mount is shared between containers), or a storage capability read
         through (no mount, but managers stop assuming a path; near 272's
         (f)). Identifying and hashing read as little as they can there: a
         whole file costs time and money.
       - (d) A debrid service (Real-Debrid and those like it) is mostly used
         as storage (owner): a title is added to the account and played from
         there, never downloaded. So a plugin of its own that is both: a
         download client, and (c)'s kind of storage, each title kept there or
         brought here as the user sets. The setups people have do it by a
         WebDAV server over the account, a mount, and a library of links into
         it: with (a), one of those works as a library once a manager follows
         links that lead into a folder an admin named.
         - What's there can go without notice: a title that did is said to be
           gone, and asked for again or not as the user sets, never dropped.
           A scan reads little, and calls are held to the service's limits.
         - To find out first: its API and what it allows, from its own
           documentation; how long a link lasts while something plays.
274. **The repository shows what it does, before it's public** (owner,
     2026-12-29: plugins have screenshots, use cases are showcased).
     - Builds on: `registry/index.yaml`, `tests/e2e/screenshots`,
       `tests/e2e/scenario.sh`, `docs/operating/use-cases.md`,
       `web/index.html`, 258's scenarios.
     - (a) The listings' pictures.
       - **Done** (d23e3d31, 789ca3dc, 10d9d95e, 65a6d925): every plugin
         listed when it was done has one, taken from the demo, the
         four scenarios and a stack of plugins without their upstream, by
         script, with open, public-domain and made-up titles.
       - **Done** (3efd930a, ba52fd5d,
         [Browser tests](developing/palantarr/browser-tests.md)): the
         scenarios' `--pictures`, and `./palantarr.sh listings`.
       - **Done** (60fd6794, 30d42862,
         [Browser tests](developing/palantarr/browser-tests.md#screenshots)):
         a plugin with an upstream is pictured doing its work, run against
         answers its tests recorded or made-up ones, by a capture in its own
         folder; a check says which view, library or Home widget has no
         picture, over a baseline that only shrinks.
       - **Done** (3d5cee2e, 17ca570e,
         [Browser tests](developing/palantarr/browser-tests.md#screenshots)):
         a picture is refused while the Doctor minds anything, and all were
         taken again so, with Kavita, Seerr, TMDB, IGDB and the assistant.
       - Open: that baseline (`.github/listing-pictures.json`). A
         downloader's widget needs a download under way, the videos' library
         needs files, and YouTube's feed address isn't a setting.
     - (b) **Done** (de74f429, [What it's for](operating/use-cases.md)): five
       uses in the README, the site and the docs, each with what isn't there
       and what checks it.
     - (c) **Done** (e14aa58e, 33177918): `CONTRIBUTING.md`, `SECURITY.md`,
       the issue forms, a first run from a clone, pdf.js's licence.
     - **Done** (d8abe589): EventCalendar's licence is beside it, as every
       other vendored library's is.
     - Open, before it's public:
       - `SECURITY.md` sends people to GitHub's private reporting, which is
         turned on once the repository is public.
       - No code of conduct and no pull request template: the owner's call.
     - Found, not looked into:
       - **Done** (1743f558, [Checks](developing/plugins/rust.md#other-languages)):
         Videos' widget filled `home.widgets`, which the shell hasn't got, so
         Home never offered it. Conformance fails a fill for a slot that
         isn't there.
       - **Done** (461ab23a,
         [UI and contributions](developing/plugins/ui-and-contributions.md)):
         a title a manager and a media server both have showed none of the
         manager's actions when the server's copy came first. Each plugin's
         fills are told of its own copy; the films and TV scenario checks it
         (9c0a77c5).
       - **Done** (20b69b1e, 69791649,
         [Browser tests](developing/palantarr/browser-tests.md#the-demo)): a
         title's buttons were cut in half where its plugin's frame hadn't its
         content's height, as in a hidden page. The demo's screens are walked
         at three sizes for anything to press that's cut off. A real
         stack's screens and every installed plugin's settings are too, by
         `verify`, and Pages publishes only a demo that passes (3ba1b2b1).
       - **Done** (23cbb56b, 5e0f18fe, 02656351,
         [UI and contributions](developing/plugins/ui-and-contributions.md)):
         a title's request, follow, saved place and copy kept offline were
         matched by the shown copy's plugin and id, so were gone when another
         plugin's copy came first. They're matched by any copy or shared
         external id, and a plugin's screen has `sameTitle` for its own.
     - Assumed, the owner to review: contributions are under both licences;
       anyone may open an issue; open films' own artwork is shown with
       credit.

275. **A real games library, scanned right** (owner, 2026-12-29): about 1,200
     games on a share, some of them kept wrong.
     - Builds on: `plugins/palantarr-games/src/scan.rs`,
       `crates/titles/src/sheet.rs`, `crates/manager/src/files.rs`,
       `plugins/emulatorjs-integration/ui/rom.js`, 249, 273.
     - **Done** (71857ce0): a folder that stops answering is one of the scan's
       failures, and stops neither the scan nor the server; a scan's message
       has counts and a few examples.
     - **Done** (93260511): the Jobs page lists all a job's last run counted.
     - **Done** (b7b20ac2, 19c8924d,
       [A game's files](../plugins/palantarr-games/docs/README.md#a-games-files)):
       a disc's sheet and data, its other discs, updates, add-ons and copies
       are one game's files, scanned, imported, replaced and removed as one.
       The copy kept is the one the quality profile scores highest.
     - **Done** (ab488b43,
       [EmulatorJS](../plugins/emulatorjs-integration/docs/operating.md)): a
       sheet opens with the files it names, and several discs as a playlist,
       or one chosen.
     - Left:
       - [ ] A disc of several files, and a game of several discs, played in
         EmulatorJS with its real cores: tried with a stand-in for it only.
       - [x] An update or add-on waiting in the watched downloads folder goes
         beside the game that's here (0469dbc8,
         [A game's files](../plugins/palantarr-games/docs/README.md#a-games-files)).
       - [x] Another copy is chosen from the title's page, for any manager that
         lists copies (011f2a2e,
         [Opening another copy](../plugins/palantarr-games/docs/operating.md#opening-another-copy)).
       - [x] An offline copy, and so [Device folders](../plugins/device-sync/docs/operating.md),
         leaves out the kinds of file the user sets, other copies by default
         (7b64a64f, [Desktop app](administering/desktop.md#desktop-app)).

276. **A large library within the server's memory** (2026-12-29): with 3,789
     games the server ran out of its 256Mi, a manager and a policy of their
     64Mi.
     - Builds on: `crates/server/src/media/cache.rs`,
       `crates/server/src/library_page.rs`, `crates/server/src/policy.rs`,
       `crates/server/tests/library_at_scale.rs`,
       `crates/manager/src/title.rs`.
     - **Done** (a80d94e1, 5d999938,
       [Memory for a large library](administering/configuration.md#memory-for-a-large-library)):
       a title is kept once whoever asks, within `PALANTARR_LIBRARY_CACHE_MB`;
       past it the library used least lately is read again. A policy is asked
       about 1,000 items a call. With 20,000 made-up titles and eight users
       (`crates/server/tests/library_memory.rs`, bytes counted): 620.7 MiB kept
       before, 34.6 after; 754 at most before, 58.7 after; a policy's longest
       call 6.63 MiB before, 0.33 after.
     - **Done** (48aec07f, 3cfd924c,
       [The contract](developing/plugins/contract.md)): an offer may say its
       answers are `everyones`, and the managers' libraries do. A manager
       reads its store in one pass: each 100 titles sorted all of them again,
       which took Games 6.2 s with 20,000 titles.
     - **Done** (a5530be9, [The contract](developing/plugins/contract.md)): the
       integrations whose library is read only with their settings, or kept
       for the server, say `everyones`. Those whose upstream account is one
       user's (progress, read counts, what it suggests) don't. Conformance
       asks a library said to be `everyones` as two users.
     - **Done** (6fd402de): limits of 512Mi for the server and 256Mi for a
       manager.
     - Left:
       - [x] Measured on the release images, 20,000 titles: the server 112 MiB
         at most (1,333 before), Games 114 (221 before) and its first page
         0.59 s (6.2 before). The limits stand.
       - [x] **Done** (48b0565e): a user's first read waited for a policy's
         calls one after another, 20 for 20,000 titles. A policy has four at
         once, whoever they're for. Age restriction, 20,000 titles: a second
         user's first read 0.14 to 0.20 s (0.26 to 0.32 before), its memory
         with eight users at once 42 MiB at most of its 64 (58 before). A
         policy 40 ms away: 0.3 s (1.0 before), but eight users at once 2.3 s
         (1.2 before), as they share the four.
       - [ ] A scan of 20,000 files on disk isn't measured: the titles were
         seeded in the store.
       - [ ] A manager holds every title while it scans and answers (Games,
         before: 96 MiB scanning and 221 answering for 20,000): its library
         sent as it's read, and a scan that reads a page at a time.
       - [ ] A file's path and size are sent both in an item's fields and in
         its files.
     - Assumed: only a plugin's own `everyones` says its library is the same
       for all; numbers sort before text.

277. **A job cut off by a restart** (2026-12-29): a library scan of minutes
     was cut off as its plugin restarted, and showed as a failure, HTTP 502.
     - Builds on: `crates/server/src/jobs.rs`, `crates/store/src/jobs.rs`,
       `crates/server/src/registry.rs`, `crates/file-ops/src/transfer.rs`.
     - **Done** (be1530a0,
       [Scheduled jobs](administering/plugins.md#scheduled-jobs)): a
       run cut off by its plugin or the server going away says so, and the
       job runs again once the plugin is back, three times in a row at most.
       It isn't told as a failure while it's to run again. A lease lasts a
       minute and is renewed as its run goes on, so a server's that stopped is
       known a minute later.
     - **Done** (c1805466): a copy into a library cut off midway (a move to another disk,
       an import that can't be linked) left its half beside its place for
       good; the next to that place clears it.
     - Checked, and already so: a finished download whose import was cut off
       is imported by the next scan; a download goes on by its client's job;
       a copy to a user's own storage is tried again.
     - **Done** (b810b9ff,
       [The data's version](developing/plugins/settings-and-storage.md#the-datas-version)): a plugin
       that stops as it brings its stored data forward is asked again as soon
       as it's back, three times in a row at most, and the Doctor says what
       that waits for.

278. **A plugin within its memory, however many titles it's asked for**
     (2026-12-30): IGDB's plugin ran out of its 64Mi after six hours beside
     some 3,700 games, asked for 5,786 searches.
     - Builds on: `crates/sdk/src/catalogue_cache.rs`,
       `crates/sdk/src/ttl_cache.rs`, `crates/conformance/src/lib.rs`,
       `crates/corpus/src/lib.rs`, `crates/server/tests/library_memory.rs`.
     - **Done** (3da572a7,
       [The plugin API](developing/plugins/plugin-api-and-policies.md)): the
       SDK's catalogue cache held every title in memory for good, though the
       store had it too. It holds 4 MiB, those asked for last, as JSON; the
       store answers for the rest. A `TtlCache` takes how many it keeps. Sixteen
       images are in hand at once, each being held whole; the rest wait.
     - **Done** (d64d13ad): the contract's tests ask every plugin for hundreds
       of titles new to it and count the bytes it keeps, against an upstream
       that answers any request as the recording nearest to it. Before, for 600
       titles: IGDB 21 MiB, MangaDex 13, TMDB 104. After, for 450: 2.3, 1.9 and
       3.9. The rest keep next to nothing, before and after.
     - **Done** (2a2ccfc4,
       [A collection with a bound](developing/plugins/settings-and-storage.md#a-collection-with-a-bound)):
       a manifest says how much a collection it can fill again may take, and
       the server lets go what was used longest ago. The catalogues' `cache`
       has 64 MiB. A title a search only found isn't stored until it's asked
       for itself. Users' data and the managers' own titles have no such bound.
     - **Done** (4d89a6f2): an image, and what a plugin asks for while it
       answers one, is read to 16 MiB and refused past it.
     - **Done** (da94c197): a node that's gone from a cluster leaves no history
       with its plugin. The open directories' listings had a bound already: 500
       entries for each source set, for an hour.
     - **Done** (9e071300): LibriVox's and Comicarr's answers are recorded, and
       what a plugin lists of a title's files is asked for too. The
       contract's tests ask for 1,500 titles, and the integrations' takes half a
       minute where 600 took two: 600 let LibriVox's plugin through with no
       bound at all (5 MiB), and 1,500 don't (12). It asked Google with a
       made-up key: YouTube's addresses are settings now, as others' are.
     - Left:
       - [ ] What Comicarr's plugin keeps of its searches isn't counted:
         they need a ComicVine key, and with none they find nothing.
       - [ ] What YouTube's plugin keeps of its channels isn't counted: its
         feeds name people, so none is recorded, and the test follows none.
       - [ ] The Doctor can't say a plugin was ended for its memory: it's
         stopped without a word, starts again with nothing of it, and only
         what runs it (Kubernetes, Docker) knows. The contract would need a
         runner to say it.

279. **A plugin that's off says so, however it was installed**
     (2026-12-30): one deployed by itself with only a viewer registered, was
     off, and nothing said it or turned it on.
     - Builds on: `crates/server/src/providers.rs`,
       `crates/server/src/broker.rs`, `crates/server/src/doctor.rs`,
       `web/lib/plugin-details.js`, `plugins/registry/src/listings.rs`.
     - **Done** (ad59d535,
       [Plugin token](administering/plugins.md#plugin-token)): a plugin that
       offers no service has a switch of its own, kept as the services' are;
       **Plugins**, its details and the Doctor say one is off, why, and where
       it's turned on. A test holds each thing a manifest may add to being
       shown, or said to be off with a way to turn it on.
       **Done** (405923d7): that test covers plugins hosted as WebAssembly and
       those of a server a device follows. The device says which are off there
       and who can turn them on, without the Doctor's warning, and isn't handed
       one that's off.

280. **A held file that can't be whole is said** (owner, 2026-12-30): two in
     five of a library's disc images were never finished, which each launch
     said of its own and nothing said of them all.
     - Builds on: `crates/probe/src/archive.rs`,
       `crates/manager/src/file_tags.rs`, `crates/manager/src/jobs.rs`,
       `plugins/emulatorjs-integration/ui/disc.js`.
     - **Done** (a161cd9e, b453917a, bceff33c,
       [Storage](administering/storage.md#a-file-that-cant-be-whole)): the
       native managers' scans read each new or changed file's start and end
       once, and mark it unfinished, cut short or without its index where that's
       certain. Its title has a **Broken file** field, the library a filter, the
       scan's line a count and the Doctor a check. Nothing is moved, deleted or
       fetched for it.
     - Left:
       - [ ] A title an outside manager holds isn't looked at: its plugin has
         the tool's word for its files, not the files.

281. **A cover is shown in its own shape** (owner, 2026-12-30): every cover was
     cropped to 2:3, which took a third off a square one (a handheld game's
     box, an album, an audiobook) and more off a wide one.
     - Builds on: `web/lib/el.js`, `web/linear.css`,
       `plugins/library/ui/items.js`, `plugins/library/ui/shelves.js`.
     - **Done** (1824e607,
       [The host API](developing/plugins/ui-and-contributions.md)): by the
       picture itself, as it loads, with no setting and nothing declared. Its
       place stays 2:3, so nothing moves; one within a tenth of that fills it.
       `picture()` does it with `cover`, wherever a cover is drawn.
     - Later, if the space above square covers bothers anyone: rows as tall as
       their tallest picture. That moves the page as pictures load, unless their
       sizes are known before.
282. **A title nobody made a cover for shows a frame of itself** (owner,
     2026-12-31): a test disc, or a home video, has none beside it and no
     catalogue has it.
     - Builds on: `crates/server/src/artwork.rs`, `crates/manager/src/art.rs`,
       `plugins/vlc-integration/player`.
     - A disc's own picture first, where it carries one; then a frame. The
       plugin that can play a type takes the frame, asked through the artwork
       capability, and the manager keeps it beside the file as its sidecar.
     - The resolver asks only for items with external ids now: these have none.
     - **Done** (82e08a42,
       [Beside the media](administering/storage.md#beside-the-media),
       [Artwork](developing/plugins/contract.md#artwork)): a scan asks the
       `artwork` providers for each title without a cover, naming the title;
       the VLC integration takes one from its file, and any other provider's
       goes first. Pages still ask by external ids alone.
     - A frame gives way to a poster: once the title's match is corrected, or
       another catalogue is there. A picture someone put there or changed
       stays.
283. **A plugin installed from the store on Kubernetes gets the folders and
     memory it asks for**: the installer makes every pod alike, so one that
     runs programs can't write. The main chart's own are given them since
     1ccb7448.
     - Builds on: `deploy/helm/palantarr/files/plugin-pods.yaml`,
       `deploy/helm/palantarr/templates/_helpers.tpl` (`palantarr.installerPod`).
     - **Done** (a2cceeb3,
       [Kubernetes](administering/kubernetes.md#opt-in-one-click-kubernetes-pod-installer)):
       the chart gives the installer each such plugin's pod, by id, and the
       admission policy admits that or the plain one; `plugins.pods` adds or
       changes one. The store refuses a plugin whose values file asks for more
       than the chart gives it, saying what to set. A server's
       [default plugin](administering/plugins.md#default-plugins) that asks for
       more isn't refused: it gets the plain pod.
     - The installer's pods have no `plugins.media` or `plugins.env`: 285.

284. **Large media from an address of its own** (owner, 2026-12-31): a proxy
     in front may not carry video, or not much of it, and who only reads
     shouldn't need another way in.
     - Builds on: `crates/server/src/downloads.rs` (asset grants),
       `crates/server/src/sessions.rs`, `web/nginx.conf.template`,
       `deploy/helm/palantarr/templates/ingress.yaml`.
     - Every deployment differs (owner, 2026-12-31): on the internet as it is,
       a tunnel with a port open beside it, a home network alone, some media
       through the tunnel and some not. So it's an admin's to set, by the
       environment or in Settings, and with nothing set all goes by the app's
       address, as now:
       - the media address;
       - from what size a file goes by it, 0 being every file;
       - for each media type: by size, always the app's address, or always
         the media address;
       - with the media address out of reach: say so in the player (as it
         comes), or use the app's address.
     - It serves grants alone, which need no login; every other path there
       is refused. What has no size, converted as it plays or a session's
       stream, counts as large.
     - The page's policies allow that address and no other.
     - The apps use it too, copies kept offline included.
     - Decided (owner, 2026-12-31): an open port is fine to begin with. The
       guide says the other ways too (a private network, a relay on a rented
       server) and what each shows of the home network; that can wait.
     - Decided (owner, 2027-01-01): no public authority is needed. The apps are
       told its certificate's SHA-256 and trust that one there; a browser goes
       by what its device trusts.
     - **Done** (720204f9, 613d59cb, 7ee50d45,
       [Kubernetes](administering/kubernetes.md#large-media-by-an-address-of-its-own)),
       its proof `./palantarr.sh media-address` (7834afb5).
     - Left:
       - [ ] The guide's other ways in, and what each shows of the home
         network.
       - [ ] Proof in a cluster, by its Ingress, and of a session's stream.
       - [ ] The app's own window on a server, keeping no copy, goes by what
         its device trusts, as a browser does.

285. **A plugin installed from the store on Kubernetes reads the library**
     (from 283): the chart's own are given `plugins.media` and `plugins.env`,
     the installer's pods aren't, so a player installed there finds no file
     on the shared volume.
     - Builds on: `deploy/helm/palantarr/templates/_helpers.tpl`
       (`palantarr.installerPods`, `palantarr.pluginPodArgs`),
       `.github/scripts/check-chart-installer.mjs`.
     - Which plugins, and read only or not, stays the deployment's to say,
       as for the chart's own; the admission policy holds a pod to it.
     - **Done** (467307ff, [Kubernetes](administering/kubernetes.md#opt-in-one-click-kubernetes-pod-installer)),
       but for its proof.
     - Proof: one installed from the store in a cluster, its file played.

286. **A title's extras are known as its extras** (from 183): a trailer, a
     featurette or a sample in a film's folder became a film, waited in the
     Inbox, or took the film's place as its file.
     - Builds on: `crates/titles/src/lib.rs`, `crates/manager/src/files.rs`,
       `crates/manager/src/assets.rs`, `plugins/palantarr-movies/src/scan.rs`,
       `plugins/palantarr-tv/src/scan.rs`, `plugins/palantarr-videos/src/lib.rs`.
     - **Done** (d007bc1c, [Extras](../plugins/palantarr-movies/docs/README.md#extras)):
       by the folder or suffix they're named with, where their title is there;
       a corpus holds the names that are titles. The managers' scans list them
       with the title's files, by kind, and the player plays one when it's
       picked. What a scan made of one before goes, unless a person had a hand
       in it. A download's take no title's place, and TV keeps the download for
       them. One a scan left in the Inbox goes at the next, unless a person
       acted on it.
     - Left:
       - [ ] An import leaves a download's extras behind.

287. **An app told to trust a server's certificate** (owner, 2027-01-01): a
     server at home may be signed by an authority of its owner's own, which
     the device may not trust, and a handheld may have no way to be told.
     - Builds on: `desktop/src/probe.rs`, `desktop/src/device.rs`,
       `desktop/src/sign_in.rs`, `crates/server/src/certificates.rs`,
       `crates/server/src/follow.rs`, `web/lib/setup-find.js`.
     - A server may show its own certificate alone, so its authority can't be
       learnt from the connection: the user gives it.
     - In every app, for each server, under Advanced where its address is
       given and where its certificate is refused, off by default: give its
       authority's certificate; trust exactly the one shown, asked again when
       it changes; or check nothing. Each says what it means first, and the
       server is marked while the last is on. What the device trusts is taken
       first, so one address may show one certificate at home and another away.
     - One rule (`crates/server/src/certificates.rs`) for the app's calls and
       its window, which asks it through each system's web view
       (`desktop/src/window_trust.rs`, `desktop/android/src/certificates.rs`).
     - **Done** (a39dca5a, a54e34ff,
       [The app](administering/desktop.md#a-server-with-its-own-certificate)),
       tried on Windows, Linux and Android.
     - **Done** (1b4c2b05): what a page reads from a media address is asked about on
       Linux too, in the window, tried in the AppImage; the page tries such an
       address once more where it's refused at first.
     - **Done** (ca830817): on Android the app's own bar marks a server that isn't
       checked over every page, its sign-in page too.
     - Left: on macOS it's compiled and not tried. On Android 7 the window
       can't ask. On Linux what the window took is let through until the app
       is closed.

288. **The least to set** (owner, 2027-01-01): the chart's values and the
     Compose `.env` ask only for what palantarr can't know; the rest has a
     default that's right for nearly everyone, and can be set over.
     - Builds on: `deploy/helm/palantarr/values.yaml`,
       `deploy/helm/palantarr/templates/media-route.yaml`, `.env.example`,
       `.github/scripts/plugin-files.mjs`, `.github/scripts/check-chart-media.sh`.
     - Large media: its name and port are enough. Its certificate's SHA-256
       isn't asked for, nor kept up by hand as it's renewed, and behind
       Traefik its route is on TLS without being told.
     - `.env.example` has every setting there is, commented out where it
       isn't needed (owner, 2027-01-02).
     - The guides begin with the smallest file that works, for each way in.
     - Proof: a check installs from those smallest files as the guides have
       them.
     - **Done** (`a3d5a64d`, `a186495c`, `0b2a62fe`, `8bdfd380`,
       [Kubernetes](administering/kubernetes.md)): the proof is
       `.github/scripts/check-chart-least.sh`.

289. **What the server is doing, in the app** (owner, 2027-01-02): nothing in
     the app showed what the server did or what went wrong; only its
     container's log said.
     - Builds on: `crates/sdk/src/telemetry.rs`, `crates/sdk/src/log.rs`,
       `crates/sdk/src/registration.rs`, `crates/server/src/events.rs`,
       `web/lib/doctor.js`.
     - Looked at: the Doctor's jobs say how each last ran, not what else
       happened; the activity plugin shows downloads; live events carry
       plugins' changes, each to the users who may hear of it.
     - **Done** (`15ae6e02`, `782444c6`, [The Log page](administering/monitoring.md#the-log-page)):
       a Log page over the last of the server's log, in its memory, and the
       warnings and errors plugins send as they register.
     - Left: a plugin's other lines stay in its container's log.

290. **The app behind a login that isn't palantarr's** (owner, 2027-01-02):
     on a cluster with its own login the app stopped at an error that trying
     again couldn't mend, and named a setting that does nothing there.
     - Builds on: `desktop/src/sign_in.rs`, `web/lib/setup.js`,
       `web/nginx.conf.template`, `deploy/helm/palantarr/templates/ingress.yaml`,
       `.github/scripts/check-chart-ingress.sh`.
     - **Done** (54e8f7b3, [The app](administering/desktop.md#desktop-app)):
       where only the server's own page signs people in, the app says so and
       goes on to it; what its admin can set is folded away.
     - **Done** (b7fc007d,
       [Behind the cluster's own login](administering/users-and-login.md#the-apps-sign-in-behind-the-clusters-own-login)):
       a login of the cluster's own that takes the app's tokens is named in
       `auth.external.appLogin`, and a provider that keeps one login for a
       user at a client can have as few as 16 clients.
     - Left: tried on a real cluster behind such a login.

## Other items

From code review and earlier notes; not numbered yet.

- **What one user may take of the server** (2026-12-30). **Done** (a2aa1092,
  [Configuration](administering/configuration.md#data-directory-data)): files
  begun, documents and tags count to a user's limit, and what's sent stops
  before the disk is full. **Done** (0dc2e6aa,
  [Bringing it back](operating/my-data.md#bringing-it-back)): an archive is
  read within a bound of memory, a test holding every file of its format to it.
  **Done** (9692de59): what a user has here is read a page at a time, and what's
  read of it together has a limit; the same test holds each route that reads it.
  Left: several users asking at once each take up to the bound.
- **The last security lows before the repository is public** (2026-12-30).
  **Done** (18e729f1, [Security](administering/security.md)): a grant's token is
  in neither the web pod's log nor the auth proxy's. **Done** (1f10cbef): what
  builds a release's apps, or the site, holds no right to write. **Done**
  (c5d407e0, [Android](developing/palantarr/android-spike.md)): a plugin's frame gets
  the lock screen, the wake lock and pop-out only while a viewer is open.
- **The local LGTM pod slows the whole stack once it's full** (2026-12-29).
  **Done** (ef0d872a): [Local Grafana](developing/palantarr/dev-loop.md#local-grafana-lgtm).
- **A fresh stack's games, comic and video were never held** (2026-12-15).
  **Done** (17218895, abe67c9c).
- **A granted asset answered 502 once** (2026-12-15): in one `verify`,
  `media-api-and-viewers.spec.mjs`'s "mints short-lived asset grant URLs"
  streaming a grant (`Range: bytes=0-15`); the rerun passed. Again on
  2026-12-30: a document in an open directory on archive.org, which
  its plugin couldn't fetch, once; what the host said was dropped. **Done** (37466230): a plugin asks a failing host
  again, up to three times, and names it. **Done** (dbcceb1a): the server says a
  plugin's own reason, to whoever asked and in its log, where it said only
  HTTP 502. **Done** (26815a1c): the spec takes titles whose files are on the
  stack's own disk; the open directories' files are opened by the live test
  `dev_media`.
- **Compose's sign-in redirect went to port 8080 whatever PALANTARR_PORT
  said** (2026-12-14). **Done** (815eb176).
- **Compose's login drifted from the chart's, and trusted any proxy**
  (2026-12-14). **Done** (3197d822).
- **The store kept requests waiting at each `up`** (2026-12-14). **Done**
  (13dc5265).
- **A plugin not set up read as one that didn't answer** (2026-12-14).
  **Done** (1d104671, 8e1e4c55).
- **A frontend changed while another was lost one of the changes**
  (2026-12-14). **Done** (494905cb).
- **A user's settings were saved only whole, so the last write won**
  (2026-12-14). **Done** (d25f6409).
- **A title the library holds, asked for by its name, was fetched again over
  its record** (2026-12-14). **Done** (6fd66603).
- **Services' tile icons blank since 221 SE6** (2026-12-14). **Done**
  (c155820d, b0932a60, 8fb11c9c).
- **Discover's covers blank since 221 SE6** (2026-12-14). **Done** (1fed5dc1,
  d74a1156, and 3a4108e3 for a cover from a plugin that offers no `artwork`).
- **A title the library holds by name is fetched again when requested by a
  catalogue id** (2026-12-14). **Done** (988c3a21).
- **Back from a public frontend, the sidebar stayed hidden once**
  (2026-12-14). **Done** (590d2ab3).
- **A grab finished at once is held only after the scan** (2026-12-14).
  **Done** (2dd8f6cb).
- **minikube runs near its memory during `verify`** (2026-12-14). **Done**
  (12c64ea1).
- **After every pod rolled at once, the server read one plugin's manifest at
  another's address** (2026-12-14). **Done** (b0d7d1a6).
- **A launched program isn't held to public addresses** (2026-12-14). **Done**
  (9e339ebd).
- **yt-dlp-integration's image has no JavaScript runtime** (2026-12-14):
  **Done** (fa43cf11), deno is in it. Left: a live YouTube download through
  the image, to be seen.
- **`up` rebuilds every image when one plugin changes** (2026-12-14). **Done**
  (2f62e438).
- **A series imported from another manager keeps its folder** (2026-12-14).
  **Done** (9bd09ec5).
- **The emulator's save states fit in 1 MiB, not 2** (2026-12-14). **Done**
  (07599bb1).
- **The keyboard walk's focus ring on the Requests frame** (2026-12-13).
  **Done** (b6036426).
- **A download finished before Videos kept its request isn't imported until
  the scan** (2026-12-13). **Done** (b007808f).
- **A slow upstream's assets never cached** (2026-12-13). **Done** (1df9ec3e,
  560b7fb0); in a component the read still ends with its call.
- **The seeded video's request times out unexplained** (2026-12-13). **Done**
  (8f3d281d).
- **OPDS search lost authors and overviews** (2026-12-13, 220's MO8). **Done**
  (eea776f1).
- **The player's two-track spec fails under verify's load** (2026-12-13).
  **Done** (faf85345, bab109c6).
- **163's behaviour changes, to review** (2026-12-06). **Done** (5eb01d54):
  reviewed. yt-dlp's search passed over a link typed `HTTPS://`, fixed; DATs
  are read for an import too now, library folder or not.
- **Oddities seen during 163** (2026-12-06): six plugin faults fixed, each
  from a failing test; desktop clippy stays out of CI (it needs webview
  libraries). **Done** (e9a02124, eb372bea, 54578252, 1858603a, dbd9acdb,
  31cc7e30, 0ee8886f).
- **Contract gaps the oddities found** (2026-12-07): `failures` on
  `Discovered`, an error per item on artwork. **Done** (a9b181e2, 654bb8fd,
  [reference](developing/plugins/reference.md)).
- **Found by 163's CRAP tests** (2026-12-06): Plex's blank keys, Seerr's
  empty success while down. **Done** (27432e45, f6936da0).
- **Copies left in the clone baseline** (2026-12-06). **Done** (bd4b5a78):
  the baseline is empty.
- **An in-memory store loses its tables** (2026-12-05). **Done** (c31635e0).
- **A registration waited ~14 s on the store** (2026-12-05). **Done**
  (b85b8703): it was an archive probed as audio.
- **Movies' end-to-end test waits on one Archive connection** (2026-12-05).
  **Done** (8791cf77).
- **A failed download's replacement was grabbed twice** (2026-12-05).
  **Done** (33375415, 8a20cfae).
- **HTTP download progress stayed at 0** (2026-12-05). **Done** (8a20cfae,
  [HTTP download](../plugins/palantarr-http-download/docs/README.md)).
- **An event's delivery waits on its handler** (2026-12-05). **Done**
  (20809a41, [The contract](developing/plugins/contract.md#besides-answering)).
- **Movies' end-to-end test downloads whatever the Archive holds**
  (2026-12-05). **Done** (f36e0cd2).
- **A hosted plugin's handler errors go nowhere** (2026-12-05). **Done**
  (ecd9954a, [Managing plugins](administering/plugins.md#in-process-and-standalone-plugins)).
- **Probing reads files unbuffered, on the async runtime** (2026-12-05).
  **Done** (935677f6, 3e52fed1, 66ad93fe, 6b7735c0,
  [Architecture](developing/palantarr/architecture.md#repository-layout)).
- **Movies' `a_release_blocklisted_by_hand_is_never_grabbed` failed once**
  (2026-12-05). **Done** (ccce988a): the hand-off claim was per process.
- **A request moved on while sent wasn't recorded** (2026-12-05). **Done**
  (e08c7b0f).
- **The LLM budget can still be passed by asks in flight together**
  (2026-12-05). **Done** (47fdebd2, [LLM](../plugins/llm/docs/README.md)).
- **A TV download that matches no kept series is skipped silently**
  (2026-12-05). **Done** (b9019194,
  [TV](../plugins/palantarr-tv/docs/operating.md)).
- **The post-commit deploy stalls on a schema edited in place**
  (2026-12-05). **Done** (5d714910,
  [The dev loop](developing/palantarr/dev-loop.md#local-kubernetes-minikube)).
- **The cluster ran out of memory under `verify`** (2026-12-02). **Done**
  (387495fa, [The dev loop](developing/palantarr/dev-loop.md)).
- **Every check left a port-forward running** (2026-12-01). **Done**
  (07ef2dd6).
- **A background deploy read the script being edited** (2026-11-28).
  **Done** (19d8491d; any script, f71f110e, d80eff23).
- **One `palantarr.sh` run at a time per profile** (2026-11-24). **Done**
  (c5923110, [The dev loop](developing/palantarr/dev-loop.md)).
- **The plugin store works on the local stack** (owner, 2026-11-24).
  **Done** (d6b10b8a, [Registry](../plugins/registry/docs/README.md)): the
  server's image carries the registry's index.
- **The local stack falls behind main**. **Done** (31f841da,
  [The dev loop](developing/palantarr/dev-loop.md)).
- **Live integration testing** of the *arr plugins. **Done** (2c98d394).
- **Doctor connectivity checks on integrations**. **Done** (acba41ed).
- **Caching for libraries and request status**. **Done** (acba41ed).
- **Per-plugin tokens and registration URL validation**. **Done** (cf8980d6,
  1e896804, 69bcb365).
- **Request options and hierarchical media**. **Done** (2c98d394; routing by
  59).
- **Turnkey multi-user Docker Compose**. **Done** (c1004aa7,
  [Docker Compose](administering/docker.md)).
- **Signing in with a media server's account**. **Done** (8e1b58e5,
  [Users and login](administering/users-and-login.md#signing-in-with-a-media-servers-account)).
- **Comicarr calendar concurrency**. **Done** (acba41ed).
- **Media player links and download queue visibility**. **Done** (2c98d394,
  925b364e).
- **Discovery beyond text search**. **Done** (925b364e, item 62).
- **Requests approval race and spurious 403s**. **Done** (acba41ed).
- **Deterministic built-in plugin readiness**. **Done** (acba41ed; built-in
  plugins went in f6c60295).
- **Lower deployment footprint**. **Done** (acba41ed, 2c98d394; items 16 and
  55).
- **Desktop app auth and CORS**. **Done** (5b964d32,
  [Desktop](administering/desktop.md)).
- **Plugin install source reporting & missing-only Forget**. **Done**
  (acba41ed).
- **CI syntax checks for plugin UI modules**. **Done** (acba41ed).
- **Demo-mode library paging duplication**. **Done** (e5259c77): one corpus
  holds both.
- **The user's picture from the login**. **Done** (4d3f45e1,
  [Users and login](administering/users-and-login.md#the-users-picture));
  Compose's login passes it too (3197d822).
- **A per-user icon for a media type**. **Done** (03ca1f82,
  [Using palantarr](operating/using.md)).
- **Library paging in the contract**: not as written, since merging,
  policies and counts need whole libraries. **Done** by 175 (8ba50520):
  conditional fetches, stale-while-revalidate and `cache_secs`.
- **Telemetry**. **Done** (d68ff805, item 52).
- **A CLI** over the same API. **Done** (d61146d2, 9dad76cf, 9a86d97d,
  [The command line](operating/cli.md)).
- **The local stack on another port**. **Done** (afa3415c,
  [Kubernetes](administering/kubernetes.md)).
- **Idempotent Helm / Argo CD hook Job for `plugin-token` & `cookie-secret`**.
  **Done** (2c98d394).
- **Ingresses beyond nginx** for the chart's login. **Done** (0d50b8db,
  9f9f2fbc, 6e8513be, [Kubernetes](administering/kubernetes.md)): Traefik and
  the Gateway API.
- **Update check** in the Doctor. **Done** (47e02e89,
  [Configuration](administering/configuration.md)).
- **Replacing a file can fail on Windows while something else holds it**
  (2026-12-02). **Done** (95093b76).
