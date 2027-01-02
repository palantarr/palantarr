// The app's setup, asked when it first starts (and again from Settings →
// This device): connect to a server, or make this device one. One question
// a screen, the likely answer first and focused, Back always there; the
// same by touch, keyboard and pad. Each step is an address of its own
// (`#setup/<step>`), so a phone's Back goes back one.

import { openExternal, openHome, openServer } from './api.js';
import { trustFor, uncheckedNotice } from './certificate.js';
import { beginAgain, canTrust, chooseDevice, signInTo, startAgain, useLocal } from './device.js';
import { takenPanel } from './taken.js';
import { el } from './el.js';
import { applyLarge, chooseLarge, isLarge, largeChoice } from './large.js';
import { CERTIFICATE_STEPS, certificateProblem, trustedHow } from './setup-certificate.js';
import { PROBLEMS, findServer, readAddress } from './setup-find.js';
import { afterServer, before, choice, first, keep, left, start } from './setup-flow.js';
import { answer, aside, goOnInTheOpen, say, warn, working } from './setup-parts.js';
import { cameraProblem, canScan, scan } from './setup-scan.js';
import { forItsAdmin } from './sign-in.js';
import { qrSvg } from '../invite/qr.js';

const HASH = '#setup/';

/** The setup shown: what it draws in, the device it's for, its answers, and
 *  the `name` the app goes by. */
class Setup {
  constructor(root, device, name) {
    this.root = root;
    this.device = device;
    this.name = name;
    this.state = start();
    /** Stops what the step shown has running (the camera). */
    this.stop = null;
    /** Counts the steps drawn: what answers late is for one left. */
    this.drawn = 0;
  }

  // --- Moving about ---

  open(state) {
    this.state = state;
    window.addEventListener('hashchange', () => this.moved());
    history.replaceState(null, '', HASH + state.step);
    this.draw();
  }

  /** On to `step`, with `answers` added; `instead` of the one shown, for one
   *  that went on by itself (Back would only go on again). */
  go(step, answers = {}, { instead = false } = {}) {
    Object.assign(this.state, answers, { step });
    keep(this.state);
    if (instead) history.replaceState(null, '', HASH + step);
    else history.pushState(null, '', HASH + step);
    this.draw();
  }

  /** The address changed under it: the device's own Back. */
  moved() {
    const step = location.hash.startsWith(HASH) ? location.hash.slice(HASH.length) : '';
    if (!STEPS[step] || step === this.state.step || this.state.step === 'saving' || this.state.step === 'done') return;
    this.state.step = step;
    keep(this.state);
    this.draw();
  }

  back() {
    const to = before(this.state.step, this.device, this.state);
    if (!to) return this.leave();
    Object.assign(this.state, { step: to });
    keep(this.state);
    history.replaceState(null, '', HASH + to);
    return this.draw();
  }

  /** Out of setup, nothing changed: for a device already set up. */
  leave() {
    keep(null);
    openHome();
  }

  // --- Drawing ---

  draw() {
    if (this.stop) this.stop();
    this.stop = null;
    this.drawn += 1;
    const { title, body, back = true } = STEPS[this.state.step](this);
    const canLeave = before(this.state.step, this.device, this.state) || this.device.mode;
    const page = el('section', { class: 'setup', 'data-region': 'card', 'aria-labelledby': 'setup-title' }, [
      el('h1', { id: 'setup-title', tabindex: '-1' }, title),
      ...body.filter(Boolean),
      back && canLeave ? el('button', { class: 'btn btn-ghost setup-back', type: 'button', onclick: () => this.back() }, '‹ Back') : null,
    ]);
    this.root.replaceChildren(page);
    (page.querySelector('[autofocus]') || page.querySelector('#setup-title')).focus();
  }

  /** Finds the server at `text`, saying so in `line`, then on to it or to
   *  what's wrong. */
  async look(text, line, options) {
    const here = this.whileHere();
    const at = readAddress(text);
    const trust = trustFor(text, this.state, this.device);
    line.replaceChildren(working(at ? `Looking for ${at.host}…` : 'Looking…'));
    try {
      const found = await findServer(text, { trust, ...options });
      here(() => this.go(found.problem ? 'problem' : 'server', { address: text, server: null, profile: null, problem: null, shown: null, open: null, trust, ...found }))();
    } catch (err) {
      console.error('Setup: looking for the server failed', err);
      here(() => line.replaceChildren(warn(`The app couldn't look: ${err.message}. Try again.`)))();
    }
  }

  /** A function that runs what it's given only while this step is still the
   *  one shown. */
  whileHere() {
    const at = this.drawn;
    return (run) => (...args) => (at === this.drawn ? run(...args) : undefined);
  }
}

