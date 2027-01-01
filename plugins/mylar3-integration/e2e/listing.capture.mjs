// The listing's picture: comics with covers that may be shown, their issues
// made up, as its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const comics = works('comic');
/** What's held of each: all but the last issues. */
const HELD = [12, 9, 14];
const ISSUES = 14;
const issues = (n) => Array.from({ length: ISSUES }, (_, i) => ({
  id: `${n}${String(i + 1).padStart(3, '0')}`, number: `${i + 1}`, name: '',
  releaseDate: new Date(Date.UTC(2025, 11 + i, 9)).toISOString().slice(0, 10), status: i < HELD[n - 1] ? 'Downloaded' : 'Wanted',
}));

listing('mylar3-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'made-up' }),
  answers: {
    'GET /api': ({ query }) => ({
      getIndex: { success: true, data: comics.map(({ n, title, by, year }) => ({ id: `${n}`, name: title, imageURL: 'cover', status: 'Active', publisher: by, year: `${year}`, totalIssues: ISSUES })) },
      getComic: { success: true, data: { issues: issues(Number(query.get('id'))) } },
      getArt: comics[query.get('id') - 1]?.cover,
      getHistory: { success: true, data: [] },
      getVersion: { success: true, data: { current_version: 'made-up' } },
    })[query.get('cmd')],
  },
}, async ({ title }) => {
  await title('comic', comics[1].title, ['#14'], 'mylar3-integration-title');
});
