// The user's picture: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { avatarSrc } from '../lib/avatar.js';

const own = 'data:image/webp;base64,UklGRg==';
const login = 'https://pictures.example/ada.jpg';

test('their own picture (Your settings) wins over the login\'s', () => {
  assert.equal(avatarSrc({ avatar: own }, { picture: login }), own);
});

test('without one of their own, the login\'s picture', () => {
  assert.equal(avatarSrc({}, { picture: login }), login);
  assert.equal(avatarSrc(null, { picture: login }), login);
});

test('neither: none, and the initial icon is drawn', () => {
  assert.equal(avatarSrc({}, {}), null);
  assert.equal(avatarSrc(undefined, undefined), null);
  assert.equal(avatarSrc({}, null), null);
});

test('only an image data: URL of their own, only an https one from the login', () => {
  for (const bad of ['javascript:alert(1)', 'data:text/html;base64,PGI+', 'https://x.example/a.png', 42]) {
    assert.equal(avatarSrc({ avatar: bad }, {}), null, String(bad));
  }
  for (const bad of ['http://pictures.example/a.jpg', 'javascript:alert(1)', own, '//pictures.example/a.jpg', 7]) {
    assert.equal(avatarSrc({}, { picture: bad }), null, String(bad));
  }
  // A bad one of their own doesn't hide the login's.
  assert.equal(avatarSrc({ avatar: 'javascript:alert(1)' }, { picture: login }), login);
});
