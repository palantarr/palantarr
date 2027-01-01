// The listing's pictures: the answers its tests recorded, over audiobooks
// with covers that may be shown.
import { listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const books = works('audiobook');

/** A recorded list of audiobooks, those shown in place of its own. */
const list = Object.entries(answers).find(([request]) => /\/items\?/.test(request))[1].body;
const [item] = list.results;
const results = books.map(({ n, title, by, year, genres }) => ({
  ...item, id: `shown-${n}`,
  media: { ...item.media, coverPath: 'cover.jpg', metadata: { ...item.media.metadata, title, authorName: by, publishedYear: `${year}`, genres } },
}));

listing('audiobookshelf-integration', {
  settings: (upstream) => ({ url: upstream, token: 'recorded' }),
  answers: {
    ...Object.fromEntries(Object.entries(answers).filter(([request]) => !/\/items\?/.test(request))),
    like: [
      [/\/items\/shown-(\d+)\/cover/, ({ match }) => books[match[1] - 1].cover],
      [/\/items\?/, { ...list, results, total: books.length }],
    ],
  },
}, async ({ library, widget }) => {
  await library('audiobook', books.map((b) => b.title), 'audiobookshelf-integration-library');
  await widget('Recently added (Audiobookshelf)', [books[0].title], 'audiobookshelf-integration-recent-widget');
});
