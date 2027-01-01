// The player a session viewer opens in (`ViewerOpen::Session`): a plugin's
// picture and sound as they come, and the user's keys, pointer and gamepads
// back; where they got to, what the plugin lets them choose, and text and
// the clipboard, each by their own action. palantarr's own, the same for every plugin, run in the sandboxed
// frame like a plugin's screen (lib/frame.js sends it this file's text, so
// it imports nothing), whose policy lets it reach the app's own address by
// WebSocket and nothing else. The shell starts, keeps alive and ends the
// session for it (lib/sessions.js). What goes over the WebSocket is written
// down in docs/developing/plugins/sessions.md.

/** The WebSocket's subprotocol: the stream's version. */
export const PROTOCOL = 'palantarr.session.v1';

/** A binary message's header: its kind, its flags, two zeros and its time. */
const HEADER_BYTES = 12;
const PICTURE = 1;
const SOUND = 2;

/** The video codecs a hello names, best first, each tried by a codec string. */
const VIDEO = [
  ['h264', 'avc1.42E01F'], ['vp9', 'vp09.00.10.08'], ['av1', 'av01.0.04M.08'], ['h265', 'hvc1.1.6.L93.B0'], ['vp8', 'vp8'],
];

/** The pictures every browser shows, whatever the page's address. */
const IMAGES = ['webp', 'jpeg', 'png'];

/** How long after a lost connection each try to connect again is, in
 *  milliseconds; past the last, it's an error with Retry. */
const RECONNECT_MS = [0, 1000, 2000, 5000, 10000];

/** How far ahead sound is scheduled, and how far behind it may fall before
 *  it's dropped to catch up, in seconds. */
const SOUND_AHEAD = 0.04;
const SOUND_LATE = 0.3;

/** How long the screen's size is still before it's sent, in milliseconds. */
const SIZE_SETTLES_MS = 200;

/** How many pixels a wheel's line and page are. */
const WHEEL_PX = [1, 16, 800];

/** How often the place the user got to is kept, in milliseconds. */
const PLACE_EVERY_MS = 15000;

/** In full screen, how near the bottom edge the pointer brings the bar, in
 *  pixels, and how long the bar stays, in milliseconds. */
const BAR_NEAR_PX = 56;
const BAR_STAYS_MS = 3000;

/** The most text a message carries, in bytes (`SESSION_TEXT_MAX_BYTES`). */
export const TEXT_MAX_BYTES = 64 * 1024;

/** How long the plugin has to answer a copy: the browser lets the user's
 *  press copy for about as long. */
const COPIED_WITHIN_MS = 4000;

/** What a session takes of text and the clipboard until it says. */
const TAKES_NOTHING = { text: false, paste: false, copy: false };

/** A binary message, `{ kind, alone, time, data }`; null for one too short. */
export function parseFrame(buffer) {
  if (buffer.byteLength < HEADER_BYTES) return null;
  const view = new DataView(buffer);
  return {
    kind: view.getUint8(0),
    alone: (view.getUint8(1) & 1) === 1,
    time: Number(view.getBigUint64(4)),
    data: new Uint8Array(buffer, HEADER_BYTES),
  };
}

/** Where (`x`, `y`) is on a `picture` shown whole in the middle of `box`:
 *  0 to 1 each way, held to its edges. */
export function pointIn(box, picture, x, y) {
  const scale = Math.min(box.width / picture.width, box.height / picture.height);
  const part = (at, start, room, size) => Math.min(1, Math.max(0, (at - start - (room - size * scale) / 2) / (size * scale)));
  return { x: part(x, box.left, box.width, picture.width), y: part(y, box.top, box.height, picture.height) };
}

/** Whether a pointer at `y`, with `buttons` held, asks for the bar of a
 *  player in `box`: near its bottom edge, and dragging nothing there. */
export function asksForBar(box, y, buttons, touch = false) {
  return (touch || !buttons) && y >= box.bottom - BAR_NEAR_PX;
}

/** The first `most` gamepads of the browser's list (gaps in it), as sent:
 *  their buttons 0 to 1 and axes -1 to 1, to a hundredth. */
export function padStates(pads, most) {
  const round = (n) => Math.round(n * 100) / 100;
  return [...(pads || [])].filter((p) => p && p.connected).slice(0, most).map((p, index) => ({
    type: 'pad', index, buttons: p.buttons.map((b) => round(b.value)), axes: p.axes.map(round),
  }));
}

/** A saved place (`savedProgress`'s items) as a session is given it. */
export function placeFrom(items) {
  const kept = Array.isArray(items) && items[0];
  if (!kept) return null;
  return { position: kept.position ?? null, cursor: kept.cursor ?? null, finished: !!kept.finished };
}

/** Keeps the places a plugin says by `save(place)`, the newest every
 *  `every` ms and what's left on `flush()`; without a `save` (the last one
 *  couldn't be read), none. */
