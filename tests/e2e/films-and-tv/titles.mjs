// The scenario's films and series: the repository's own open media, as a
// source offers them, and what a catalogue says of each. The catalogue's
// ids are made up, and so are the names a release has: the bytes are the
// live tests' fixtures (tests/e2e-integration/src/fixtures.rs).

// `filed` is each file that's to be fetched, and where in the library it's
// to be, by the managers' own naming.

/** One release: the file offered, and the fixture it is. */
const release = (file, fixture) => ({ file, fixture });

const PIONEER_ONE = ['Earthfall', 'The Man From Mars', 'Alone in the Night', 'Triangular Diplomacy', 'Sea Change', 'War of the World'];
/** The release of its episode `n`, as it's published. */
const pioneerOne = (n) => `Pioneer.One.S01E0${n}.720p.x264-VODO.mkv`;

export const FILMS = {
  // Offered at three qualities: the best is the one to fetch.
  sintel: {
    id: 900001, title: 'Sintel Trailer', year: 2010, minutes: 1,
    offered: ['480p', '720p', '1080p'].map((q) => release(`Sintel.Trailer.2010.${q}.WEB-DL.x264.mp4`, `sintel_trailer-${q}.mp4`)),
    filed: [['Sintel.Trailer.2010.1080p.WEB-DL.x264.mp4', 'movies/Sintel Trailer (2010)/Sintel Trailer (2010) [WEB-DL 1080p].mp4']],
  },
  bunny: {
    id: 900002, title: 'Big Buck Bunny', year: 2008, minutes: 10,
    offered: [release('Big.Buck.Bunny.2008.480p.WEB-DL.x264.mp4', 'BigBuckBunny_512kb.mp4')],
    filed: [['Big.Buck.Bunny.2008.480p.WEB-DL.x264.mp4', 'movies/Big Buck Bunny (2008)/Big Buck Bunny (2008) [WEB-DL 480p].mp4']],
  },
  zvezda: {
    id: 900003, title: 'Zvezda', year: 2000, minutes: 1,
    offered: [release('Zvezda.2000.480p.DVDRip.mpg', 'zvezda.mpg')],
    filed: [['Zvezda.2000.480p.DVDRip.mpg', 'movies/Zvezda (2000)/Zvezda (2000) [DVD 480p].mpg']],
  },
};

export const SERIES = {
  ranger: {
    id: 910001, title: 'The Lone Ranger', year: 1949, minutes: 22,
    episodes: ['Enter the Lone Ranger'],
    offered: [release('The.Lone.Ranger.1949.S01E01.480p.DVDRip.x264.mp4', 'The Lone Ranger  1949 (S01 E01) Enter the Lone Ranger.mp4')],
    filed: [['The.Lone.Ranger.1949.S01E01.480p.DVDRip.x264.mp4', 'tv/The Lone Ranger (1949)/Season 01/The Lone Ranger - S01E01 - Enter the Lone Ranger.mp4']],
  },
  pioneer: {
    id: 910002, title: 'Pioneer One', year: 2010, minutes: 35,
    episodes: PIONEER_ONE,
    offered: PIONEER_ONE.map((_, n) => release(pioneerOne(n + 1), pioneerOne(n + 1))),
    filed: PIONEER_ONE.map((name, n) => [pioneerOne(n + 1), `tv/Pioneer One (2010)/Season 01/Pioneer One - S01E0${n + 1} - ${name}.mkv`]),
  },
};

