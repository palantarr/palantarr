// What the app trusts on Android: as the device does, the authorities its
// owner installed on it too. Without a word of it, Android gives an app the
// system's alone, and a server at home signed by its owner's is refused.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const config = readFileSync(new URL('../android/src/main/res/xml/palantarr_network_security.xml', import.meta.url), 'utf8');

test('the authorities the system has and those installed on the device are trusted', () => {
  const base = config.match(/<base-config[\s\S]*?<\/base-config>/)?.[0] ?? '';
  const trusted = [...base.matchAll(/<certificates src="([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(trusted.sort(), ['system', 'user']);
  assert.doesNotMatch(config, /overridePins="true"/);
});
