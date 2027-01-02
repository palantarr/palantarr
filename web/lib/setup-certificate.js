// Setup's steps for a server whose certificate the device doesn't trust: what
// it showed, and three ways to take it, each saying what it means before the
// yes. Least is asked first: an authority's word, then the one certificate,
// then nothing checked.

import { certificateCard, changed, trusts, uncheckedNotice, withAuthority, withExactly } from './certificate.js';
import { canTrust, readAuthority } from './device.js';
import { el } from './el.js';
import { PROBLEMS, readAddress } from './setup-find.js';
import { answer, aside, goOnInTheOpen, say, warn, working } from './setup-parts.js';

/** More than any certificate's file is. */
const FILE_MAX = 256 * 1024;

const hostIn = (setup) => readAddress(setup.state.address)?.host || setup.state.host || '';

/** On with `trust`: the server's looked for again. */
function goOn(setup, line, trust) {
  setup.state.trust = trust;
  setup.look(setup.state.address, line);
}

/** Its certificate isn't right: why, what it showed, and what to do. */
export function certificateProblem(setup) {
  const { trust, shown, address, open } = setup.state;
  const p = PROBLEMS.certificate;
  const host = shown?.host || setup.state.host;
  const line = el('div', { class: 'setup-line' });
  const other = changed(trust, shown);
  const elsewhere = shown && shown.host !== setup.state.host;
  return {
    title: other ? 'Its certificate changed' : p.title,
    body: [
      say(other ? `${host} shows another certificate than the one you trusted. It may have been renewed, or something else may be posing as it.`
        : elsewhere ? `You sign in at ${host}, and it can't prove it's really itself.` : p.what(host)),
      trust?.authority && !other ? say("It isn't signed by the authority you gave, isn't for this address, or has run out.") : null,
      say(other ? 'Ask whoever runs the server whether they changed it before you trust this one.' : p.todo),
      shown ? certificateCard(shown) : null,
      line,
      answer('Change the address', () => setup.back(), { likely: true }),
      answer('Try again', () => setup.look(address, line)),
      canTrust() ? answer('Trust it another way', () => setup.go('certificate'), { means: 'If whoever runs the server signed its certificate themselves' }) : null,
      open ? goOnInTheOpen(host, () => setup.look(address, line, { plain: true })) : null,
    ],
  };
}

/** The ways to trust it. */
function certificate(setup) {
  const { shown, trust } = setup.state;
  const host = hostIn(setup);
  const line = el('div', { class: 'setup-line' });
  return {
    title: 'Trust its own certificate?',
    body: [
      say(`What you choose is for ${host} and its sign-in page only. What this device trusts already is always taken.`),
      line,
      answer("Give its authority's certificate", () => setup.go('authority'), { likely: true, means: 'Best: it goes on working as the server renews its own' }),
      shown ? answer('Trust exactly the one it shows', () => setup.go('exactly'), { means: 'You are asked again whenever it changes' })
        : aside('If this device refuses the certificate it shows, you can also trust exactly that one.'),
      trust?.unchecked ? null : answer('Check nothing', () => setup.go('unchecked'), { means: 'Not safe: anyone on the way can pose as the server' }),
      trusts(trust) ? answer('Check it as this device does', () => goOn(setup, line, {}), { means: 'Forgets what you trusted for this server' }) : null,
    ],
  };
}

/** An authority's certificate, from a file or pasted; shown before the yes. */
function authority(setup) {
  const line = el('div', { class: 'setup-line' });
  const text = el('textarea', { class: 'field-input', rows: '4', spellcheck: 'false', autocomplete: 'off', 'aria-label': "The authority's certificate", placeholder: '-----BEGIN CERTIFICATE-----' });
  const file = el('input', { type: 'file', hidden: true });
  const here = setup.whileHere();
  const read = async (bytes) => {
    line.replaceChildren(working('Reading the certificate…'));
    try {
      const given = await readAuthority(bytes);
      here(() => agree(setup, line, given))();
    } catch (err) {
      console.error('Setup: that is no authority\'s certificate', err);
      here(() => line.replaceChildren(warn(`It can't be used: ${err.message}.`)))();
    }
  };
  file.addEventListener('change', async () => {
    const [chosen] = file.files;
    file.value = '';
    if (!chosen) return;
    if (chosen.size > FILE_MAX) { line.replaceChildren(warn("It can't be used: that's too large to be a certificate.")); return; }
    await read(new Uint8Array(await chosen.arrayBuffer()));
  });
  return {
    title: "Give its authority's certificate",
    body: [
      say("Whoever runs the server can give you it: the certificate of the authority that signs the server's, not the server's own. It's no secret."),
      answer('Choose a file', () => file.click(), { likely: true }),
      file,
      aside('Or paste its text:'),
      text,
      answer('Read it', () => (text.value.trim() ? read(new TextEncoder().encode(text.value)) : line.replaceChildren(warn('Paste the certificate first.')))),
      line,
    ],
  };
}

function agree(setup, line, given) {
  line.replaceChildren(
    certificateCard(given),
    warn(`Whoever holds this authority's key can pose as ${hostIn(setup)} to this app. Trust it only if it's the one you were given.`),
    answer('Trust this authority', () => goOn(setup, line, withAuthority(setup.state.trust, given.pem)), { main: true }),
  );
  line.scrollIntoView({ block: 'nearest' });
  line.querySelector('button').focus();
}

function exactly(setup) {
  const { shown, trust } = setup.state;
  const line = el('div', { class: 'setup-line' });
  // Left at another address: nothing shown to trust.
  if (!shown) return { title: 'Trust exactly this certificate?', body: [say('The server showed none yet.')] };
  return {
    title: 'Trust exactly this certificate?',
    body: [
      certificateCard(shown),
      warn(`If something is posing as ${shown.host} now, this is its certificate. Compare the SHA-256 with what whoever runs the server tells you.`),
      line,
      answer("No, don't trust it", () => setup.back(), { likely: true }),
      answer('Yes, it is the same', () => goOn(setup, line, withExactly(trust, shown)), { means: 'When it shows another, you are asked again' }),
    ],
  };
}

function unchecked(setup) {
  const host = hostIn(setup);
  const line = el('div', { class: 'setup-line' });
  return {
    title: 'Check nothing?',
    body: [
      warn(`Anyone on the way between this device and ${host} can then pose as it: read what you send, your sign-in too, and change what you see. On a network that isn't yours, don't.`),
      say('A mark stays on the server for as long as this is on.'),
      line,
      answer('No, keep checking', () => setup.back(), { likely: true }),
      answer('Yes, check nothing', () => goOn(setup, line, { ...setup.state.trust, unchecked: true }), { means: 'Turn it off again under Advanced, by the address' }),
    ],
  };
}

export const CERTIFICATE_STEPS = { certificate, authority, exactly, unchecked };

/** How the server at `host` is trusted, where the user said how. */
export function trustedHow(trust, host) {
  if (trust?.unchecked) return [uncheckedNotice(trust, () => host)];
  return trusts(trust) ? [aside('You said to trust its own certificate, if this device doesn\'t.')] : [];
}
