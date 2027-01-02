// "Get the app": this server's own app files, this device's first. With
// `?demo=1` a sample, whose files aren't there to download.

import { qrSvg } from '../invite/qr.js';
import { arranged, fetched, fileUrl, listed, platformOf, sizeOf, unasked } from './apps.js';

const at = (id) => document.getElementById(id);
const demo = new URLSearchParams(location.search).has('demo');
const LISTING = demo ? 'demo.json' : 'files.json';
const FETCHED = 'clients.json';
/** How often the apps being fetched are asked after. */
const EVERY = 3000;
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
    link.href = fileUrl(file);
    link.setAttribute('download', '');
  }
  return make('div', 'file', link, make('p', 'muted', what), make('p', 'checksum', 'SHA-256 ', make('code', '', file.sha256)));
}

function platformShown(p) {
  const head = make('h2', '', p.here ? `${p.name}: this device` : p.name);
  const said = p.said ? [make('p', '', p.said)] : [];
  if (p.missing) said.push(make('p', '', p.missing.text), ...(p.missing.admin ? [make('p', 'muted', p.missing.admin)] : []));
  if (!p.files.length) return make('section', '', head, ...said);
  const steps = make('ol', '', ...p.steps.map((s) => make('li', '', s)));
  const files = p.files.map((f, i) => fileShown(f, { ...p, here: p.here && i === 0 }, p.files.length === 1));
  const section = make('section', '', head, ...said, ...files, steps);
  section.dataset.platform = p.platform;
  return section;
}

/** `text`, and a button asking again, above `beside`. */
function askAgain(text, label, role, ...beside) {
  const again = make('button', 'button', label);
  again.type = 'button';
  again.addEventListener('click', show);
  const said = make('p', '', text);
  said.setAttribute('role', role);
  at('apps').replaceChildren(said, again, ...beside);
}

/** What `url` answers; `none` from a host of plain files alone, which has no
 *  such listing. */
async function told(url, none) {
  const answer = await fetch(url, { cache: 'no-cache' });
  if (answer.status === 404) return none;
  if (!answer.ok) throw new Error(`the server answered ${answer.status}`);
  return answer.json();
}

async function show() {
  at('apps').replaceChildren(make('p', 'muted', "Looking up this server's app files…"));
  await shown();
}

/** The files as they are now, and again while the server fetches any. */
async function shown() {
  try {
    const none = { clients: [] };
    let failed = null;
    const [listing, clients] = await Promise.all([told(LISTING, { files: [] }), demo ? none : told(FETCHED, none).catch((err) => { failed = err; })]);
    if (listing.checking) {
      askAgain("This server's app files are being checked, as it has just started. They're here in a minute or so.", 'Retry', 'status');
      return;
    }
    const files = listed(listing);
    const theirs = failed ? unasked() : fetched(clients);
    const drawn = () => arranged(files, platformOf(navigator), location.host, location.protocol, theirs).map(platformShown);
    if (failed) {
      // The files put there are still offered.
      console.error("The apps the server fetches weren't listed", failed);
      askAgain(`Couldn't ask this server for the apps it fetches: ${failed.message}.`, 'Try again', 'alert', ...drawn());
      return;
    }
    const now = JSON.stringify([listing, clients]);
    // Drawn again only when it's changed: a link held or focused stays.
    if (at('apps').dataset.now !== now || !at('apps').querySelector('section')) {
      at('apps').replaceChildren(...drawn());
      at('apps').dataset.now = now;
    }
    if (Object.values(theirs).some((t) => t.going)) setTimeout(shown, EVERY);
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
