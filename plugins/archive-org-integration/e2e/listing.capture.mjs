// The listing's picture: public-domain works, as its search lists them.
import { drawn, listing, works } from '@palantarr/e2e/listing';

const film = works('movie').find(({ title }) => title === 'Frankenstein');
const FOUND = [
  { identifier: 'frankenstein-film', title: 'Frankenstein', creator: film.by, year: film.year, mediatype: 'movies', art: film.cover },
  { identifier: 'frankenstein-text', title: 'Frankenstein; or, The Modern Prometheus', creator: 'Mary Shelley', year: 1818, mediatype: 'texts' },
  { identifier: 'frankenstein-read', title: 'Frankenstein (read aloud)', creator: 'Mary Shelley', year: 1818, mediatype: 'audio' },
].map((doc) => ({ ...doc, licenseurl: 'https://creativecommons.org/publicdomain/mark/1.0/', downloads: 1000, art: doc.art || drawn(doc.title, doc.creator) }));

listing('archive-org-integration', {
  settings: (upstream) => ({ apiUrl: upstream }),
  answers: {
    'GET /advancedsearch.php': ({ query }) => {
      const docs = FOUND.filter((doc) => query.get('q').includes(doc.mediatype)).map(({ art, ...doc }) => doc);
      return { responseHeader: { status: 0 }, response: { numFound: docs.length, start: 0, docs } };
    },
    like: [[new RegExp(`(${FOUND.map((doc) => doc.identifier).join('|')})`), ({ match }) => FOUND.find((doc) => doc.identifier === match[1]).art]],
  },
}, async ({ search }) => {
  await search('frankenstein', FOUND.map((doc) => doc.title), 'archive-org-integration-search');
});
