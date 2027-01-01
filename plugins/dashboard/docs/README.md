# Services

A group-scoped board of links to your services, with a premade **Services**
Custom frontend (`slug: services`) with minimal chrome. Not Home: Home is the
system at a glance, this is where your services are.

## What it provides

- **Services view**: grouped service grid with search, status filter pills (`up` / `degraded` / `down`), inline stat chips, and an inline admin editor for manual tiles and groups.
- **Premade frontend (`services`)**: the Services view without the sidebar.
- **Brokered `dashboard.tiles` aggregation**: merges manual tiles with those of every plugin offering `dashboard.tiles`. A plugin that gave none is named beside the loaded tiles without failing the page, apart when it isn't set up yet: to an admin with a **Settings** button.
- **Empty board**: an admin gets **Add a service** (the editor) and the plugins that add tiles, or **Find one** when none is installed; anyone else is told an admin adds them.
- **Group-scoped visibility**: every tile can specify `allowed_groups`. Non-admin users only see tiles matching their group(s) (or unrestricted tiles); administrators see all tiles with an **Admin preview** badge on restricted tiles.
- **Home widget (`Services`)**: the number of visible services and any degraded or down.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `title` | `PALANTARR_DASHBOARD_TITLE` |  | A heading above the tiles. None by default: the page is headed Services. |