export class Places {
  constructor(save, every = PLACE_EVERY_MS) {
    Object.assign(this, { save, every, next: null, timer: null, saving: Promise.resolve() });
  }

  take({ position = null, cursor = null, finished = false }) {
    if (!this.save) return;
    this.next = { position, cursor, finished };
    if (finished) this.flush();
    else if (!this.timer) this.timer = setTimeout(() => this.flush(), this.every);
  }

  /** Settles once everything taken is saved, or has failed to be. */
  flush() {
    clearTimeout(this.timer);
    this.timer = null;
    const { next } = this;
    this.next = null;
    if (next) this.saving = this.saving.then(() => this.save(next));
    return this.saving;
  }
}

/** Whether a press of a key is an input method's own: what it types comes
 *  as text, not as this key. */
const composing = (e) => e.isComposing || e.keyCode === 229 || ['Process', 'Unidentified', 'Dead'].includes(e.key);

/** Whether a press of a key is the browser's Paste. */
const pastes = (e) => ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'v') || (e.shiftKey && e.key === 'Insert');

/** Whether `decoder` (none on an address that isn't secure) takes `config`. */
async function takes(decoder, config) {
  if (!decoder) return false;
  try {
    return !!(await decoder.isConfigSupported(config)).supported;
  } catch (e) {
    console.warn(`${config.codec} isn't one this browser knows:`, e);
    return false;
  }
}

/** The codecs this browser can show and play, best first. */
async function whatItPlays() {
  const video = await Promise.all(VIDEO.map(([, codec]) => takes(globalThis.VideoDecoder, { codec })));
  const opus = await takes(globalThis.AudioDecoder, { codec: 'opus', sampleRate: 48000, numberOfChannels: 2 });
  return {
    pictures: [...VIDEO.filter((_, i) => video[i]).map(([name]) => name), ...IMAGES],
    sounds: opus ? ['opus', 'pcm'] : ['pcm'],
  };
}

/** Pictures drawn on `canvas` as they come: `shown(time)` once one is,
 *  `lost()` when it needs one that stands alone. */
class Pictures {
  constructor(canvas, { shown, lost }) {
    Object.assign(this, { canvas, shown, lost, decoder: null, type: null, waiting: null, drawing: false, needsAlone: true });
  }

  /** What the pictures after this are. */
  configure({ codec, size }) {
    this.close();
    this.canvas.width = size.width;
    this.canvas.height = size.height;
    this.needsAlone = true;
    if (IMAGES.includes(codec)) { this.type = `image/${codec}`; return; }
    if (!globalThis.VideoDecoder) throw new Error(`this browser can't show ${codec} on this page`);
    this.decoder = new VideoDecoder({
      output: (picture) => { this.draw(picture, picture.timestamp); picture.close(); },
      error: (e) => {
        console.error('A picture could not be decoded:', e);
        this.configure({ codec, size });
        this.lost();
      },
    });
    this.decoder.configure({ codec, optimizeForLatency: true });
  }

  take({ alone, time, data }) {
    if (this.decoder) {
      // One after a lost one shows nothing: it waits for one that stands alone.
      if (this.needsAlone && !alone) return;
      this.needsAlone = false;
      this.decoder.decode(new EncodedVideoChunk({ type: alone ? 'key' : 'delta', timestamp: time, data }));
    } else if (this.type) {
      // A still image: only the newest is worth drawing.
      this.waiting = { time, blob: new Blob([data], { type: this.type }) };
      if (!this.drawing) this.drawWaiting();
    }
  }

  async drawWaiting() {
    this.drawing = true;
    while (this.waiting) {
      const { time, blob } = this.waiting;
      this.waiting = null;
      try {
        const image = await createImageBitmap(blob);
        this.draw(image, time);
        image.close();
      } catch (e) {
        console.error('A picture could not be decoded:', e);
        this.lost();
      }
    }
    this.drawing = false;
  }

  draw(image, time) {
    this.canvas.getContext('2d', { alpha: false }).drawImage(image, 0, 0, this.canvas.width, this.canvas.height);
    this.shown(time);
  }

  close() {
    if (this.decoder && this.decoder.state !== 'closed') this.decoder.close();
    this.decoder = null;
    this.type = null;
    this.waiting = null;
  }
}

/** Sound played as it comes, a little ahead. */
class Sounds {
  constructor() {
    Object.assign(this, { context: null, gain: null, format: null, decoder: null, next: 0, muted: false });
  }

  /** What the sound after this is. */
  configure({ codec, rate, channels }) {
    this.closeDecoder();
    this.format = { codec, rate, channels };
    if (!this.context) {
      this.context = new AudioContext({ latencyHint: 'interactive' });
      this.gain = this.context.createGain();
      this.gain.connect(this.context.destination);
      this.mute(this.muted);
    }
    if (codec === 'pcm') return;
    if (codec !== 'opus' || !globalThis.AudioDecoder) throw new Error(`this browser can't play ${codec} on this page`);
    this.decoder = new AudioDecoder({
      output: (piece) => { this.play(this.decoded(piece)); piece.close(); },
      error: (e) => { console.error('Sound could not be decoded:', e); this.configure({ codec, rate, channels }); },
    });
    this.decoder.configure({ codec, sampleRate: rate, numberOfChannels: channels });
  }

