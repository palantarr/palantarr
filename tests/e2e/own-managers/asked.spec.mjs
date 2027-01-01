// A film asked for and not approved yet: its manager goes next.
import { request, test, titleOf } from './steps.mjs';

test('a film waits for an admin', async ({ viewer }) => {
  const film = titleOf('tears');
  await request(viewer, film.type, film);
});
