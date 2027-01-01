// What the emulator keeps for the signed-in user, through the plugin's own
// backend (src/lib.rs), in their store on the server: EmulatorJS's settings
// (what it keeps in the window's storage), each game's in-game save (the
// core's save file) and its save states, a slot each. Each follows the user
// between devices; a save or state changed on two, or in two browsers, is
// kept twice, the second as its own entry (`conflict: { of, at }`), to load,
// keep or delete. Through the pinned EmulatorJS 4.2.3's own events and
// calls: `start`, `saveSaveFiles`, `saveState`, `loadState`; startGame;
// gameManager.getSaveFilePath, FS, getState, loadState, loadSaveFiles,
// saveSaveFiles.

/** The one settings document a user. */
export const SETTINGS_KEY = 'emulatorjs';
/** How long settings are left quiet before they're written back. */
const SETTINGS_DELAY_MS = 1000;
/** The most of a state's file sent at a time: as base64, within a call. */
const PART_BYTES = 700 * 1024;
const LOG = '[emulatorjs-integration]';

const why = (err) => (err && err.message) || String(err);

export function bytesToBase64(u8) {
  let s = '';
  for (let i = 0; i < u8.length; i += 0x8000) {
    s += String.fromCharCode(...u8.subarray(i, i + 0x8000));
  }
  return btoa(s);
}

