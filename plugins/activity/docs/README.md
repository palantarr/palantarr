# Activity, History, Discovery & Retention plugin

The **Activity & Discovery** plugin provides unified cross-plugin views over
palantarr's generic capability broker (`host.call_capability`):

- **Activity (`queue`, `download.remove`)**: merges active downloads from all
  installed download clients and media tools with progress bars, status badges,
  partial-failure banners, remove actions, and live SSE refresh.
- **History (`history`)**: merges grabbed, imported, failed, and deleted events
  across tools, sorted newest-first with event-type and source-plugin filters.
- **Discover (`discover`, and `discover.personal` for the caller alone)**: merges named discovery lists (`trending`,
  `popular`, `upcoming`, `recommended`, `recent`), deduplicating items that
  share `external_ids`, and exposes a configurable **Discover** Home widget.
  Each user sees what the policies let them (an age limit), by the rating
  each title's plugin gives; one it gives none is unrated.
- **Retention (`progress`, `media.remove`)**: admin-managed retention rules
  (defaulting to `dry_run: true`) with live dry-run preview and a daily `03:00
  UTC` scheduled job (`retention`). Both read only titles taken up, unless a
  rule goes by size alone.
