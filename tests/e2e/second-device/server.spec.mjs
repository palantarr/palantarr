// From nothing, as a person would: a new server, and games put in its library.
import { openLibrary } from '../android/steps.mjs';
import { fixture, zipped } from './games.mjs';
import { LIBRARY, save } from './sides.mjs';
import { expect, nowExpected, scan, test } from './steps.mjs';

test("games put in a new server's library are listed once it's scanned", async ({ server }) => {
  const { rows } = await (await server.request.get('/api/v1/library/page?media_types=game')).json();
  expect(rows, 'a new server').toEqual([]);
  const games = {
    'gbc/ucity.gbc': await save(`${LIBRARY.here}/gbc/ucity.gbc`, await fixture('UCITY')),
    'gb/shocklobster.gb': await save(`${LIBRARY.here}/gb/shocklobster.gb`, await zipped('SHOCK_LOBSTER_1')),
  };
  await scan(server);
  const library = await openLibrary(server, 'game');
  await expect(library).toContainText('ucity');
  await expect(library).toContainText('shocklobster');
  await nowExpected({ games, saves: {} });
});
