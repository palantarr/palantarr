// Every screen draws art by `picture` (web/lib/el.js), which has one answer
// for one that doesn't load: what's shown instead, and a line in the console.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
/** Images that aren't art, or whose failing is handled as it must be there. */
const OTHERS = [
  ['web/app.js', "id: 'brand-logo'", "the app's logo"],
  ['web/lib/portal.js', 'src: logoSrc', "the app's logo"],
  ['web/lib/menu.js', "class: 'user-avatar'", "a user's picture, its initials instead"],
  ['web/lib/settings.js', 'const preview = ', 'a logo being chosen, previewed'],
  ['plugins/palantarr-player/ui/player.js', "srtMod.audioArtwork(ctx) || ''", 'an address made whole, never shown'],
  ['plugins/palantarr-reader/ui/reader.js', "class: 'reader-page-img'", "a page: failing is the page's, with a Retry"],
  ['plugins/palantarr-reader/ui/reader.js', "document.createElement('img')", "a book's own pages"],
];
/** A media type's icon, inline in what its plugin declares. */
const ICON = /^el\('img', \{ class: 'type-icon'/;

const scripts = (dir) => readdirSync(path.join(root, dir), { withFileTypes: true, recursive: true })
  .filter((f) => f.isFile() && f.name.endsWith('.js'))
  .map((f) => path.relative(root, path.join(f.parentPath, f.name)).replaceAll('\\', '/'))
  .filter((f) => !f.includes('/vendor/'));

test('art is drawn by picture, wherever it is', () => {
  const uis = readdirSync(path.join(root, 'plugins')).map((p) => `plugins/${p}/ui`).filter((ui) => {
    try { return readdirSync(path.join(root, ui)).length > 0; } catch { return false; }
  });
  const used = new Set();
  const found = ['web/app.js', ...scripts('web/lib'), ...uis.flatMap(scripts)].flatMap((file) => {
    const text = readFileSync(path.join(root, file), 'utf8');
    return [...text.matchAll(/el\(['"]img['"]|createElement\(['"]img['"]\)|new Image\(/g)].flatMap(({ index }) => {
      const drawn = text.slice(index, index + 160);
      const around = text.slice(text.lastIndexOf('\n', index), index + 160);
      const other = OTHERS.find(([of, says]) => of === file && around.includes(says));
      if (other) used.add(other);
      return other || ICON.test(drawn) ? [] : [`${file}:${text.slice(0, index).split('\n').length}: ${drawn.split('\n')[0]}`];
    });
  });
  assert.deepEqual(found, [], 'draw it by picture (the host API has it)');
  assert.deepEqual(OTHERS.filter((o) => !used.has(o)), [], 'an exception nothing needs');
});
