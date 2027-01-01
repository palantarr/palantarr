# Using Palantarr HTTP download

Part of [Plugins](../../../docs/operating/plugins.md).

**HTTP download** fetches files that other plugins hand it by link. It has no
screen of its own.

## Where you see it

- **Activity** lists its downloads with their progress and status, and lets
  you remove one.
- **Home** shows an **HTTP downloads** tile: how many are active, with how
  many have completed or failed.
- **Reports** has *HTTP downloads by status*.

Downloads you start from another plugin, such as requesting a file from a
directory listing, run here. A download that fails for
the moment is tried again a few times before it counts as failed, and one
interrupted by a restart runs again.
