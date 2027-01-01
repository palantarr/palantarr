# Using Sonarr

Part of [Plugins](../../../docs/operating/plugins.md).

**Sonarr** adds your Sonarr series to palantarr as **TV series**. It has no
screen of its own; its data appears in the screens you already use.

- **Library:** every series in Sonarr, with its poster and details such as
  year, genres, rating, network, release status, certification, seasons, and episodes
  on hand, all told and missing. A series is available when Sonarr has some of its episodes. Open one
  to see it in the inspector, with a link to it in Sonarr.
- **Calendar:** each monitored episode on its air date, labelled as a series
  premiere, a season premiere, or an airing, with whether the episode is on
  hand.
- **Search:** results come from Sonarr's lookup, and series already in Sonarr
  are marked.
- **Requests:** requesting a series that is not in Sonarr adds it, with every
  season, and starts a search for its episodes. Its request shows as on its way
  until Sonarr has every episode, then as available. A series already in Sonarr
  is not added again.
- **Activity and History:** Sonarr's downloads and its grabbed, imported,
  failed and deleted events appear with those of your other tools.
- **Reports:** **TV storage by network**, **Missing episodes by series**
  and **TV series by status**, and a Sonarr series source for your own reports.

Each series' certification sets its age rating, and its episodes take the
series' rating, so [age limits](../../age-restriction/docs/README.md) apply to
them; a series with no usable certification is unrated.
