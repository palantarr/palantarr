// The scenario's comics and books. One comic and the books are open ones
// (the live tests' fixtures); the other comics are made here, of the open
// one's pages, under made-up names, each with a ComicInfo of its own.

/** The open comic, and how its file is named by whoever offers it. */
const OPEN = { fixture: 'EXCITING_COMICS_10', series: 'Exciting Comics', number: 10, year: 1941, pages: 64 };

/** The comics: `id` the catalogue's, and `listedAs` its rating there (`safe`,
 *  unless said), `rating` its ComicInfo's, `pages` how many it has, `held`
 *  on the shelf from the start. */
export const COMICS = {
  lantern: { series: 'Lantern Street', number: 1, year: 2019, rating: 'Everyone', pages: 12, held: true },
  harbour: { id: '5b2d8a40-0c1e-4c5a-9b67-3f1f0a7d1002', series: 'Night Harbour', number: 1, year: 2018, rating: 'Adults Only 18+', listedAs: 'erotica', pages: 6, held: true },
  exciting: { id: '5b2d8a40-0c1e-4c5a-9b67-3f1f0a7d1010', ...OPEN },
  kites: { id: '5b2d8a40-0c1e-4c5a-9b67-3f1f0a7d1003', series: 'Paper Kites', number: 1, year: 2020, rating: 'Teen', pages: 8 },
  rockets: { id: '5b2d8a40-0c1e-4c5a-9b67-3f1f0a7d1004', series: 'Tin Rockets', number: 1, year: 2021, rating: 'Everyone 10+', pages: 8 },
  wells: { id: '5b2d8a40-0c1e-4c5a-9b67-3f1f0a7d1005', series: 'Quiet Wells', number: 1, year: 2022, rating: 'Everyone', pages: 6 },
};
for (const c of Object.values(COMICS)) {
  const name = `${c.series} #${c.number}`;
  const ext = c.fixture ? 'cbr' : 'cbz';
  Object.assign(c, {
    title: name,
    offered: `${c.series.replaceAll(' ', '.')}.${String(c.number).padStart(3, '0')}.(${c.year}).${ext}`,
    filed: `comics/${c.series}/${name} (${c.year}).${ext}`,
  });
}

/** The books, in the book server's library from the start: each a folder,
 *  and the age its admin there gives it. */
export const BOOKS = {
  screw: { title: 'The Turn of the Screw', fixture: 'STANDARD_EBOOKS_EPUB', age: 10 },
  viewpoint: { title: 'Viewpoint', fixture: 'GUTENBERG_EPUB', age: 18 },
};
for (const b of Object.values(BOOKS)) b.filed = `books/${b.title}/${b.title}.epub`;

/** The oldest a title may be for, for whoever isn't an admin; and those
 *  that are for older. */
export const AGE_LIMIT = 14;
export const FOR_ADULTS = [COMICS.harbour, BOOKS.viewpoint];
