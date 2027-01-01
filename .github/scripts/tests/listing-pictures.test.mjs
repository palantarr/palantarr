// A plugin with a screen, a widget or a library has a picture of it in the
// index.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { missing, pictured, shows } from '../listing-pictures.mjs';

const index = `plugins:
  - id: shelf
    screenshots:
      - src: screenshots/shelf-view.png
        caption: Books, by author
        kind: view
      - src: screenshots/shelf-settings.png
        caption: Its settings
    versions:
      - version: main
  - id: queue
    screenshots:
      - src: screenshots/queue-widget.png
        caption: What's downloading
        kind: widget
  - id: plain
    versions:
      - version: main
`;

test('a screen, a library and a widget are shown; a panel, a search or a setting is not asked for', () => {
  assert.deepEqual(shows({ views: [{ id: 'a' }] }), ['view']);
  assert.deepEqual(shows({ offers: [{ capability: 'library' }, { capability: 'search' }] }), ['view']);
  assert.deepEqual(shows({ views: [{ id: 'a' }], fills: [{ slot: 'home.widget' }, { slot: 'item.panel' }] }), ['view', 'widget']);
  assert.deepEqual(shows({ offers: [{ capability: 'search' }], fills: [{ slot: 'item.panel' }], settings: [{}] }), []);
});

test("an entry's pictures are known by their kind, one of its settings by none", () => {
  assert.deepEqual([...pictured(index)], [['shelf', ['view']], ['queue', ['widget']], ['plain', []]]);
});

test('what a listed plugin shows and has no picture of is missing; one that is not listed is not asked', () => {
  const manifests = {
    shelf: { manifest: { offers: [{ capability: 'library' }], fills: [{ slot: 'home.widget' }] } },
    queue: { manifest: { fills: [{ slot: 'home.widget' }] } },
    plain: { manifest: { views: [{ id: 'a' }] } },
    unlisted: { manifest: { views: [{ id: 'a' }] } },
  };
  assert.deepEqual(missing(index, manifests), [{ path: 'shelf', text: 'widget' }, { path: 'plain', text: 'view' }]);
});
