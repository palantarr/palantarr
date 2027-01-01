# Public media API

Part of the [documentation](../../README.md). External scripts and apps read
what palantarr merges through a versioned, additive HTTP API under
`/api/media/v1`, keeping admin, user-management, and plugin-control endpoints
internal under `/api/v1`.

## Specification

The OpenAPI 3.1.0 document is generated directly from the Rust response types
in `crates/api` and `crates/sdk`:

- In the repository: [media-api.openapi.json](../../../crates/api/media-api.openapi.json)
- At runtime: `GET /api/media/v1/openapi.json` (`application/openapi+json`)

Regenerate after changing any response type:

```sh
PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test openapi
```

## Endpoints

Every endpoint below enforces the caller's permissions, active `policy` plugins
(fail-closed), and any per-group custom frontend lock-in identically to the web
app:

| Endpoint | Purpose |
| --- | --- |
| `GET /api/media/v1/openapi.json` | OpenAPI 3.1.0 specification |
| `GET /api/media/v1/media-types` | Declared media types and merged field definitions |
| `GET /api/media/v1/library/summary` | Per-media-type item counts |
| `GET /api/media/v1/library/page` | Paginated, filtered, sorted, grouped library (`?q=` matches the title, subtitle, aliases, overview and `text` or `tags` fields; `?shelf=` what the user is partway through, has finished, or what came in lately: `in_progress`, `finished`, `added`) |
| `GET /api/media/v1/search` | Merged search (`?q=...&media_types=...`) |
| `GET /api/media/v1/calendar` | Merged calendar (`?start=YYYY-MM-DD&end=YYYY-MM-DD&media_types=...`) |
| `GET /api/media/v1/downloads/{plugin}/{media_type}/{item_id}/assets` | Downloadable assets for an item (this and the two below require `download_media`) |
| `GET /api/media/v1/downloads/{plugin}/{media_type}/{item_id}/file/{asset_id}` | Range-resumable single-file download; where the server has [an address of its own for large media](../../administering/configuration.md#large-medias-address), a `307` to it |
| `GET /api/media/v1/downloads/{plugin}/{media_type}/{item_id}/bundle` | Streaming `.zip` bundle (`?roles=...`); a `307`, as a file's |
| `GET /api/media/v1/progress/{plugin}/{media_type}/{item_id}` | The user's playback and reading progress for an item, merged with the plugins' on their account |
| `PUT /api/media/v1/progress/{plugin}/{media_type}/{item_id}` | Saves the user's progress, and to every plugin that keeps it on their account |
| `GET /api/media/v1/events` | Server-Sent Events stream of policy-filtered `PluginEvent` updates |

The [CLI](../../operating/cli.md)'s `search`, `library` and `calendar` read
through it.

Admin and operational routes (`/users`, `/plugins`, `/host`, `/broker`,
`/doctor`, `/settings`, `/frontends`, `/branding`, `/jobs`, `/providers`) are
not mounted under `/api/media/v1`.

## Authenticating scripts and apps

palantarr does not issue API keys or passwords of its own. Behind a login,
scripts and apps present an OIDC ID/JWT bearer token validated by your
deployment's login proxy (`Authorization: Bearer <token>`), which forwards the
user's email to palantarr in `X-Auth-Request-Email`.

### Creating an OIDC client and enabling bearer tokens (Helm)

1. Register a client in your OIDC provider (for example, a public device-flow
   client or a confidential client for your script/app) and note its client ID
   (the JWT `aud` claim).
2. Enable bearer-token validation on the chart's `oauth2-proxy` in your values
   file:

```yaml
auth:
  enabled: true
  bearerTokens:
    enabled: true
    audiences:
      - palantarr-cli
      - palantarr-app
      - my-media-script
```

This passes `--skip-jwt-bearer-tokens=true` to `oauth2-proxy`, and each
audience as one of its OIDC `extraAudiences`. Compose:
`PALANTARR_AUTH_BEARER_TOKENS=true` and
`PALANTARR_OIDC_EXTRA_AUDIENCES=palantarr-cli,palantarr-app,my-media-script`.

3. Call the API with the token from your provider:

```sh
curl -H "Authorization: Bearer $ID_TOKEN" https://palantarr.example.com/api/media/v1/library/summary
```

When running without a login proxy (local single-user mode), requests execute
as the `default` user with no `Authorization` header required.
