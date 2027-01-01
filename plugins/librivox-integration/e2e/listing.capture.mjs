// The listing's picture: public-domain books read aloud, as its API lists them.
import { listing } from '@palantarr/e2e/listing';

const books = [
  ['Frankenstein; or, The Modern Prometheus', 'Mary', 'Shelley', 1818, 28, '08:35:12', 'Horror & Supernatural Fiction'],
  ['Emma', 'Jane', 'Austen', 1815, 55, '16:39:51', 'Romance'],
  ['The Time Machine', 'H. G.', 'Wells', 1895, 16, '03:33:07', 'Science Fiction'],
  ['The Moonstone', 'Wilkie', 'Collins', 1868, 46, '20:26:30', 'Detective Fiction'],
  ['Walden', 'Henry David', 'Thoreau', 1854, 18, '11:49:18', 'Nature'],
].map(([title, first_name, last_name, year, sections, totaltime, genre], i) => ({
  id: `${i + 1}`, title, description: '', language: 'English', copyright_year: `${year}`, num_sections: `${sections}`, totaltime,
  authors: [{ first_name, last_name }], genres: [{ name: genre }],
}));

listing('librivox-integration', {
  needs: ['download.submit'],
  settings: (upstream) => ({ url: upstream }),
  answers: { 'GET /api/feed/audiobooks': { books } },
}, async ({ library }) => {
  await library('audiobook', books.map((b) => b.title), 'librivox-integration-library');
});
