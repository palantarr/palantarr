// The listing's picture: the answers its tests recorded, over books with
// covers that may be shown.
import { listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/chaptarr/answers', import.meta.url));
const books = works('book');
const [book] = answers['GET /api/v1/book?include=author&mediaType=ebook'].body;
/** Every one but the last is on hand. */
const listed = books.map(({ n: id, title, by, year, genres }) => ({
  ...book, id, title, foreignBookId: `made-up:${id}`, goodreadsWorkId: null, hardcoverBookId: null, asin: null, audibleASIN: null, overview: '',
  titleSlug: `${id}`, genres, releaseDate: `${year}-06-01T00:00:00Z`, ratings: null, seriesTitle: null,
  author: { ...book.author, id, authorName: by, foreignAuthorId: `made-up:${by}` },
  images: [{ coverType: 'cover', url: `/MediaCover/Books/${id}/cover.jpg` }],
  hasFiles: id < books.length, statistics: { ...book.statistics, bookFileCount: id < books.length ? 1 : 0 },
}));

listing('readarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded', flavour: 'readarr' }),
  answers: {
    ...answers,
    // Nothing of its own is wrong.
    'GET /api/v1/health': [],
    'GET /api/v1/book': listed,
    'GET /api/v1/author': listed.map((b) => b.author),
    'GET /api/v1/bookfile': [],
    like: [[/\/MediaCover\/Books\/(\d+)\//, ({ match }) => books[match[1] - 1].cover]],
  },
}, async ({ title }) => {
  await title('book', 'Emma', ['Jane Austen'], 'readarr-integration-title');
});
