// An invite's page: the server's address, the way in here, and the link for
// the app, to copy or as a code to scan.

import { qrSvg } from './qr.js';

const at = (id) => document.getElementById(id);
const profile = location.pathname.replace(/\/+$/, '').split('/').pop();
const link = `${location.origin}/invite/${profile}`;

at('server').textContent = location.host;
// A path: a login brings them back to one, and is never told of a #.
at('here').href = `/f/${profile}/`;
at('code').replaceChildren(qrSvg(link, 'This invite, to scan with the app') || 'This link is too long for a code: copy it instead.');
at('copy').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(link);
    at('copied').textContent = 'Copied.';
  } catch (err) {
    console.warn('The link wasn\'t copied', err);
    at('copied').textContent = `This browser didn't allow it. Copy it from here: ${link}`;
  }
});
