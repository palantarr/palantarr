// The media server back: what was filed while it was gone it finds when it
// next looks through its libraries, and whoever runs it has it look now. No
// one tells it: palantarr says a title arrived for its own managers only.
import { look, ready } from '../scenario/jellyfin.mjs';
import { expect, expected, test } from './steps.mjs';

test('the media server looks through its libraries', async () => {
  await expect.poll(ready, { message: 'Jellyfin', timeout: 120_000 }).toBe(true);
  await look((await expected()).key);
});