  /** Whether the browser is keeping it quiet until the user does something. */
  blocked() {
    return !!this.context && this.context.state === 'suspended';
  }

  resume() {
    return this.blocked() ? this.context.resume() : Promise.resolve();
  }

  mute(muted) {
    this.muted = muted;
    if (this.gain) this.gain.gain.value = muted ? 0 : 1;
  }

  take({ time, data }) {
    if (!this.format || this.blocked()) return;
    if (this.decoder) this.decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: time, data }));
    else this.play(this.samples(data));
  }

  /** `data`'s 16-bit samples as a buffer to play. */
  samples(data) {
    const { rate, channels } = this.format;
    const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
    const length = Math.floor(data.byteLength / 2 / channels);
    if (!length) return null;
    const buffer = this.context.createBuffer(channels, length, rate);
    for (let c = 0; c < channels; c += 1) {
      const out = buffer.getChannelData(c);
      for (let i = 0; i < length; i += 1) out[i] = view.getInt16((i * channels + c) * 2, true) / 32768;
    }
    return buffer;
  }

  /** A decoded piece as a buffer to play. */
  decoded(piece) {
    const buffer = this.context.createBuffer(piece.numberOfChannels, piece.numberOfFrames, piece.sampleRate);
    for (let c = 0; c < piece.numberOfChannels; c += 1) piece.copyTo(buffer.getChannelData(c), { planeIndex: c, format: 'f32-planar' });
    return buffer;
  }

  play(buffer) {
    if (!buffer) return;
    const now = this.context.currentTime;
    // Too far behind what's shown: dropped, to catch up.
    if (this.next - now > SOUND_LATE) return;
    if (this.next < now) this.next = now + SOUND_AHEAD;
    const piece = this.context.createBufferSource();
    piece.buffer = buffer;
    piece.connect(this.gain);
    piece.start(this.next);
    this.next += buffer.duration;
  }

  closeDecoder() {
    if (this.decoder && this.decoder.state !== 'closed') this.decoder.close();
    this.decoder = null;
  }

  close() {
    this.closeDecoder();
    if (this.context) this.context.close();
    this.context = null;
  }
}

/** Sends the user's input on `stage` by `send`, what `inputs` says the
 *  session takes; `where(event)` is the pointer's place on the picture.
 *  Text typed into `entry`, in the stage, and pasted text go by
 *  `sendText(type, text)`, while `takes()` says the session takes them.
 *  Answers what stops it. */
function sendInput(stage, { inputs, entry, takes, where, send, sendText }) {
  const over = new AbortController();
  const on = (target, types, act) => types.forEach((type) => target.addEventListener(type, act, { signal: over.signal, passive: false }));
  on(window, ['blur'], () => send({ type: 'release' }));
  on(document, ['visibilitychange'], () => { if (document.hidden) send({ type: 'release' }); });
  // To the bar or a menu: what's held is let go of there, unheard here.
  on(stage, ['focusout'], (e) => { if (!stage.contains(e.relatedTarget)) send({ type: 'release' }); });
  if (inputs.keys) sendKeys(stage, on, { entry, takes, send });
  sendTyped(stage, on, { entry, takes, sendText });
  if (inputs.pointer) sendPointer(stage, on, where, send);
  if (inputs.pads) sendPads(inputs.pads, over.signal, send);
  return () => over.abort();
}

function sendKeys(stage, on, { entry, takes, send }) {
  // Pressed as a key: only those are let go of as one.
  const down = new Set();
  on(stage, ['keydown'], (e) => {
    if (e.target !== stage && e.target !== entry) return;
    if (takes().text && composing(e)) return;
    if (takes().paste && pastes(e)) return;
    e.preventDefault();
    if (e.repeat) return;
    down.add(e.code);
    send({ type: 'key', code: e.code, key: e.key, down: true });
  });
  on(stage, ['keyup'], (e) => {
    if (!down.delete(e.code)) return;
    e.preventDefault();
    send({ type: 'key', code: e.code, key: e.key, down: false });
  });
}

function sendTyped(stage, on, { entry, takes, sendText }) {
  const typed = () => {
    const text = entry.value;
    entry.value = '';
    if (text && takes().text) sendText('text', text);
  };
  on(entry, ['input'], (e) => { if (!e.isComposing) typed(); });
  on(entry, ['compositionend'], typed);
  // The browser says this only as the user pastes: a page can't ask for it.
  on(stage, ['paste'], (e) => {
    e.preventDefault();
    const text = e.clipboardData ? e.clipboardData.getData('text/plain') : '';
    if (text && takes().paste) sendText('paste', text);
  });
}

