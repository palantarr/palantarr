// The listing's pictures: the answers its tests recorded, over films with
// posters that may be shown.
import { listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const films = works('movie');

/** A recorded list of films, those shown in place of its own. */
const listed = (request) => {
  const { MediaContainer: list } = answers[request].body;
  const [{ Guid, Image, ...film }] = list.Metadata;
  const Metadata = films.map(({ n, title, by, year, genres }) => ({
    ...film, title, year, ratingKey: `${n}`, key: `/library/metadata/${n}`, thumb: `/library/metadata/${n}/thumb/1`,
    originalTitle: title, summary: '', tagline: '', studio: '', Director: [{ tag: by }], Writer: [], Role: [], Genre: genres.map((tag) => ({ tag })),
  }));
  return { MediaContainer: { ...list, Metadata, size: films.length } };
};

listing('plex-integration', {
  settings: (upstream) => ({ url: upstream, token: 'recorded' }),
  answers: {
    ...answers,
    'GET /library/sections/1/all?includeGuids=1': listed('GET /library/sections/1/all?includeGuids=1'),
    'GET /library/recentlyAdded': listed('GET /library/recentlyAdded?includeGuids=1'),
    'GET /library/recentlyAdded?includeGuids=1': listed('GET /library/recentlyAdded?includeGuids=1'),
    like: [[/\/library\/metadata\/(\d+)\/thumb/, ({ match }) => films[match[1] - 1]?.cover]],
  },
}, async ({ library, widget }) => {
  await library('movie', films.map((f) => f.title), 'plex-integration-library');
  await widget('Recently added (Plex)', [films[0].title], 'plex-integration-recent-widget');
});
