# Using Services

Part of [Plugins](../../../docs/operating/plugins.md).

**Services** is a grid of links to your services, grouped by section.

- Open **Services** in the sidebar. Each tile shows the service's name,
  description, and status (**Up**, **Degraded** or **Down**) where known, with
  any figures its source provides. Click a tile to open the service.
- Use the filter box to search names, groups and descriptions, and the status
  buttons to show only some states. **Refresh** reloads.
- You see the tiles meant for your group, plus any open to everyone. If a
  tile source can't be reached, a notice names it beside the tiles that
  loaded. With no tiles at all, an administrator adds them.
- **Home** has a **Services** widget with the number of services and any
  that are degraded or down.

Your administrator may also provide Services as a separate page with no
sidebar.

## Editing (administrators)

**Edit tiles** opens an editor to add, change or delete your own tiles and
groups: name, group, link, description, icon, sort order and which groups can
see each tile. An icon is the address of a PNG, JPEG, GIF, WebP, AVIF or ICO
image (up to 1 MB, fetched by palantarr when the tile is shown), on the
internet or your own network (a NAS's or router's favicon), not palantarr's
own machine or a link-local address, as written or where its name leads;
or an image given inline as
`data:image/…`. An SVG is shown only inline: one on the web can carry script,
and is refused. An icon from another tool's tiles is fetched from the public
internet only. A tile whose icon can't be shown shows its first letter. With no tiles yet, **Add a service** opens it, and the page
names the plugins that add tiles (or offers **Find one**). Administrators see
every tile; those limited to some groups are marked **Admin preview**. Tiles
that come from other tools can't be edited here.

A plugin that gave no tiles is named: one not set up yet with a
**Settings** button, any other with a link to the Doctor.
