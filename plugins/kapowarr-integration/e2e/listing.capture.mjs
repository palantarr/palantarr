// The listing's picture: comics with covers that may be shown, their issues
// made up, as its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const comics = works('comic');
const HELD = [5, 8, 6];
const ISSUES = 8;
const volumes = comics.map(({ n: id, title, by, year }) => ({
  id, comicvine_id: 100 + id, title, year, publisher: by, volume_number: 1, description: null, monitored: true,
  issue_count: ISSUES, issues_downloaded: HELD[id - 1], total_size: 42e6 * HELD[id - 1], folder: `/comics/${title}`,
}));
const issues = (volume) => Array.from({ length: ISSUES }, (_, i) => ({
  id: volume * 100 + i, issue_number: `${i + 1}`, title: null, date: new Date(Date.UTC(2026, 5 + i, 12)).toISOString().slice(0, 10),
  files: i < HELD[volume - 1] ? [{ id: volume * 100 + i, filepath: `/comics/${comics[volume - 1].title}/${i + 1}.cbz`, size: 42e6 }] : [],
}));
const result = (value) => ({ error: null, result: value });

listing('kapowarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'made-up' }),
  answers: {
    'GET /api/system/about': result({ version: 'made-up' }),
    'GET /api/volumes': result(volumes),
    'GET /api/activity/queue': result([]),
    'GET /api/activity/history': result([]),
    like: [
      [/\/api\/volumes\/(\d+)\/cover/, ({ match }) => comics[match[1] - 1].cover],
      [/\/api\/volumes\/(\d+)/, ({ match }) => result({ issues: issues(Number(match[1])) })],
    ],
  },
}, async ({ title }) => {
  await title('comic', comics[0].title, ['Missing issues'], 'kapowarr-integration-title');
});
