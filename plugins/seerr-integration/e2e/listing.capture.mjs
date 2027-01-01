// The listing's pictures: the answers its tests recorded, over made-up and
// public-domain films.
import { MADE_UP, films, listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const { all, trending } = films();
/** A recorded page of titles, those shown in place of its own. */
const listed = (request, titles) => {
  const page = answers[request].body;
  const [first] = page.results;
  const results = titles.map(({ title, year }, i) => ({
    ...first, id: 900000 + i, mediaType: first.mediaType, overview: '', posterPath: null, backdropPath: null, voteAverage: 7 + i / 5,
    title, name: title, originalTitle: title, originalName: title, releaseDate: `${year}-05-01`, firstAirDate: `${year}-05-01`,
  }));
  return { ...page, results, totalPages: 1, totalResults: results.length };
};
const PAGES = { movies: all, 'movies/upcoming': MADE_UP.films, trending, tv: MADE_UP.series };

listing('seerr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
  answers: {
    ...answers,
    ...Object.fromEntries(Object.entries(PAGES).map(([page, titles]) => [`GET /api/v1/discover/${page}?page=1`, listed(`GET /api/v1/discover/${page}?page=1`, titles)])),
    'GET /api/v1/request/count': { pending: 2, approved: 5, available: 14 },
    'GET /api/v1/request': { results: [] },
  },
}, async ({ view, widget }) => {
  await view(['activity', 'discover', 'palantarr-discover'], ['Harbour Lights'], 'seerr-integration-discover');
  await widget('Seerr requests', ['2'], 'seerr-integration-requests-widget');
});
