// The games of the scenario: the repository's own open ones.
import { openZip } from '../../../crates/zip-js/zip.js';
import { fixture } from '../scenario/fixtures.mjs';

export { fixture };

/** The one game in the zip that's the live tests' fixture `name`. */
export async function zipped(name) {
  const archive = openZip(new Uint8Array(await fixture(name)));
  const game = archive.entries.find((e) => /\.gbc?$/.test(e.name));
  return Buffer.from(await archive.readEntry(game));
}
