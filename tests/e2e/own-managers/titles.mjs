// The scenario's films and series: real ones, by the ids the managers'
// catalogues have for them, for those look each up. The bytes are the
// repository's own open media (tests/e2e-integration/src/fixtures.rs), each
// file made its own by a mark at its end, and the names releases have are
// made up.

/** Open media whole, each long and large enough for what a manager takes it
 *  for: neither a sample, nor too small for its length. */
const BUNNY = 'BigBuckBunny_512kb.mp4';
const RANGER = 'The Lone Ranger  1949 (S01 E01) Enter the Lone Ranger.mp4';

/** A film: its folder as Jellyfin's own guide has it named, by its id. */
const film = (id, title, year, from) => {
  const file = `${title.replaceAll(' ', '.')}.${year}.480p.WEB-DL.x264-OPEN.mp4`;
  return { type: 'Movies', id, title, year, files: [{ file, from, at: `movies/${title} (${year}) [tmdbid-${id}]/${file}` }] };
};

/** A series, `episodes` of its first season; `title` as its catalogue has
 *  it, with the year where another is called the same. */
const series = (id, title, year, episodes, from) => {
  const name = title.replace(` (${year})`, '');
  return {
    type: 'Series', id, title, year,
    files: Array.from({ length: episodes }, (_, n) => {
      const file = `${name.replaceAll(' ', '.')}.S01E0${n + 1}.480p.WEB-DL.x264-OPEN.mp4`;
      return { file, from, at: `tv/${name} (${year}) [tvdbid-${id}]/Season 01/${file}` };
    }),
  };
};

/** In the library before palantarr is. */
export const HELD = {
  general: film(961, 'The General', 1926, BUNNY),
  sintel: film(45745, 'Sintel', 2010, 'sintel_trailer-1080p.mp4'),
  ranger: series(72059, 'The Lone Ranger (1949)', 1949, 1, RANGER),
};

/** Offered by the indexer: asked for in palantarr. */
export const ASKED = {
  bunny: film(10378, 'Big Buck Bunny', 2008, BUNNY),
  pioneer: series(170551, 'Pioneer One', 2010, 6, RANGER),
  elephants: film(9761, 'Elephants Dream', 2006, BUNNY),
  tears: film(133701, 'Tears of Steel', 2012, BUNNY),
  cosmos: film(358332, 'Cosmos Laundromat', 2015, BUNNY),
};

export const titleOf = (name) => HELD[name] || ASKED[name];
