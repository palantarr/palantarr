// The listing's pictures: albums of public-domain recordings and made-up
// ones, as its Subsonic API lists them.
import { drawn, listing, works } from '@palantarr/e2e/listing';

const [record] = works('music');
const shown = [
  { ...record, songCount: 1 },
  { title: 'Lanterns on the Weir', by: 'The Lowland Quartet', year: 2024, genres: ['Folk'], songCount: 11 },
  { title: 'Slow Tides', by: 'Mara Quill', year: 2025, genres: ['Ambient'], songCount: 8 },
  { title: 'Nine Small Rooms', by: 'Tern & Fields', year: 2023, genres: ['Jazz'], songCount: 9 },
];
const albums = shown.map(({ title: name, by: artist, year, genres, songCount }, n) => ({
  id: `a${n}`, coverArt: `${n}`, name, artist, year, genre: genres[0], songCount, duration: songCount * 240, playCount: 12 - n,
  created: `2026-12-${20 - n}T19:00:00Z`,
}));
const subsonic = (answer) => ({ 'subsonic-response': { status: 'ok', serverVersion: '0.55.0', ...answer } });

listing('navidrome-integration', {
  settings: (upstream) => ({ url: upstream, username: 'listener', password: 'made-up' }),
  answers: {
    'GET /rest/ping.view': subsonic({}),
    'GET /rest/getAlbumList2.view': ({ query }) => subsonic({ albumList2: { album: Number(query.get('offset')) ? [] : albums } }),
    'GET /rest/getCoverArt.view': ({ query }) => {
      const { cover, title, by } = shown[query.get('id')];
      return cover || drawn(title, by);
    },
  },
}, async ({ library, widget }) => {
  await library('music', albums.map((a) => a.name), 'navidrome-integration-library');
  await widget('Recently added (Navidrome)', [albums[0].name], 'navidrome-integration-recent-widget');
});
