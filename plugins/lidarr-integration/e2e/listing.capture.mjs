// The listing's picture: the answers its tests recorded, over made-up
// artists and one of a public-domain recording.
import { drawn, listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const [record] = works('music');
const artists = [
  { name: record.by, genres: record.genres, art: record.cover, albums: 1, tracks: 1, held: 1 },
  { name: 'The Lowland Quartet', genres: ['Folk'], albums: 3, tracks: 34, held: 34 },
  { name: 'Mara Quill', genres: ['Ambient'], albums: 5, tracks: 41, held: 28 },
  { name: 'Tern & Fields', genres: ['Jazz'], albums: 2, tracks: 19, held: 19 },
  { name: 'Hollow Pines', genres: ['Rock'], albums: 4, tracks: 44, held: 0 },
].map((a, i) => ({ ...a, id: i + 1, art: a.art || drawn(a.name) }));
const [artist] = answers['GET /api/v1/artist'].body;
const listed = artists.map(({ id, name, genres, albums, tracks, held }) => ({
  ...artist, id, artistName: name, foreignArtistId: `made-up-${id}`, disambiguation: '', overview: '', genres, links: [], ratings: null, status: 'continuing', ended: false,
  lastAlbum: null, nextAlbum: null, path: `/music/${name}`, images: [{ coverType: 'poster', url: `/MediaCover/${id}/poster.jpg` }],
  statistics: { ...artist.statistics, albumCount: albums, trackFileCount: held, trackCount: tracks, totalTrackCount: tracks },
}));

listing('lidarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
  answers: {
    ...answers,
    // Nothing of its own is wrong.
    'GET /api/v1/health': [],
    'GET /api/v1/artist': listed,
    'GET /api/v1/trackfile': [],
    'GET /api/v1/calendar': [],
    like: [[/\/MediaCover\/(\d+)\//, ({ match }) => artists[match[1] - 1].art]],
  },
}, async ({ library }) => {
  await library('music', artists.map((a) => a.name), 'lidarr-integration-library');
});
