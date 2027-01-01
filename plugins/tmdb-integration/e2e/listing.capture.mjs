// The listing's picture: the answers its tests recorded, over made-up and
// public-domain films and made-up series.
import { MADE_UP, drawn, films, listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const { all, trending } = films();
const shown = [...all, ...MADE_UP.series].map((work, i) => ({ ...work, id: 900000 + i, art: work.cover || drawn(work.title) }));
/** A recorded page's request and answer, `titles` in place of its own. */
const listed = (list, titles) => {
  const request = `GET /${list}?api_key=recorded&language=en-US`;
  const page = answers[request].body;
  const results = shown.filter((work) => titles.some((t) => t.title === work.title)).map(({ id, title, year }) => ({
    ...page.results[0], id, title, name: title, original_title: title, original_name: title, overview: '', backdrop_path: null, poster_path: `/${id}.png`,
    release_date: `${year}-05-01`, first_air_date: `${year}-05-01`,
  }));
  return [request, { ...page, results, total_pages: 1, total_results: results.length }];
};

listing('tmdb-integration', {
  settings: (upstream) => ({ apiUrl: upstream, apiToken: 'recorded', imageBaseUrl: `${upstream}/art` }),
  answers: {
    ...answers,
    ...Object.fromEntries([
      listed('trending/movie/week', trending), listed('movie/popular', all), listed('movie/upcoming', MADE_UP.films),
      listed('trending/tv/week', MADE_UP.series), listed('tv/popular', MADE_UP.series), listed('tv/on_the_air', MADE_UP.series),
    ]),
    like: [[/\/art\/\w+\/(\d+)\.png/, ({ match }) => shown.find((work) => `${work.id}` === match[1]).art]],
  },
}, async ({ view }) => {
  await view(['activity', 'discover', 'palantarr-discover'], ['Harbour Lights'], 'tmdb-integration-discover');
});