function sendPointer(stage, on, where, send) {
  // Moves are sent once a frame, the newest; a button at once.
  let moved = null;
  const flush = () => {
    if (moved) send(moved);
    moved = null;
  };
  const at = (e) => ({ type: 'pointer', ...where(e), buttons: e.buttons });
  on(stage, ['pointermove'], (e) => {
    if (!moved) requestAnimationFrame(flush);
    moved = at(e);
  });
  on(stage, ['pointerdown', 'pointerup', 'pointercancel'], (e) => {
    if (e.type === 'pointerdown') {
      stage.setPointerCapture(e.pointerId);
      stage.focus();
    }
    e.preventDefault();
    moved = null;
    send(at(e));
  });
  on(stage, ['contextmenu'], (e) => e.preventDefault());
  on(stage, ['wheel'], (e) => {
    e.preventDefault();
    const px = WHEEL_PX[e.deltaMode] || 1;
    send({ type: 'wheel', x: e.deltaX * px, y: e.deltaY * px });
  });
}

function sendPads(most, over, send) {
  let before = [];
  const look = () => {
    if (over.aborted) return;
    const now = padStates(navigator.getGamepads(), most);
    now.forEach((pad, i) => { if (JSON.stringify(pad) !== JSON.stringify(before[i])) send(pad); });
    before.slice(now.length).forEach((pad) => send({ type: 'pad_gone', index: pad.index }));
    before = now;
    requestAnimationFrame(look);
  };
  look();
}

const STYLE = `
  [hidden] { display: none !important; }
  .session { position: fixed; inset: 0; display: flex; flex-direction: column; background: #000; }
  .session-stage { position: relative; flex: 1; min-height: 0; outline: none; touch-action: none; }
  .session-stage canvas, .session-stage video { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; }
  .session-over { position: absolute; inset: 0; display: grid; place-items: center; background: var(--bg-canvas); padding: 16px; }
  .session-bar { display: flex; align-items: center; gap: 8px; padding: 6px 12px; background: var(--bg-surface); border-top: 1px solid var(--border); }
  .session-bar .session-says { flex: 1; min-width: 0; }
  .session-entry { position: absolute; left: 50%; top: 50%; width: 1px; height: 1px; padding: 0; border: 0; opacity: 0; resize: none; pointer-events: none; }
  .session-panel { position: absolute; right: 12px; bottom: 100%; margin-bottom: 8px; min-width: 200px; max-width: min(420px, calc(100vw - 24px)); max-height: 60vh; overflow: auto;
    padding: 8px; background: var(--bg-surface); border: 1px solid var(--border); border-radius: 6px; }
  .session-bar { position: relative; }
  .session:fullscreen .session-bar { position: absolute; left: 0; right: 0; bottom: 0; visibility: hidden; }
  .session:fullscreen.bar .session-bar { visibility: visible; }
  .session-menu-label { padding: 6px 8px 2px; }
  .session-menu button { display: flex; gap: 8px; width: 100%; padding: 6px 8px; border: 0; border-radius: 4px; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .session-menu button:hover, .session-menu button:focus { background: var(--bg-elevated); }
  .session-menu button::before { content: ''; width: 1em; }
  .session-menu button[aria-checked=true]::before { content: '\\2713'; }
  .session-text textarea { display: block; width: 100%; min-width: 260px; margin: 6px 0; }
  .session-text .session-text-does { display: flex; gap: 8px; justify-content: flex-end; }
`;

/** The player: `<palantarr-session-player>`. Its host (lib/sessions.js) has
 *  `startSession`, `keepSession` and `endSession`. */