/** A server's address, its host plainest: what to compare with the one you
 *  were given. */
function addressShown(server) {
  const url = new URL(server);
  return el('p', { class: 'setup-address' }, [el('span', { class: 'muted' }, `${url.protocol}//`), el('b', {}, url.host)]);
}

// --- The steps ---

function welcome(setup) {
  const changing = !!setup.device.mode;
  return {
    title: changing ? 'Change what this device does' : `Welcome to ${setup.name}`,
    body: [
      say(changing ? nowIs(setup.device) : 'What you want to open may already be on a server someone runs.'),
      answer('Connect to a server', () => setup.go('address'), { likely: true, means: 'You have an address, a link or a code for it' }),
      answer('Use this device on its own', () => setup.go('serve'), { means: 'No server anywhere else: this device is the server' }),
    ],
  };
}

const nowIs = (device) => (device.mode === 'server' ? 'Now it is the server.' : `Now it connects to ${device.server}${device.keep_copy ? ', keeping a copy here' : ''}.`);

function serve(setup) {
  return {
    title: 'Use this device on its own?',
    body: [
      say(`Everything stays here: ${setup.name} runs in this app, and you add what it does (its plugins) yourself.`),
      aside("Other devices can't connect to it. You can change this later in Settings."),
      answer('Yes, use this device', () => setup.go('saving', { serve: true }), { likely: true }),
      answer('No, connect to a server', () => setup.go('address')),
    ],
  };
}

function address(setup) {
  const input = el('input', {
    type: 'text', inputmode: 'url', autocapitalize: 'none', autocomplete: 'off', spellcheck: 'false', class: 'field-input', autofocus: '',
    'aria-label': "The server's address or an invite link", placeholder: 'palantarr.example.com', value: setup.state.address || setup.device.server || '',
  });
  const line = el('div', { class: 'setup-line' });
  const next = () => {
    if (!input.value.trim()) {
      line.replaceChildren(warn('Type the address first.'));
      input.focus();
      return;
    }
    setup.look(input.value, line);
  };
  input.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    // Else the same press answers the next screen, focused by then.
    e.preventDefault();
    next();
  });
  return {
    title: "What's the server's address?",
    body: [
      say('Type it, or paste an invite link. Whoever runs the server can tell you.'),
      input,
      line,
      answer('Next', next, { main: true }),
      canScan() ? answer('Scan a code', () => setup.go('scan', { address: input.value }), { means: 'Point the camera at the invite on another screen' }) : null,
      canTrust() ? el('details', {}, [
        el('summary', {}, 'Advanced'),
        answer('It has a certificate of its own', () => {
          if (!readAddress(input.value)) { next(); return; }
          setup.go('certificate', { address: input.value, problem: null, shown: null, trust: trustFor(input.value, setup.state, setup.device) });
        }, { means: "For a server whose certificate this device doesn't trust" }),
      ]) : null,
    ],
  };
}

function scanStep(setup) {
  const video = el('video', { class: 'setup-camera', playsinline: '', 'aria-label': "The camera's picture" });
  video.muted = true;
  const line = el('div', { class: 'setup-line' }, working('Starting the camera…'));
  const here = setup.whileHere();
  const read = (text) => {
    if (!readAddress(text)) {
      line.replaceChildren(el('p', { class: 'setup-problem', role: 'alert' }, "That code isn't a server's. Look for the one on the invite."));
      return false;
    }
    setup.look(text, line);
    return true;
  };
  scan(video, here(read)).then((stop) => {
    // Left while it started: off again.
    if (!video.isConnected) return stop();
    setup.stop = stop;
    if (line.querySelector('.setup-working')) line.replaceChildren(aside('Hold the code inside the picture.'));
    return undefined;
  }, here((err) => {
    console.warn('Setup: the camera', err);
    video.remove();
    line.replaceChildren(el('p', { class: 'setup-problem', role: 'alert' }, cameraProblem(err)));
  }));
  return {
    title: 'Scan the code',
    body: [video, line, answer('Type the address instead', () => setup.back(), { likely: true })],
  };
}

function problem(setup) {
  if (setup.state.problem === 'certificate') return certificateProblem(setup);
  const { problem: kind, host, address: typed } = setup.state;
  const p = PROBLEMS[kind] || PROBLEMS.nothing;
  const line = el('div', { class: 'setup-line' });
  const again = () => setup.look(typed, line);
  const anyway = () => setup.look(typed, line, { plain: true });
  return {
    title: p.title,
    body: [
      say(p.what(host)),
      say(p.todo),
      line,
      answer('Change the address', () => setup.back(), { likely: true }),
      kind === 'not-an-address' ? null : answer('Try again', again),
      p.asks ? goOnInTheOpen(host, anyway) : null,
    ],
  };
}

