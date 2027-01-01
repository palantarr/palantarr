# Custom CSS

Restyles the app with an admin's CSS and, where allowed, each user's own over it.

## What it provides

- **Shell theme (`Custom CSS`)**: registers a `shell.theme` stylesheet fill (`theme.css`) so the Custom CSS theme can be selected in **Your settings → Theme**. A theme runs on the app's own origin, so it's offered only while the plugin's screens run in-app: signed, as the official registry's is, or set so under **Plugins → Settings → Screen trust**.
- **Per-user CSS editor (`Your settings → Custom CSS`)**: lets signed-in users (with `own_settings` permission) edit, live-preview, save, and reset their own CSS overrides when enabled by the administrator.
- **Safety guardrails**: rejects null bytes, `</style>`, and `<script` markers, and enforces a configurable byte cap (`maxBytes`, default 32 KiB).

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `adminCss` | `PALANTARR_CUSTOM_CSS_ADMIN_CSS` |  | Global custom CSS applied across the installation. |
| `allowUserCss` | `PALANTARR_CUSTOM_CSS_ALLOW_USER_CSS` | `true` | Let signed-in users save personal CSS overrides in Your settings. |
| `maxBytes` | `PALANTARR_CUSTOM_CSS_MAX_BYTES` | `32768` | Maximum allowed UTF-8 byte length for admin or per-user custom CSS. |