class SessionPlayer extends HTMLElement {
  connectedCallback() {
    const { el, injectStyle } = this.palantarr;
    injectStyle('palantarr-session-player', STYLE);
    this.canvas = el('canvas', { width: 1, height: 1 });
    this.over = el('div', { class: 'session-over', 'aria-live': 'polite' });
    this.stage = el('div', { class: 'session-stage', tabindex: '0', role: 'application', 'aria-label': 'The session\'s screen' }, [this.canvas, this.over]);
    this.says = el('span', { class: 'session-says muted text-xs', role: 'status' });
    this.sound = el('button', { class: 'btn btn-xs', type: 'button', hidden: true, onclick: () => this.turnSound() });
    this.full = el('button', { class: 'btn btn-xs', type: 'button', onclick: () => this.fullScreen() }, 'Full screen');
    // What's typed by an input method or a touch keyboard goes here: the
    // focus is its while the session takes text.
    this.entry = el('textarea', { class: 'session-entry', tabindex: '-1', 'aria-label': 'Type into the session', autocomplete: 'off', autocapitalize: 'off', spellcheck: 'false' });
    this.stage.append(this.entry);
    this.stage.addEventListener('focus', () => { if (this.takes.text) this.entry.focus({ preventScroll: true }); });
    this.takes = TAKES_NOTHING;
    this.groups = [];
    const opens = (label, open) => el('button', { class: 'btn btn-xs', type: 'button', hidden: true, 'aria-expanded': 'false', onclick: (e) => this.toggle(e.currentTarget, open) }, label);
    this.choosing = opens('Options', () => this.menu());
    this.choosing.setAttribute('aria-haspopup', 'menu');
    this.texting = opens('Send text', () => this.textBox());
    this.copying = el('button', { class: 'btn btn-xs', type: 'button', hidden: true, onclick: () => this.copy() }, 'Copy text');
    this.notice = el('div', {});
    this.panel = el('div', { class: 'session-panel', hidden: true });
    this.bar = el('div', { class: 'session-bar' }, [this.says, this.choosing, this.texting, this.copying, this.sound, this.full, this.panel]);
    this.whole = el('div', { class: 'session' }, [this.stage, this.notice, this.bar]);
    this.append(this.whole);
    this.watchFullScreen();
    this.addEventListener('palantarr:closing', (e) => e.detail.waitUntil(this.end()));
    // The browser lets sound play once the user has done something here.
    for (const type of ['pointerdown', 'keydown']) {
      this.stage.addEventListener(type, () => { if (this.sounds) this.sounds.resume().then(() => this.showSound()); });
    }
    this.watchSize();
    this.open();
  }

  disconnectedCallback() {
    this.stop();
    clearTimeout(this.barGoes);
    if (this.sizes) this.sizes.disconnect();
  }

  /** The stage's size, in the screen's own pixels. */
  size() {
    const box = this.stage.getBoundingClientRect();
    const px = (n) => Math.max(1, Math.round(n * devicePixelRatio));
    return { width: px(box.width), height: px(box.height) };
  }

