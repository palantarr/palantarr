// The listing's picture: openly licensed games and made-up ones, as its API
// lists them.
import { drawn, listing, works } from '@palantarr/e2e/listing';

const games = [
  ...works('game').map((game) => ({ ...game, platforms: [game.platform].flat() })),
  { title: 'Lantern Keeper', platforms: ['PC'], genres: ['Adventure'] }, { title: 'Tidewright', platforms: ['PC'], genres: ['Puzzle'] },
].map((game, i) => ({ ...game, id: i + 1, art: game.cover || drawn(game.title) }));
const listed = games.map(({ id, title, year, genres, platforms }) => ({
  id, name: title, cover: { id, image_id: `made-up-${id}` }, first_release_date: Date.UTC(year || 2027, 1, 12) / 1000,
  genres: genres.map((name, n) => ({ id: n + 1, name })), platforms: platforms.map((name, n) => ({ id: n + 1, name })), url: `https://games.example/${id}`,
}));

listing('igdb-integration', {
  settings: (upstream) => ({ clientId: 'recorded', clientSecret: 'made-up', authUrl: `${upstream}/token`, apiUrl: upstream, imageBaseUrl: `${upstream}/art` }),
  answers: {
    'POST /token': { access_token: 'made-up', expires_in: 5000000, token_type: 'bearer' },
    'POST /games': ({ body }) => (body.includes('first_release_date >=') ? listed.slice(-2) : listed),
    like: [[/\/art\/.*made-up-(\d+)/, ({ match }) => games[match[1] - 1].art]],
  },
}, async ({ view }) => {
  await view(['activity', 'discover', 'palantarr-discover'], ['Lantern Keeper'], 'igdb-integration-discover', 'Popular');
});
