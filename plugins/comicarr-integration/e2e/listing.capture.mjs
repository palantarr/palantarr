// The listing's picture: comics and manga with covers that may be shown, as
// its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const series = [...works('comic').map((w) => [w, 'comic', 12]), ...works('manga').map((w) => [w, 'manga', 15])]
  .map(([work, type, total], i) => ({ ...work, id: `${i + 1}`, type, total, have: total - 3 * i }));

listing('comicarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'made-up', username: 'reader', password: 'made-up' }),
  answers: {
    'GET /api/comics': series.map(({ id, title, by, year, type, total, have }) => ({
      ComicID: id, ComicName: title, ComicPublisher: by, ComicYear: `${year}`, ComicImage: 'cover', Total: total, Have: have, Status: 'Active', ContentType: type,
    })),
    'POST /api/auth/login': { status: 200, body: { success: true }, cookies: ['comicarr_session=made-up; HttpOnly'] },
    'GET /api/upcoming': series.map(({ id, title, type, total }, i) => ({
      ComicName: title, ComicID: id, IssueID: `${id}99`, IssueNumber: `${total + 1}`, IssueDate: new Date(Date.now() + (i + 1) * 2 * 864e5).toISOString().slice(0, 10), Status: 'Wanted', ContentType: type,
    })),
    like: [[/\/api\/metadata\/art\/(\d+)/, ({ match }) => series[match[1] - 1].cover]],
  },
}, async ({ library }) => {
  await library('comic', series.filter((s) => s.type === 'comic').map((s) => s.title), 'comicarr-integration-library');
});
