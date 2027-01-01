// "Get the app": this server's own app files, this device's first. With
// `?demo=1` a sample, whose files aren't there to download.

import { qrSvg } from '../invite/qr.js';
import { arranged, fileUrl, listed, platformOf, sizeOf } from './apps.js';

const at = (id) => document.getElementById(id);
const demo = new URLSearchParams(location.search).has('demo');
const LISTING = demo ? 'demo.json' : 'files.json';
const ARCH = { arm64: 'ARM, 64-bit', x86_64: 'Intel or AMD, 64-bit' };

/** An element: its class, and what's in it (text never read as HTML). */
function make(tag, className, ...inside) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...inside);
  return node;
}

/** One file: its download, what it is, and its checksum. */
function fileShown(file, { name, here }, only) {
  const what = [file.version && `version ${file.version}`, ARCH[file.arch], sizeOf(file.size)].filter(Boolean).join(', ');
  const label = `Download for ${name}${only || !ARCH[file.arch] ? '' : ` (${ARCH[file.arch]})`}`;
  let link = make('p', 'muted', 'A sample: there is nothing to download here.');
  if (!demo) {
    link = make('a', here ? 'button primary' : 'button', label);
    link.href = fileUrl(file.file);
    link.setAttribute('download', '');
  }
  return make('div', 'file', link, make('p', 'muted', what), make('p', 'checksum', 'SHA-256 ', make('code', '', file.sha256)));
}

function platformShown(p) {
  const head = make('h2', '', p.here ? `${p.name}: this device` : p.name);
  if (p.missing) return make('section', '', head, make('p', '', p.missing));
  const steps = make('ol', '', ...p.steps.map((s) => make('li', '', s)));
  const files = p.files.map((f, i) => fileShown(f, { ...p, here: p.here && i === 0 }, p.files.length === 1));
  const section = make('section', '', head, ...files, steps);
  section.dataset.platform = p.platform;
  return section;
}

/** `text`, and a button asking again. */
function askAgain(text, label, role) {
  const again = make('button', 'button', label);
  again.type = 'button';
  again.addEventListener('click', show);
  const said = make('p', '', text);
  said.setAttribute('role', role);
  at('apps').replaceChildren(said, again);
}

async function show() {
  at('apps').replaceChildren(make('p', 'muted', "Looking up this server's app files…"));
  try {
    const answer = await fetch(LISTING, { cache: 'no-cache' });
    // A host of plain files alone has no listing: no files, then.
    if (!answer.ok && answer.status !== 404) throw new Error(`the server answered ${answer.status}`);
    const listing = answer.ok ? await answer.json() : { files: [] };
    if (listing.checking) {
      askAgain("This server's app files are being checked, as it has just started. They're here in a minute or so.", 'Retry', 'status');
      return;
    }
    const files = listed(listing);
    at('apps').replaceChildren(...arranged(files, platformOf(navigator), location.host, location.protocol).map(platformShown));
  } catch (err) {
    console.error("The app files weren't listed", err);
    askAgain(`Couldn't look up the app files: ${err.message}.`, 'Try again', 'alert');
  }
}

at('server').textContent = location.host;
if (!['android', 'ios'].includes(platformOf(navigator))) {
  const code = qrSvg(location.origin + location.pathname, 'This page, to scan with a phone');
  if (code) {
    at('code').replaceChildren(code);
    at('phone').hidden = false;
  }
}
show();
