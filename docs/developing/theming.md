# Theming & Whitelabeling

Part of the [documentation](../README.md).

palantarr exposes a stable CSS design-token surface, shell region hooks, and a
`shell.theme` plugin fill contract so themes and custom CSS plugins work
cleanly without breaking on internal markup changes or relaxing the
Content-Security-Policy (CSP).

---

## Design Token Surface (`v1`)

All built-in styles in `web/linear.css` bind to the following CSS custom
properties on `:root` (with explicit light/dark overrides via
`:root[data-theme="light"]`, `:root[data-theme="dark"]`, and
`@media (prefers-color-scheme: dark)`).

| Token | Light default | Dark default | Purpose |
|---|---|---|---|
| `--bg-canvas` | `#fbfbfc` | `#0f1012` | Page and sidebar canvas background |
| `--bg-surface` | `#ffffff` | `#141518` | Primary cards, panels, and inspector |
| `--bg-elevated` | `#f3f3f5` | `#1b1c20` | Secondary surfaces, badges, inputs, code blocks |
| `--fg-primary` | `#1c1d1f` | `#e3e4e6` | Primary body and heading text |
| `--fg-muted` | `#6b6f76` | `#8a8f98` | Subtitles, metadata, secondary labels |
| `--accent-primary` | `#5e6ad2` | `#7c85e8` | Primary buttons, focus rings, active highlights |
| `--accent-ink` | `#ffffff` | `#ffffff` | Text/icons rendered on top of `--accent-primary` |
| `--border` | `#e8e8eb` | `#24262b` | Hairline borders and dividers |
| `--hover` | `rgba(0, 0, 0, 0.04)` | `rgba(255, 255, 255, 0.04)` | Row and nav hover tint |
| `--selected` | `rgba(94, 106, 210, 0.1)` | `rgba(124, 133, 232, 0.14)` | Active nav and selected row tint |
| `--shadow` | `0 1px 2px rgba(0,0,0,.04), 0 8px 24px rgba(0,0,0,.06)` | `0 1px 2px rgba(0,0,0,.4), 0 12px 32px rgba(0,0,0,.45)` | Elevated popovers and modals |
| `--radius-sm` | `6px` | `6px` | Compact chips, rows, nav links |
| `--radius-md` | `8px` | `8px` | Cards, inputs, buttons |
| `--radius-lg` | `12px` | `12px` | Modals and command palette |
| `--font-sans` | `Inter, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif` | same | UI sans-serif font stack |
| `--font-mono` | `ui-monospace, "SF Mono", Menlo, Consolas, monospace` | same | Monospace font stack (`kbd`, code, logs) |

---

## Stable Shell Region Hooks

Theme stylesheets may target these stable `data-region` attributes on the shell
layout. All other internal DOM structure and class names are private and may
change between releases.

| Selector | Region |
|---|---|
| `[data-region="sidebar"]` | Left navigation sidebar |
| `[data-region="header"]` | Sticky page header bar |
| `[data-region="main"]` | Main scrollable content column |
| `[data-region="card"]` | Settings, error, and connect cards |
| `[data-region="tile"]` | Home dashboard widget tiles |

---

## Theme Plugins (`shell.theme`)

Plugins contribute themes by declaring a `stylesheet` fill targeting the
`shell.theme` shell slot (see [Contract reference](plugins/reference.md#fillcontent)):

```rust unchecked: Rust, an excerpt
Fill {
    id: "nord".into(),
    slot: "shell.theme".into(),
    label: "Nord".into(),
    content: FillContent::Stylesheet { stylesheet: "nord.css".into() },
    ..Default::default()
}
```

Serve the CSS file from `Plugin::ui_file` using `UiFile::css(...)`:

```rust unchecked: Rust, an excerpt
fn ui_file(&self, path: &str) -> Option<UiFile> {
    match path {
        "nord.css" => Some(UiFile::css(include_str!("../ui/nord.css"))),
        _ => None,
    }
}
```

### How the shell loads themes (CSP-safe)

- The server proxies plugin stylesheets at `/api/v1/plugins/{id}/ui/{path}` with
  `Content-Type: text/css; charset=utf-8` and `X-Content-Type-Options: nosniff`.
- The web shell loads the active theme as an external `<link rel="stylesheet">`
  — CSS is **never** inlined into `<style>` tags, preserving strict
  Content-Security-Policy rules.
- External assets referenced via `url(...)` inside a theme stylesheet remain
  subject to the deployment's CSP (`img-src` and `font-src`).
- Users pick their theme in **Your settings → Theme** (built-in System / Light /
  Dark plus any live `shell.theme` plugins); admins can set the instance default
  in **Settings → Branding**.

---

## Whitelabeling & Instance Branding

Admins (with `manage_plugins`) can customise instance branding in
**Settings → Branding** (`PUT /api/v1/branding`) or lock values via deployment
environment variables (`env → stored → default`):

| Setting | Environment override | Default | Notes |
|---|---|---|---|
| Instance name | `PALANTARR_APP_NAME` | `palantarr` | Applied to sidebar, `<title>`, desktop window title, Connect/About/error copy, and `host.branding` |
| Custom logo | `PALANTARR_APP_LOGO` | Built-in logo | Validated PNG, WebP, or SVG (`data:` upload up to 256 KiB or `http(s)://` URL); rendered as `<img>` only (never inline `<svg>`) |
| Logo animation | — | `hover` | The default logo's eye blinks: `always` (every 5s), `hover`, `click`, or `off`; shown **only** when using the default palantarr logo, and still under reduced motion |
| Default theme | — | `system` | Fallback theme for users who keep **Instance default** |
