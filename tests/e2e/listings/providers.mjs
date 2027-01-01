// Who a capture's plugin runs beside for what it can't work without
// (`needs`, by capability): the plugin run.sh starts, by the first line of
// each, its settings, and what its upstream answers.
import { MADE_UP, drawn } from '@palantarr/e2e/listing';

const CAPS = '<caps><server title="made-up"/><searching><search available="yes" supportedParams="q"/></searching></caps>';
/** What a comics catalogue answers of a made-up one. */
const comic = ({ id, title, year }) => {
  const cover = drawn(title);
  const relationships = [{ id, type: 'cover_art', attributes: { fileName: 'cover.jpg' } }];
  return {
    [`GET /catalogue/manga/${id}`]: { data: { id, attributes: { title: { en: title }, originalLanguage: 'en', status: 'ongoing', contentRating: 'safe', year }, relationships } },
    [`GET /catalogue/manga/${id}/aggregate`]: { volumes: {} },
    ...Object.fromEntries(['', '.256.jpg', '.512.jpg'].map((size) => [`GET /catalogue/covers/${id}/cover.jpg${size}`, cover])),
  };
};

export default {
  'catalogue.lookup': { plugin: 'mangadex-integration',
    settings: (upstream) => ({ apiUrl: `${upstream}/catalogue`, coversUrl: `${upstream}/catalogue` }),
    answers: { 'GET /catalogue/ping': 'pong', ...Object.assign({}, ...MADE_UP.comics.map(comic)) },
  },
  'download.import': { plugin: 'palantarr-comics' },
  'download.submit': { plugin: 'palantarr-http-download' },
  'requested': { plugin: 'palantarr-requests' },
  'release.score': { plugin: 'palantarr-quality' },
  'indexer.search': { plugin: 'newznab-integration',
    settings: (upstream) => ({ indexers: [{ name: 'North Shelf', url: `${upstream}/indexer/api`, api_key: 'made-up', protocol: 'nzb', enabled: true }] }),
    answers: { 'GET /indexer/api': ({ query }) => (query.get('t') === 'caps' ? CAPS : '<rss version="2.0"><channel/></rss>') },
  },
};
