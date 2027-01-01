// The listing's pictures: public-domain films and made-up series missing
// subtitles, as its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const lacking = (...names) => names.map((name) => ({ name, code2: name.slice(0, 2).toLowerCase() }));
const movies = works('movie').slice(0, 2).map(({ n, title }) => ({ radarrId: n, title, missing_subtitles: lacking(...['French', 'German'].slice(0, n)) }));
const episodes = [
  { seriesTitle: 'The Weather Station', sonarrSeriesId: 1, episode_number: '2x04', missing_subtitles: lacking('English') },
  { seriesTitle: 'Lowland', sonarrSeriesId: 2, episode_number: '1x07', missing_subtitles: lacking('English') },
];

listing('bazarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'made-up' }),
  answers: {
    'GET /api/system/status': { data: { bazarr_version: 'made-up' } },
    'GET /api/badges': { episodes: episodes.length, movies: movies.length, providers: 0 },
    'GET /api/movies/wanted': { data: movies, total: movies.length },
    'GET /api/episodes/wanted': { data: episodes, total: episodes.length },
  },
}, async ({ widget }) => {
  await widget('Wanted subtitles', [movies[0].title], 'bazarr-integration-wanted-widget');
  await widget('Missing subtitles', ['4'], 'bazarr-integration-missing-widget');
});