  watchSize() {
    let timer = null;
    this.sizes = new ResizeObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(() => this.send({ type: 'size', size: this.size() }), SIZE_SETTLES_MS);
    });
    this.sizes.observe(this.stage);
  }

  /** Asks for a session, at the place kept once any before it is. */
  async start() {
    const { savedProgress, progressSaver, itemProgress, saveItemProgress, startSession, toast } = this.palantarr;
    const [plays, saved] = await Promise.all([
      whatItPlays(),
      (this.places ? this.places.flush() : Promise.resolve()).then(() => savedProgress(itemProgress, () => this.again())),
    ]);
    this.plays = plays;
    this.places = new Places(saved.saving ? progressSaver(saveItemProgress, (message) => toast(message, true)) : null);
    this.unread = saved.notice;
    return startSession(this.size(), placeFrom(saved.items));
  }

  /** Ends the one that runs, and starts another. */
  async again() {
    await this.end().catch((e) => console.error('The session could not be ended:', e));
    await this.open();
  }

  /** Starts a session and shows it. */
  async open() {
    this.stop();
    this.progress = this.palantarr.viewerLoading('Starting…');
    this.cover(this.progress.node, 'Starting…');
    this.stage.focus();
    const starting = this.start();
    this.starting = starting;
    let got;
    try {
      got = await starting;
    } catch (e) {
      if (this.starting === starting) this.fail("The session didn't start", e);
      return;
    }
    // Closed, or begun again, meanwhile: `end` has ended it.
    if (this.starting !== starting) return;
    this.starting = null;
    if (got.state === 'recorded') { this.play(got); return; }
    if (got.state !== 'started') {
      this.fail("The session didn't start", new Error(got.message || 'its plugin gave an answer this app doesn\'t know'));
      return;
    }
    this.session = got;
    this.keeping = setInterval(() => this.keep(), got.alive_every_secs * 1000);
    this.pictures = new Pictures(this.canvas, { shown: (time) => this.shown(time), lost: () => this.send({ type: 'refresh' }) });
    this.sounds = new Sounds();
    this.connect(0);
  }

  /** Plays a recording of a session in its place, saying that's what it is
   *  and what a real one `needs`. */
  play({ url, needs }) {
    const { el } = this.palantarr;
    this.step('Fetching the recording…');
    const video = el('video', { src: url, controls: true, playsinline: true, preload: 'auto', 'aria-label': 'A recording of a session' });
    this.video = video;
    const mine = (type, act) => video.addEventListener(type, () => { if (this.video === video) act(); });
    mine('loadeddata', () => {
      this.runs(true);
      this.over.hidden = true;
      this.says.textContent = 'A recording';
      video.focus();
      // Not let play by itself: its own button does.
      video.play().catch((e) => console.warn('The recording waits to be played:', e));
    });
    mine('error', () => {
      const why = video.error && video.error.message;
      this.stop();
      this.fail("The recording can't be played", new Error(why || 'the browser gave no reason'));
    });
    this.canvas.after(video);
    this.notice.replaceChildren(el('div', { class: 'notice' }, [el('strong', {}, 'This is a recording of a session, only to be watched. '), needs || '']));
  }

  /** Opens the stream, the `tried`th time since it last showed anything. */
  connect(tried) {
    const { session } = this;
    this.runs(false);
    this.tried = tried;
    this.step(tried ? `Connection lost: connecting again (${tried} of ${RECONNECT_MS.length})…` : 'Connecting…');
    const socket = new WebSocket(session.url, PROTOCOL);
    socket.binaryType = 'arraybuffer';
    this.socket = socket;
    const mine = (act) => (e) => { if (this.socket === socket) act(e); };
    socket.addEventListener('open', mine(() => {
      this.step('Waiting for the picture…');
      this.send({ type: 'hello', ...this.plays, size: this.size() });
      this.quiet = sendInput(this.stage, {
        inputs: session.inputs,
        entry: this.entry,
        takes: () => this.takes,
        where: (e) => pointIn(this.stage.getBoundingClientRect(), this.canvas, e.clientX, e.clientY),
        send: (m) => this.send(m),
        sendText: (type, text) => this.sendText(type, text),
      });
    }));
    socket.addEventListener('message', mine((e) => {
      try {
        this.heard(e.data);
      } catch (err) {
        this.finish(() => this.fail("The session can't be shown", err));
      }
    }));
    socket.addEventListener('close', mine(() => this.lost()));
  }

  send(message) {
    if (this.socket && this.socket.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(message));
  }

  heard(data) {
    if (typeof data !== 'string') {
      const frame = parseFrame(data);
      if (frame && frame.kind === PICTURE) this.pictures.take(frame);
      else if (frame && frame.kind === SOUND) this.sounds.take(frame);
      return;
    }
    const m = JSON.parse(data);
    if (m.type === 'progress') this.step(m.step, m.done, m.total);
    else if (m.type === 'picture') this.pictures.configure(m);
    else if (m.type === 'sound') { this.sounds.configure(m); this.showSound(); }
    else if (m.type === 'place') this.gotTo(m.place || {});
    else if (m.type === 'choices') this.offer(m.groups || []);
    else if (m.type === 'takes') this.take(m);
    else if (m.type === 'copied') this.copied(String(m.text ?? ''));
    else if (m.type === 'ended') this.ended(m.message, m.failed, m.retry !== false);
  }

  /** The user got to `place`: kept, unless the last one couldn't be read. */
  gotTo(place) {
    this.places.take(place);
    if (this.unread) this.notice.replaceChildren(this.unread);
    this.unread = null;
  }

  // --- What the plugin lets the user choose ---

  /** The choices are `groups` now. */
  offer(groups) {
    this.groups = groups;
    const some = groups.some((g) => (g.options || []).length + (g.actions || []).length);
    this.choosing.hidden = !some;
    if (this.shows !== this.choosing) return;
    if (!some) { this.close(); return; }
    // Drawn again as it's open: the focus stays on the same choice.
    const at = this.panel.contains(document.activeElement) ? document.activeElement.dataset.id : null;
    this.panel.replaceChildren(this.menu());
    const items = [...this.panel.querySelectorAll('button')];
    if (at != null) (items.find((b) => b.dataset.id === at) || items[0]).focus();
  }

  /** The menu: each group's options, the current one marked, then what it does. */
  menu() {
    const { el } = this.palantarr;
    const item = (choice, role, checked) => el('button', {
      type: 'button', role, tabindex: '-1', 'data-id': choice.id, 'aria-checked': checked,
      onclick: () => this.choose(choice.id), onkeydown: (e) => this.moveInMenu(e),
    }, choice.label);
    const groups = this.groups.map((g) => el('div', { role: 'group', 'aria-label': g.label }, [
      el('div', { class: 'session-menu-label muted text-xs', 'aria-hidden': 'true' }, g.label),
      ...(g.options || []).map((c) => item(c, 'menuitemradio', c.id === g.current ? 'true' : 'false')),
      ...(g.actions || []).map((c) => item(c, 'menuitem', null)),
    ]));
    return el('div', { class: 'session-menu', role: 'menu', 'aria-label': 'Options' }, groups);
  }

  moveInMenu(e) {
    const items = [...this.panel.querySelectorAll('button')];
    const at = items.indexOf(document.activeElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: items.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    items[(to + items.length) % items.length].focus();
  }

  choose(id) {
    this.send({ type: 'choose', id });
    this.close();
  }

  // --- Text and the clipboard ---

  /** What the session takes from now on. */
  take({ text = false, paste = false, copy = false }) {
    this.takes = { text: !!text, paste: !!paste, copy: !!copy };
    this.texting.hidden = !(this.takes.text || this.takes.paste);
    this.copying.hidden = !this.takes.copy;
    if (this.shows === this.texting && this.texting.hidden) this.close();
    // Tab passes the stage by while its entry has the focus instead.
    this.stage.tabIndex = this.takes.text ? -1 : 0;
    const { activeElement } = document;
    if (activeElement === this.stage || activeElement === this.entry) (this.takes.text ? this.entry : this.stage).focus({ preventScroll: true });
  }

  /** Sends `text`, as `type` (`text` or `paste`); too much of it is said, and not sent. */
  sendText(type, text) {
    const size = new TextEncoder().encode(text).length;
    if (size > TEXT_MAX_BYTES) {
      this.palantarr.toast(`Not sent: that's ${this.palantarr.bytes(size)} of text, and a session takes ${this.palantarr.bytes(TEXT_MAX_BYTES)} at once`, true);
      return false;
    }
    this.send({ type, text });
    return true;
  }

  /** A box to type or paste into, for who has no keys to do it with. */
  textBox() {
    const { el } = this.palantarr;
    const box = el('textarea', { rows: '4', class: 'input', 'aria-label': 'Text to send' });
    const send = () => { if (box.value && this.sendText(this.takes.paste ? 'paste' : 'text', box.value)) this.close(); };
    return this.boxed('Type or paste here, then send it to the session.', box, el('button', { class: 'btn btn-xs', type: 'button', onclick: send }, 'Send'));
  }

  boxed(says, box, does) {
    const { el } = this.palantarr;
    return el('div', { class: 'session-text', role: 'group', 'aria-label': says }, [
      el('div', { class: 'text-xs' }, says),
      box,
      el('div', { class: 'session-text-does' }, [el('button', { class: 'btn btn-xs', type: 'button', onclick: () => this.close() }, 'Close'), does]),
    ]);
  }

  /** Asks the session what's selected, to copy it: the only time what it
   *  says is copied. */
  copy() {
    clearTimeout(this.asked);
    this.asked = setTimeout(() => {
      this.asked = null;
      this.palantarr.toast("Nothing copied: the session didn't answer", true);
    }, COPIED_WITHIN_MS);
    this.send({ type: 'copy' });
  }

  /** The session's answer to `copy`; unasked, it changes nothing. */
  async copied(text) {
    if (!this.asked) { console.warn('The session sent text to copy that no one asked for: ignored'); return; }
    clearTimeout(this.asked);
    this.asked = null;
    const { copyText, el, toast } = this.palantarr;
    if (!text) { toast('Nothing copied: nothing is selected in the session'); return; }
    try {
      await copyText(text);
      toast('Copied');
      this.stage.focus();
    } catch (e) {
      // The press was too long ago for this browser: another one copies it.
      console.warn('The browser did not let the text be copied:', e);
      const box = el('textarea', { rows: '4', class: 'input', readonly: true, 'aria-label': 'Text from the session' }, text);
      const again = () => copyText(text).then(() => { toast('Copied'); this.close(); }, (err) => {
        console.error('The text could not be copied:', err);
        toast(`Not copied: ${err.message || err}. Select it and copy it yourself`, true);
      });
      this.show(this.copying, this.boxed('Your browser asks for one more press to copy this.', box, el('button', { class: 'btn btn-xs', type: 'button', onclick: again }, 'Copy')));
    }
  }

  // --- What opens over the bar ---

  /** Opens what `button` opens, or closes it. */
  toggle(button, open) {
    if (this.shows === button) this.close();
    else this.show(button, open());
  }

  show(button, node) {
    this.close(false);
    this.shows = button;
    button.setAttribute('aria-expanded', 'true');
    this.panel.replaceChildren(node);
    this.panel.hidden = false;
    this.panel.onkeydown = (e) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      this.close();
    };
    (this.panel.querySelector('[aria-checked=true], textarea') || this.panel.querySelector('button')).focus();
  }

  /** Closes it; the keys go to the session again, unless not `back`. */
  close(back = true) {
    if (!this.shows) return;
    this.shows.setAttribute('aria-expanded', 'false');
    this.shows = null;
    this.panel.hidden = true;
    this.panel.replaceChildren();
    if (back) this.stage.focus();
  }

  /** Whether what was opened runs, for whoever asks the page: from its first
   *  picture, which a plugin sends no sooner
   *  (docs/developing/plugins/sessions.md). */
  runs(live) {
    this.live = live;
    this.toggleAttribute('data-running', live);
  }

  /** A picture is on the screen. */
  shown(time) {
    this.send({ type: 'shown', time });
    if (this.live) return;
    this.runs(true);
    this.tried = 0;
    this.over.hidden = true;
    this.says.textContent = `Connected · ${this.canvas.width}×${this.canvas.height}`;
  }

  /** The stream closed on its own: connected again while the session runs. */
  async lost() {
    this.quietInput();
    const { session } = this;
    const again = this.tried + 1;
    if (again > RECONNECT_MS.length) {
      this.finish(() => this.fail('The connection to the session was lost', new Error(`tried ${RECONNECT_MS.length} times`)));
      return;
    }
    await new Promise((done) => { setTimeout(done, RECONNECT_MS[again - 1]); });
    if (this.session !== session) return;
    await this.keep();
    if (this.session === session) this.connect(again);
  }

  /** Says it's open still; over, says so. */
  async keep() {
    const { session } = this;
    try {
      const got = await this.palantarr.keepSession(session.id);
      if (this.session === session && got.state === 'ended') this.ended(got.message);
      else if (this.session === session && this.live) this.says.textContent = `Connected · ${this.canvas.width}×${this.canvas.height}`;
    } catch (e) {
      console.error('The session could not be kept alive:', e);
      if (this.session === session) this.says.textContent = `The server didn't answer (${e.message || e}): trying again…`;
    }
  }

  /** The session is over, as its plugin or the server said. */
  ended(message, failed = false, retry = true) {
    this.finish(() => {
      if (failed) { this.fail('The session failed', new Error(message || 'its plugin gave no reason'), retry); return; }
      const { el } = this.palantarr;
      const says = message || 'The session has ended';
      this.cover(el('div', { class: 'viewer-loading' }, [
        el('div', { class: 'viewer-loading-step', text: says }),
        el('button', { class: 'btn', type: 'button', onclick: () => this.open() }, 'Start again'),
      ]), 'Ended');
    });
  }

  /** Ends the session, then shows why by `show`. */
  finish(show) {
    this.end().catch((e) => console.error('The session could not be ended:', e));
    show();
  }

  /** Ends the session, one still starting too: its plugin is told. */
  async end() {
    const { session, starting } = this;
    this.stop();
    const kept = this.places ? this.places.flush() : null;
    const got = session || await Promise.resolve(starting).catch(() => null); // told: by open()
    if (got && got.id) await this.palantarr.endSession(got.id);
    await kept;
  }

  /** Lets go of everything here. */
  stop() {
    this.quietInput();
    clearInterval(this.keeping);
    clearTimeout(this.asked);
    this.asked = null;
    this.unread = null;
    this.notice.replaceChildren();
    const { socket, video } = this;
    this.video = null;
    if (video) {
      video.pause();
      video.remove();
    }
    this.session = null;
    this.starting = null;
    this.socket = null;
    if (socket) socket.close();
    if (this.pictures) this.pictures.close();
    if (this.sounds) this.sounds.close();
    this.pictures = null;
    this.sounds = null;
    this.sound.hidden = true;
  }

  /** The stream is gone, and with it what was said on it. */
  quietInput() {
    if (this.quiet) this.quiet();
    this.quiet = null;
    this.offer([]);
    this.take(TAKES_NOTHING);
  }

  /** What it's doing before there's a picture. */
  step(step, done, total) {
    this.progress.update(step, done, total);
    this.cover(this.progress.node, step);
  }

  cover(node, says) {
    this.runs(false);
    this.over.hidden = false;
    if (this.over.firstChild !== node) this.over.replaceChildren(node);
    this.says.textContent = says;
  }

  fail(message, error, retry = true) {
    this.cover(this.palantarr.failed(message, error, retry ? () => this.open() : null), message);
  }

  /** The sound button: what pressing it does. */
  showSound() {
    if (!this.sounds) return;
    const quiet = this.sounds.muted || this.sounds.blocked();
    this.sound.hidden = false;
    this.sound.textContent = quiet ? 'Turn sound on' : 'Mute';
  }

  turnSound() {
    if (!this.sounds) return;
    if (this.sounds.blocked()) this.sounds.mute(false);
    else this.sounds.mute(!this.sounds.muted);
    this.sounds.resume().then(() => this.showSound());
    this.stage.focus();
  }

  /** In full screen the bar is over the picture: there as it begins, and as
   *  the pointer comes to the bottom edge. */
  watchFullScreen() {
    this.whole.addEventListener('fullscreenchange', () => {
      this.full.textContent = document.fullscreenElement ? 'Exit full screen' : 'Full screen';
      this.showBar();
    });
    for (const type of ['pointermove', 'pointerdown']) {
      this.whole.addEventListener(type, (e) => {
        if (document.fullscreenElement && asksForBar(this.whole.getBoundingClientRect(), e.clientY, e.buttons, e.pointerType === 'touch')) this.showBar();
      });
    }
  }

  /** Shows the bar, until it has been left alone for a while. */
  showBar() {
    clearTimeout(this.barGoes);
    this.whole.classList.add('bar');
    this.barGoes = setTimeout(() => {
      if (this.shows || this.bar.matches(':hover, :focus-within')) this.showBar();
      else this.whole.classList.remove('bar');
    }, BAR_STAYS_MS);
  }

  /** All of the player, its bar too, fills the screen, or no longer does. */
  fullScreen() {
    const turned = document.fullscreenElement ? document.exitFullscreen() : this.whole.requestFullscreen();
    turned
      .then(() => this.stage.focus())
      .catch((e) => {
        console.error('Full screen refused:', e);
        this.palantarr.toast(`Full screen: ${e.message || e}`, true);
      });
  }
}

customElements.define('palantarr-session-player', SessionPlayer);
