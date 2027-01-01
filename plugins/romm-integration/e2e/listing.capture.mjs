// The listing's pictures: openly licensed games with art that may be shown,
// as its API lists them.
import { listing, works } from '@palantarr/e2e/listing';

const games = works('game');

const roms = games.map(({ n: id, title: name, platform, year, genres }) => ({
  id, name, fs_name: `${name}.rom`, platform_display_name: platform, platform_slug: platform.toLowerCase().replaceAll(' ', '-'),
  path_cover_small: `/assets/covers/${id}.jpg`, fs_size_bytes: 262144 * id, created_at: `2026-12-${20 - id}T19:00:00Z`,
  metadatum: { genres, first_release_date: Date.UTC(year, 5, 1) },
}));

listing('romm-integration', {
  settings: (upstream) => ({ url: upstream, username: 'player', password: 'made-up' }),
  answers: {
    'GET /api/platforms': [...new Set(games.map((g) => g.platform))].map((name, id) => ({ id, name })),
    'GET /api/roms': { items: roms, total: roms.length },
    like: [
      [/\/api\/roms\/(\d+)$/, ({ match }) => roms[match[1] - 1]],
      [/\/assets\/covers\/(\d+)\.jpg/, ({ match }) => games[match[1] - 1].cover],
    ],
  },
}, async ({ library, widget }) => {
  await library('game', games.map((g) => g.title), 'romm-integration-library');
  await widget('Recently added (RomM)', [games[0].title], 'romm-integration-recent-widget');
});
