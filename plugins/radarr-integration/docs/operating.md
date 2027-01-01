# Using Radarr

Part of [Plugins](../../../docs/operating/plugins.md).

**Radarr** adds your Radarr films to palantarr as **Movies**. It has no screen
of its own; its data appears in the screens you already use.

- **Library:** every film in Radarr, with its poster and details such as year,
  genres, rating, runtime, studio, collection and certification. A film is available when
  Radarr has the file. Open one to see it in the inspector, with a link to it in
  Radarr.
- **Calendar:** each monitored film's cinema, digital and physical release
  dates.
- **Search:** results come from Radarr's lookup, and films already in Radarr
  are marked.
- **Requests:** requesting a film that is not in Radarr adds it to Radarr and
  starts a search for it. Its request shows as on its way until Radarr has the
  file, then as available. A film already in Radarr is not added again.
- **Activity and History:** Radarr's downloads and its grabbed, imported,
  failed and deleted events appear with those of your other tools.
- **Reports:** **Movie storage by release year** and **Movies by
  certification**, and a Radarr movies source for your own reports.

Each film's certification sets its age rating, so [age limits](../../age-restriction/docs/README.md)
apply to it; a film with no usable certification is unrated.
