// How the docs' and the plugin listings' pictures are taken, whichever lane
// takes them: the static demo's (capture.mjs), or a scenario's stack
// (tests/e2e/*/pictures.spec.mjs).
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { grown, still } from '@palantarr/e2e/still';

export { settled } from '@palantarr/e2e';

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
/** The docs' pictures, and the plugin listings'. */
export const SHOTS = path.join(REPO, 'docs/assets/screenshots');
export const REGISTRY_SHOTS = path.join(REPO, 'registry/screenshots');

/** What every picture is taken at. */
export const TAKEN_AT = { viewport: { width: 1920, height: 1080 }, colorScheme: 'dark' };

export async function shoot(page, name, dir = SHOTS) {
  const dest = path.join(dir, `${name}.png`);
  if (dir === REGISTRY_SHOTS) {
    await still(page, dest);
  } else {
    await grown(page);
    await page.screenshot({ path: dest });
  }
  return dest;
}