export function base64ToBytes(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

// --- A state's bytes ---

/** FIPS 180-4's constants: the first 32 bits of the fractional parts of the
 *  first `n` primes' roots, by `root`. */
function primeRoots(n, root) {
  const primes = [];
  for (let c = 2; primes.length < n; c++) if (primes.every((p) => c % p)) primes.push(c);
  return primes.map((p) => (root(p) % 1) * 2 ** 32 | 0);
}

/** The SHA-256 of `bytes`, in hex. Worked out here: a browser gives its own
 *  only to a page served securely, and palantarr is opened over plain http
 *  too. */
export function sha256Hex(bytes) {
  const k = primeRoots(64, Math.cbrt);
  const h = primeRoots(8, Math.sqrt);
  // Padded to whole blocks: a 1 bit, zeros, and the length in bits.
  const padded = new Uint8Array(Math.ceil((bytes.length + 9) / 64) * 64);
  padded.set(bytes);
  padded[bytes.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setBigUint64(padded.length - 8, BigInt(bytes.length) * 8n);
  const right = (x, n) => (x >>> n) | (x << (32 - n));
  const w = new Int32Array(64);
  for (let at = 0; at < padded.length; at += 64) {
    for (let i = 0; i < 64; i++) {
      if (i < 16) { w[i] = view.getInt32(at + i * 4); continue; }
      const [a, b] = [w[i - 15], w[i - 2]];
      w[i] = w[i - 16] + (right(a, 7) ^ right(a, 18) ^ (a >>> 3)) + w[i - 7] + (right(b, 17) ^ right(b, 19) ^ (b >>> 10));
    }
    let [a, b, c, d, e, f, g, last] = h;
    for (let i = 0; i < 64; i++) {
      const one = (last + (right(e, 6) ^ right(e, 11) ^ right(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + w[i]) | 0;
      const two = ((right(a, 2) ^ right(a, 13) ^ right(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
      [a, b, c, d, e, f, g, last] = [(one + two) | 0, a, b, c, (d + one) | 0, e, f, g];
    }
    [a, b, c, d, e, f, g, last].forEach((v, i) => { h[i] = (h[i] + v) | 0; });
  }
  return h.map((v) => (v >>> 0).toString(16).padStart(8, '0')).join('');
}

const through = async (bytes, stream) => new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer());

/** Keeps `bytes`, packed (a state is mostly empty memory), as the user's
 *  file, from where an earlier try got to: what its document names it by.
 *  `progress(share)` as it goes. */
async function sendFile(host, bytes, progress) {
  const packed = await through(bytes, new CompressionStream('gzip'));
  const file = { sha256: sha256Hex(packed), size: packed.length };
  let { held, got } = await host.call('GET', `parts/${file.sha256}`, { query: { size: file.size } });
  while (!held) {
    progress(got / file.size);
    const part = packed.subarray(got, got + PART_BYTES);
    const now = await host.call('POST', `parts/${file.sha256}`, { body: { size: file.size, at: got, data: bytesToBase64(part) } });
    if (!now.held && now.got <= got) throw new Error('the server took none of it');
    ({ held, got } = now);
  }
  return file;
}

/** The bytes [`sendFile`] kept as `file`. */
async function readFile(host, file, progress) {
  const packed = new Uint8Array(file.size);
  for (let at = 0; at < file.size;) {
    progress(at / file.size);
    const part = base64ToBytes((await host.call('GET', `parts/${file.sha256}`, { query: { from: at } })).data);
    if (!part.length || at + part.length > file.size) throw new Error("what's kept of it isn't whole");
    packed.set(part, at);
    at += part.length;
  }
  return through(packed, new DecompressionStream('gzip'));
}

/** A Storage over `values` (a Map), calling `changed` after each change. */
export function memoryStorage(values = new Map(), changed = () => {}) {
  return {
    getItem: (k) => (values.has(String(k)) ? values.get(String(k)) : null),
    setItem: (k, v) => { values.set(String(k), String(v)); changed(); },
    removeItem: (k) => { values.delete(String(k)); changed(); },
    clear: () => { values.clear(); changed(); },
    key: (i) => Array.from(values.keys())[i] ?? null,
    get length() { return values.size; },
  };
}

/** The window storage EmulatorJS reads and writes, kept as the user's
 *  settings: `load` before it starts, each change written back after
 *  `delay` ms of quiet, and `flush` (on close) at once. A failed write is
 *  logged and said, and tried again by the next. */
export function keptSettings(host, { delay = SETTINGS_DELAY_MS } = {}) {
  const values = new Map();
  let timer = null;
  let dirty = false;
  let writing = Promise.resolve(true);
  const flush = () => {
    clearTimeout(timer);
    timer = null;
    if (!dirty) return writing;
    dirty = false;
    const body = { data: Object.fromEntries(values) };
    writing = host.call('POST', `settings/${SETTINGS_KEY}`, { body }).then(() => true, (err) => {
      dirty = true;
      console.error(`${LOG} Could not keep the emulator's settings:`, err);
      host.toast(`Emulator settings not kept: ${why(err)}`, true);
      return false;
    });
    return writing;
  };
  const changed = () => {
    dirty = true;
    clearTimeout(timer);
    timer = setTimeout(flush, delay);
  };
  return {
    storage: memoryStorage(values, changed),
    async load() {
      const res = await host.call('GET', `settings/${SETTINGS_KEY}`);
      values.clear();
      const data = res && res.found && res.data && typeof res.data === 'object' ? res.data : {};
      for (const [k, v] of Object.entries(data)) values.set(k, String(v));
    },
    flush,
  };
}

/** The cores that read their save file only as they load the game, and write
 *  it themselves: where each looks for it, by the game's name. EmulatorJS
 *  says where only once the game is loaded, too late for them. */
const READ_AS_LOADED = { melonds: (name) => `/data/saves/melonDS/${name}.sav` };

/** Where the core running in `ejs` looks as it loads its game, if it's one
 *  of [`READ_AS_LOADED`]; else null. */
function readAsLoaded(ejs) {
  const at = READ_AS_LOADED[ejs.getCore && ejs.getCore()];
  return at ? at(String(ejs.fileName).replace(/\.[^.]*$/, '')) : null;
}

/** Writes `bytes` at `path` in the emulator's file system. */
function placeFile(gm, path, bytes) {
  let dir = '';
  for (const part of path.split('/').slice(0, -1)) {
    if (!part) continue;
    dir += `/${part}`;
    if (!gm.FS.analyzePath(dir).exists) gm.FS.mkdir(dir);
  }
  if (gm.FS.analyzePath(path).exists) gm.FS.unlink(path);
  gm.FS.writeFile(path, bytes);
}

/** Writes `bytes` as the core's save file, where the core reads it, and has
 *  it read: EmulatorJS's own Import Save File, by its calls. */
function writeSaveFile(gm, bytes) {
  placeFile(gm, gm.getSaveFilePath(), bytes);
  gm.loadSaveFiles();
}

/** How a document holds what's kept: by itself, base64, or as a file. */
const ITSELF = {
  put: async (host, data) => ({ data }),
  get: async (host, res) => (typeof res.data === 'string' ? res.data : null),
};
const AS_A_FILE = {
  put: async (host, bytes, progress) => ({ file: await sendFile(host, bytes, progress) }),
  get: async (host, res, progress) => (res.file ? readFile(host, res.file, progress) : null),
};

/** The document at `{collection}/{key}`, of `game` (`{ title, file, folder }`,
 *  its ROM's file name and folder's), as this window last read or wrote it. A write says
 *  which version that was, so one over another browser's is kept beside it
 *  (`copy`), and which run of saves it's of (`writer`), so it's never beside
 *  this window's own. One call at a time. `progress(share)` as a file's
 *  bytes go. */
function keptDocument(host, collection, key, game = {}) {
  const held = collection === 'saves' ? AS_A_FILE : ITSELF;
  let version;
  let writer;
  let copy;
  let turn = Promise.resolve();
  const at = (seen) => {
    version = seen;
    writer = bytesToBase64(crypto.getRandomValues(new Uint8Array(12)));
    copy = null;
  };
  at(0);
  const inTurn = (work) => {
    const done = turn.then(work);
    turn = Promise.allSettled([done]); // a failure is the caller's to say: the next goes on
    return done;
  };
  const query = Object.fromEntries(Object.entries(game).filter(([, v]) => v));
  const get = async (k, progress = () => {}) => {
    const res = await host.call('GET', `${collection}/${k}`, { query });
    return { version: (res && res.version) || 0, data: res && res.found ? await held.get(host, res, progress) : null };
  };
  const read = async (progress) => {
    const there = await get(key, progress);
    at(there.version);
    return there.data;
  };
  return {
    /** Known to be at version `seen`, without reading it. */
    at,
    /** What it holds (base64, or a state's bytes), or null: what's written
     *  next goes over it. */
    read: (progress) => inTurn(() => read(progress)),
    /** What this window last wrote, where that's a copy; else as `read`. */
    latest: (progress) => inTurn(async () => (copy && (await get(copy, progress)).data) || read(progress)),
    /** Writes `data`: whether it's now kept twice, and wasn't before. */
    write: (data, progress) => inTurn(async () => {
      const holds = await held.put(host, data, progress);
      const res = await host.call('POST', `${collection}/${key}`, { body: { ...holds, ...game, version, writer } });
      const twice = Boolean(res.copy) && !copy;
      copy = res.copy || null;
      if (!copy) version = res.version;
      return twice;
    }),
  };
}

/** A game's in-game save and save states, kept as the user's own. `read`
 *  the in-game save before the emulator starts; `attach` to it; `finish`
 *  on close: whether everything was kept (a failure logged and said). */
export function keptGame(host, { game, title = null, file = null, folder = null }) {
  const sram = keptDocument(host, 'sram', game, { title, file, folder });
  const states = new Map(); // each slot's document, by its key
  const stateAt = (key) => {
    if (!states.has(key)) states.set(key, keptDocument(host, 'saves', key, { title }));
    return states.get(key);
  };
  let stored = null; // the in-game save kept, base64
  let writing = Promise.resolve(true);
  let twice = false; // whether one of them is kept twice
  let onTwice = () => {};
  let onProgress = () => {};
  const unsent = new Map(); // by slot: the state chosen last, till it's kept
  const sending = new Map(); // by slot: its last write, while it goes on
  const slot = (ejs) => String(ejs.getSettingValue('save-state-slot') || '1');

  /** Another browser or device saved over what this window had: said. */
  const sayTwice = (what) => {
    twice = true;
    onTwice();
    host.toast(`${what} was also saved in another browser or on another device. Both are kept: choose one under Saves`, true);
  };

  /** The core wrote its save file: sent, when it changed. */
  const written = (bytes) => {
    if (!(bytes instanceof Uint8Array)) return writing;
    const data = bytesToBase64(bytes);
    if (data === stored) return writing;
    writing = sram.write(data).then((split) => {
      stored = data;
      if (split) sayTwice('Your in-game save');
      return true;
    }, (err) => {
      console.error(`${LOG} Could not keep the in-game save:`, err);
      host.toast(`In-game save not kept: ${why(err)}`, true);
      return false;
    });
    return writing;
  };

  /** `share` of the way through `doing`, shown while it goes on. */
  const showing = (doing) => (share) => onProgress(`${doing}: ${Math.floor(share * 100)}%`);

  /** Loads the state `read` gives, of the slot `n`, said as `what`. */
  const loadFrom = async (ejs, read, what, n) => {
    try {
      const data = await read(showing(`Loading slot ${n}`));
      if (data) {
        // A core may refuse a state until it has been asked for one itself.
        ejs.gameManager.getState();
        ejs.gameManager.loadState(data);
        host.toast(`Loaded ${what}`);
      } else {
        host.toast(`Nothing kept: ${what}`);
      }
    } catch (err) {
      console.error(`${LOG} Reading the state failed:`, err);
      host.toast(`Not loaded, ${what}: ${why(err)}`, true);
    } finally {
      onProgress(null);
    }
  };

  /** Sends the state waiting for slot `n`: whether it's kept. */
  const send = async (n) => {
    const state = unsent.get(n);
    if (!state) return true;
    try {
      const split = await stateAt(`${game}:${n}`).write(state, showing(`Saving slot ${n}`));
      if (unsent.get(n) === state) unsent.delete(n);
      if (split) sayTwice(`The state in slot ${n}`);
      else host.toast(`State saved to slot ${n}`);
      return true;
    } catch (err) {
      console.error(`${LOG} Could not save the state:`, err);
      host.toast(`State not saved to slot ${n}: ${why(err)}`, true);
      return false;
    } finally {
      onProgress(null);
    }
  };

  /** A save state, to the slot chosen in EmulatorJS's menu (1-9). */
  const saveState = (ejs, payload) => {
    const state = payload && payload.state instanceof Uint8Array ? payload.state : null;
    if (!state) return Promise.resolve(true);
    const n = slot(ejs);
    // The core's memory may be behind it: kept as it is now.
    unsent.set(n, state.slice());
    return sendNow(n);
  };

  /** [`send`], said to be going on till it's done. */
  const sendNow = (n) => {
    const going = send(n).finally(() => { if (sending.get(n) === going) sending.delete(n); });
    sending.set(n, going);
    return going;
  };

  /** Every state sent, one that failed before tried again: whether all are
   *  kept. */
  const allSent = async () => (await Promise.all([...unsent.keys()].map((n) => sending.get(n) || sendNow(n)))).every(Boolean);

  /** The in-game save, and which version of each state is there: a slot
   *  saved to goes over the state seen here, not one saved since. */
  const read = async () => {
    const list = async (collection, prefix) => ((await host.call('GET', collection, { query: { prefix } })) || {}).items || [];
    const [data, saves, copies] = await Promise.all([sram.read(), list('saves', `${game}:`), list('sram', `${game}#`)]);
    stored = data;
    for (const s of saves) if (!s.conflict) stateAt(s.key).at(s.version);
    twice = [...saves, ...copies].some((s) => s.conflict);
  };

  return {
    read,
    /** Whether one of this game's was kept twice when last looked. */
    get twice() { return twice; },
    /** Whether `row` (keptList's) is this game's. */
    owns(row) {
      const key = documentKey(row);
      return row.collection === 'sram' ? key === game : row.collection === 'saves' && key.startsWith(`${game}:`);
    },
    /** Loads `row`, one of this game's states, into the running game. */
    load: (ejs, row) => loadFrom(
      ejs,
      (progress) => (row.conflict ? keptDocument(host, 'saves', row.key) : stateAt(row.key)).read(progress),
      keptLabel(row),
      documentKey(row).split(':').pop(),
    ),
    /** After the copy `row` was kept over its document: that read again,
     *  and the running core given it, an in-game save. Whether it's in use
     *  now: a core that reads its save only as it loads has it from the next
     *  launch, and what it saves till then is kept beside it. */
    async reload(ejs, row) {
      if (row.collection === 'saves') {
        await stateAt(row.conflict.of).read();
        return true;
      }
      if (ejs && ejs.started && readAsLoaded(ejs)) return false;
      stored = await sram.read();
      if (stored && ejs && ejs.started && ejs.gameManager) writeSaveFile(ejs.gameManager, base64ToBytes(stored));
      return true;
    },
    /** `told` is called when one of them comes to be kept twice, `progress`
     *  with how a state being saved or loaded is going, null once it's done. */
    attach(ejs, told = () => {}, progress = () => {}) {
      onTwice = told;
      onProgress = progress;
      const { startGame } = ejs;
      ejs.startGame = (...args) => {
        const path = readAsLoaded(ejs);
        if (stored && path) placeFile(ejs.gameManager, path, base64ToBytes(stored));
        return startGame.apply(ejs, args);
      };
      // `start` comes as the core has loaded the game, before its first
      // frame runs: the save file is there when the game first reads it.
      ejs.on('start', () => { if (stored && !readAsLoaded(ejs)) writeSaveFile(ejs.gameManager, base64ToBytes(stored)); });
      // Its save file, each time the core writes it: on its interval, its
      // own Exit, and saveSaveFiles below.
      ejs.on('saveSaveFiles', written);
      ejs.on('saveState', (payload) => saveState(ejs, payload));
      ejs.on('loadState', () => {
        const n = slot(ejs);
        return loadFrom(ejs, stateAt(`${game}:${n}`).latest, `the state in slot ${n}`, n);
      });
    },
    /** The core's save file written now and sent, if it changed, and every
     *  state being sent waited for. */
    async finish(ejs) {
      if (ejs && ejs.started && ejs.gameManager) ejs.gameManager.saveSaveFiles();
      return (await Promise.all([writing, allSent()])).every(Boolean);
    },
  };
}

/** What the user keeps, as rows: `{ collection, key, title, bytes }`, the
 *  in-game saves, then the save states, then the settings. */
export async function keptList(host) {
  const collections = ['sram', 'saves', 'settings'];
  const lists = await Promise.all(collections.map((c) => host.call('GET', c)));
  return collections.flatMap((collection, i) => ((lists[i] && lists[i].items) || []).map((item) => ({ collection, ...item })));
}

/** The key of the document `row` is, or is a second copy of. */
const documentKey = (row) => (row.conflict ? row.conflict.of : row.key);

const localTime = (iso) => new Date(iso).toLocaleString();

/** What one of `keptList`'s rows is, to the user; a second copy
 *  says so, with when it was saved (by `when`). */
export function keptLabel(row, when = localTime) {
  const key = documentKey(row);
  const what = {
    sram: `${row.title || key}: in-game save`,
    saves: `${row.title || key}: state, slot ${key.split(':').pop()}`,
  }[row.collection] || 'Emulator settings';
  return row.conflict ? `${what}, a second copy, saved ${when(row.conflict.at)}` : what;
}

/** Keeps a row that's a second copy over its document. */
export function keepCopy(host, { collection, key }) {
  return host.call('POST', `${collection}/${key}/keep`);
}

/** Deletes one of `keptList`'s rows. */
export function forget(host, { collection, key }) {
  return host.call('POST', `${collection}/${key}/delete`);
}
