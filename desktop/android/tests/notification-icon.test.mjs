// The notifications' small icon: Android paints it in one colour by its
// shape alone, so the app's own, a full square, would be a blank one.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (at) => readFileSync(new URL(at, import.meta.url), 'utf8');
const MAIN = '../android/src/main';

test('every notification has the icon made for one', () => {
  for (const service of ['ServingService', 'PlayingService']) {
    const code = read(`${MAIN}/java/io/github/palantarr/android/${service}.kt`);
    assert.deepEqual(code.match(/setSmallIcon\([^)]*\)/g), ['setSmallIcon(R.drawable.palantarr_notification)'], service);
  }
});

test("it's the globe's shape, white alone, as assets/icons.sh makes it", () => {
  const icon = read(`${MAIN}/res/drawable/palantarr_notification.xml`);
  const eye = read('../../../assets/logo-orb.svg').match(/<clipPath id="eyeclip"><path d="([^"]+)"/)[1];
  assert.ok(icon.includes(eye), 'the eye is the logo\'s: run ./assets/icons.sh');
  assert.deepEqual([...new Set(icon.match(/fillColor="[^"]+"/g))], ['fillColor="#FFFFFFFF"']);
});