function server(setup) {
  const { server: at, profile, sure, plain, trust } = setup.state;
  return {
    title: 'Is this your server?',
    body: [
      addressShown(at),
      say("Check it's the address you were given: you may be asked to sign in there."),
      sure ? null : el('p', { class: 'setup-problem' }, "It wants you to sign in before it says what it is, so this app can't tell that it's the right one."),
      ...trustedHow(trust, new URL(at).host),
      plain ? el('p', { class: 'setup-problem' }, "The connection isn't encrypted: anyone on the way, or on the same network, could read what you send, a password too.") : null,
      profile ? aside(`The invite opens \u201c${profile}\u201d.`) : null,
      answer('Yes, connect', () => setup.go(afterServer(setup.device), { serve: false, copy: false }), { likely: true }),
      answer('No, change it', () => setup.back()),
    ],
  };
}

function signIn(setup) {
  const at = setup.state.server;
  const line = el('div', { class: 'setup-line' }, working(`Asking ${new URL(at).host} whether it has a login…`));
  const here = setup.whileHere();
  let shown = null;
  signInTo(at, setup.state.trust, (login) => {
    if (!line.isConnected) return false;
    if (shown !== login.code) {
      shown = login.code;
      line.replaceChildren(...codeShown(login));
      line.querySelector('button').focus();
    }
    return true;
  }).then((done) => { if (done) here(() => setup.go('copy', {}, { instead: true }))(); }, here((err) => {
    if (err.notOffered) { setup.go('own-page', {}, { instead: true }); return; }
    console.error(`Setup: couldn't sign in to ${at}`, err);
    line.replaceChildren(
      el('p', { class: 'setup-problem', role: 'alert' }, `You're not signed in: ${err.message}.`),
      answer('Try again', () => setup.draw(), { likely: true }),
      answer('Go on without a copy', () => setup.go('saving', { serve: false, copy: false }), { means: "Sign in on the server's own page instead. It won't work offline" }),
    );
    line.querySelector('button').focus();
  }));
  return { title: 'Sign in', body: [line] };
}

/** A server only its own page signs people in to: that page then, and no
 *  copy. */
function ownPage(setup) {
  const { host } = new URL(setup.state.server);
  return {
    title: 'Sign in on its own page',
    body: [
      say(`${host} signs you in on its own page, which opens next.`),
      aside("It isn't set up to let the app sign in by itself, so no copy can be kept on this device: it opens only while the server can be reached."),
      answer('Go on', () => setup.go('saving', { serve: false, copy: false }), { likely: true }),
      forItsAdmin(),
    ],
  };
}

