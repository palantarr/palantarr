// The listing's pictures: public-domain books with covers that may be shown,
// as its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const books = works('book');

listing('grimmory-integration', {
  settings: (upstream) => ({ url: upstream, username: 'reader', password: 'made-up' }),
  answers: {
    'POST /api/v1/auth/login': { accessToken: 'made-up' },
    'GET /api/v1/libraries': [{ id: 1, name: 'Books', paths: [{ path: '/books' }] }],
    'GET /api/v1/books': books.map(({ n: id, title, by, genres }) => ({
      id, title, libraryName: 'Books', addedOn: `2026-12-${20 - id}T19:00:00Z`, readStatus: id % 3 ? 'UNREAD' : 'READ',
      primaryFile: { bookType: 'EPUB', fileName: `${title}.epub` },
      metadata: { title, authors: [by], categories: genres },
    })),
    like: [[/\/media\/book\/(\d+)\/thumbnail/, ({ match }) => books[match[1] - 1].cover]],
  },
}, async ({ library, widget }) => {
  await library('book', books.map((b) => b.title), 'grimmory-integration-library');
  await widget('Recently added (Grimmory)', [books[0].title], 'grimmory-integration-recent-widget');
});