/** The code to approve and where: opened here, or on a phone by its QR. */
function codeShown({ code, page, link }) {
  return [
    say('Open this page, sign in, and check it shows the same code:'),
    el('p', { class: 'setup-address' }, el('b', {}, page.replace(/^https:\/\//, ''))),
    el('p', { class: 'setup-code', 'aria-label': `Code ${[...code].join(' ')}` }, code),
    answer('Open the page', () => openExternal(link), { likely: true }),
    el('details', {}, [el('summary', {}, 'Use your phone instead'), aside('Scan this with its camera:'), qrSvg(link, `The page to sign in on, ${page}`)]),
    working('Waiting for you there…'),
  ];
}

function copy(setup) {
  const yes = !!setup.device.suggests?.keep_copy;
  const answers = [
    answer('Yes, keep a copy', () => setup.go('saving', { serve: false, copy: true }), { likely: yes, means: 'It works without a connection, and where you got to follows you' }),
    answer('No, always use the server', () => setup.go('saving', { serve: false, copy: false }), { likely: !yes, means: "It takes no space here. The server's page may ask you to sign in" }),
  ];
  return {
    title: 'Keep a copy on this device?',
    body: [say('With a copy, what you keep on this device opens anywhere, on a train too.'), ...(yes ? answers : answers.reverse())],
  };
}

function saving(setup) {
  const wants = choice(setup.state);
  const line = el('div', { class: 'setup-line' }, working(wants.mode === 'server' ? 'Starting the server on this device…'
    : wants.keep_copy ? `Starting this device's copy of ${new URL(wants.server).host}…` : 'Saving…'));
  chooseDevice(wants).then((device) => {
    // The last step asks the copy how it goes.
    useLocal(device);
    setup.go('done', {}, { instead: true });
  }, (err) => {
    console.error('Setup: the app couldn\'t do it', err);
    line.replaceChildren(
      el('p', { class: 'setup-problem', role: 'alert' }, `That didn't work: ${err.message}.`),
      answer('Try again', () => setup.draw(), { likely: true }),
      answer('Start over', () => { setup.state = start(); setup.go(first(setup.device)); }),
    );
    line.querySelector('button').focus();
  });
  return { title: 'Nearly there', body: [line], back: false };
}

function done(setup) {
  const { serve: serving, copy: copied, profile, server: at, trust } = setup.state;
  const { suggests = {} } = setup.device;
  const large = el('input', { type: 'checkbox' });
  large.checked = isLarge(suggests.large);
  large.addEventListener('change', () => applyLarge(large.checked));
  const open = () => {
    if (large.checked || largeChoice()) chooseLarge(large.checked);
    keep(null);
    if (serving || copied) openHome(profile ? `#f/${profile}` : '#home');
    else openServer(at, { profile, large: large.checked, trust });
  };
  return {
    title: 'All set',
    back: false,
    body: [
      say(serving ? 'This device is the server.' : copied ? `Connected to ${new URL(at).host}. It's getting a copy ready, and you can start now.` : `Connected to ${new URL(at).host}.`),
      serving ? null : uncheckedNotice(trust, () => new URL(at).host),
      copied ? takenPanel() : null,
      copied && suggests.unmetered_only ? aside('It fetches by itself over Wi-Fi only, not mobile data. You can change that in Settings.') : null,
      el('label', { class: 'setup-choice' }, [large, el('span', {}, 'Larger text and buttons on this device')]),
      answer('Open it', open, { likely: true }),
    ],
  };
}

const STEPS = { welcome, serve, address, scan: scanStep, problem, ...CERTIFICATE_STEPS, server, 'sign-in': signIn, 'own-page': ownPage, copy, saving, done };

/** Shows setup in `root` for `device` (readDevice), taken up where it was
 *  left. */
export function showSetup(root, device, name) {
  document.body.classList.add('setting-up');
  if (device.suggests?.large) applyLarge(true);
  const at = left();
  // Only a device that was set up has finished.
  const resumed = at && (at.step !== 'done' || device.mode) ? at : null;
  new Setup(root, device, name).open(resumed || { ...start(), step: first(device) });
}

/** Whether setup was just finished and its last screen not yet left. */
export const finishing = () => left()?.step === 'done';

/** `title` and `body` alone in `root`, the likely answer focused. */
function showAlone(root, title, body) {
  document.body.classList.add('setting-up');
  const page = el('section', { class: 'setup', 'data-region': 'card' }, [el('h1', {}, title), ...body.filter(Boolean)]);
  root.replaceChildren(page);
  page.querySelector('[autofocus]')?.focus();
}

/** A device already set up that can't start as it is (`why`): try again
 *  (its own server is started again), set it up anew, or begin again from
 *  data another version made. */
export function showTrouble(root, device, name, why) {
  const change = () => { keep(null); showSetup(root, device, name); };
  const runsOne = device && !device.local && (device.mode === 'server' || device.keep_copy);
  const again = async () => {
    if (!runsOne) return openHome();
    showAlone(root, 'Trying again', [working('Starting palantarr on this device…')]);
    try {
      const now = await startAgain();
      return now.local ? openHome() : showTrouble(root, now, name, now.problem || why);
    } catch (err) {
      console.error('The device\'s server wasn\'t started again', err);
      return showTrouble(root, device, name, `The app couldn't try again: ${err.message}`);
    }
  };
  showAlone(root, "It didn't open", [
    el('p', { class: 'setup-problem', role: 'alert' }, why),
    answer('Try again', again, { likely: true }),
    device?.begins_again ? answer('Begin again', () => askToBegin(root, device, name, why), { means: 'The old data is moved aside, not deleted' }) : null,
    device ? answer('Change the server', change) : null,
  ]);
}

/** Whether to begin again, and what that means; then where the old data is. */
function askToBegin(root, device, name, why) {
  const begin = async () => {
    showAlone(root, 'Beginning again', [working('Moving the old data aside, and starting…')]);
    try {
      const now = await beginAgain();
      const went = `The old data is in ${now.set_aside}. Nothing here uses it.`;
      if (!now.local) return showTrouble(root, now, name, `${now.problem} ${went}`);
      return showAlone(root, 'Begun again', [say(went), answer('Open it', () => openHome(), { likely: true })]);
    } catch (err) {
      console.error('The old data wasn\'t moved aside', err);
      return showTrouble(root, device, name, `The app couldn't begin again: ${err.message}`);
    }
  };
  showAlone(root, 'Begin again?', [
    say('The old data is moved to a folder of its own on this device, not deleted, and palantarr here starts with none.'),
    say("Its settings, the plugins added on it and what you've done in it start over. What hasn't reached another server yet isn't sent."),
    aside('How this device is set up, and titles kept offline, stay.'),
    answer('No, go back', () => showTrouble(root, device, name, why), { likely: true }),
    answer('Yes, begin again', begin),
  ]);
}
