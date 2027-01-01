// <palantarr-emulator>: minimal framed shim around self-hosted EmulatorJS.
// Serves EmulatorJS data/cores from the plugin's own /v1/ui/data/ via host.uiBytes
// (a core is fetched first: cores.js),
// streams ROMs over short-lived grant URLs, and keeps the user's in-game saves,
// save states and the emulator's settings through keep.js.

const DATA_ORIGIN = 'https://ejs.local/data/';
/** What stands for the file that opens a game of several, already read. */
const OWN = 'own#';
const CORE_ENDS = ['error', 'unhandledrejection'];
const STYLE = `
.emulator-stage { position: relative; display: flex; flex-direction: column; width: 100%; height: 100vh; background: #000; }
.emulator-mount { flex: 1; min-height: 0; width: 100%; height: 100%; }
.emulator-controls-toggle {
  position: absolute; top: 10px; right: 10px; z-index: 25;
  padding: 5px 10px; border-radius: 6px; border: 1px solid rgba(255,255,255,0.25);
  background: rgba(15, 17, 22, 0.78); color: #f3f4f6; font-size: 12px; cursor: pointer;
}
.emulator-controls-toggle:hover { background: rgba(30, 34, 44, 0.92); }
.emulator-controls-toggle[aria-pressed="true"] { border-color: #60a5fa; background: rgba(37, 99, 235, 0.85); color: #fff; }
.emulator-kept-toggle { right: auto; left: 10px; }
.emulator-status {
  position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 25; pointer-events: none;
  padding: 5px 10px; border-radius: 6px; background: rgba(15, 17, 22, 0.78); color: #f3f4f6; font-size: 12px;
}
.emulator-waiting { display: flex; align-items: center; gap: 8px; pointer-events: auto; }
.emulator-waiting[hidden] { display: none; }
.emulator-kept, .emulator-notice { position: absolute; top: 44px; left: 10px; z-index: 30; max-width: min(520px, calc(100% - 20px)); }
.emulator-kept { max-height: calc(100% - 64px); overflow: auto; padding: 10px 12px; border-radius: 6px; background: rgba(15, 17, 22, 0.94); color: #f3f4f6; }
.emulator-kept ul { list-style: none; margin: 6px 0 0; padding: 0; }
.emulator-kept li { display: flex; align-items: center; gap: 8px; padding: 4px 0; }
.emulator-kept li span:first-child { flex: 1; }
`;

/** EmulatorJS's on-screen pad listens for touches only: a mouse or pen
 *  pressing it is passed on as a touch of what it pressed first, until it
 *  lets go. A real touch already reaches it, and is left alone. */
function bridgeMouseToTouch(pad) {
  let pressed = null;
  const touch = (type, e) => {
    const t = { identifier: e.pointerId, target: pressed, clientX: e.clientX, clientY: e.clientY, pageX: e.pageX, pageY: e.pageY };
    const held = type === 'touchend' ? [] : [t];
    const ev = new Event(type, { bubbles: true, cancelable: true });
    Object.defineProperties(ev, { touches: { value: held }, targetTouches: { value: held }, changedTouches: { value: [t] } });
    pressed.dispatchEvent(ev);
  };
  const release = (e) => {
    if (!pressed) return;
    touch('touchend', e);
    pressed = null;
  };
  pad.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'touch' || e.button !== 0) return;
    pressed = e.target;
    pad.setPointerCapture(e.pointerId);
    touch('touchstart', e);
  });
  pad.addEventListener('pointermove', (e) => { if (pressed) touch('touchmove', e); });
  pad.addEventListener('pointerup', release);
  pad.addEventListener('pointercancel', release);
}

/** A framed screen has an opaque origin, where merely reading the window's
 *  storage throws. EmulatorJS reads it, so each that throws is replaced:
 *  the local one by `local` (keep.js, the user's settings on the server),
 *  the session one by a stand-in in memory. Whether `local` was put in. */
function ensureStorage(local, memoryStorage) {
  const put = (name, value) => {
    try {
      void window[name];
      return false;
    } catch { // told: nothing's lost, the stand-in takes its place.
      Object.defineProperty(window, name, { value, configurable: true });
      return true;
    }
  };
  put('sessionStorage', memoryStorage()); // stand-in, not storage
  return put('localStorage', local); // stand-in, not storage
}

class PalantarrEmulatorElement extends HTMLElement {
  connectedCallback() {
    this._host = this.palantarr;
    this._blobUrls = [];
    this._asked = new Set(); // EmulatorJS's own requests, unanswered
    this._ready = new Set(); // its cores' files known to be there
    if (!this._host) return;
    this._host.injectStyle('emulatorjs-integration', STYLE);
    // Closed (lib/el.js screenClosing): what's not kept yet is, first.
    this.addEventListener('palantarr:closing', (e) => { if (this._closing) e.detail.waitUntil(this._closing()); });
    this._render();
  }

  disconnectedCallback() {
    if (this._origFetch) {
      window.fetch = this._origFetch;
      this._origFetch = null;
    }
    if (this._origXhr) {
      window.XMLHttpRequest = this._origXhr;
      this._origXhr = null;
    }
    this._unwatchCore();
    for (const u of this._blobUrls || []) URL.revokeObjectURL(u);
    this._blobUrls = [];
  }

  /** EmulatorJS's file `rel`, a core first fetched if it isn't there. One
   *  that can't be is said in place of the game, with a Retry. */
  async _data(host, rel, progress) {
    if (rel.startsWith(OWN)) return { bytes: this._own };
    if (rel.startsWith('cores/') && !this._ready.has(rel)) {
      try {
        await this._cores.ready(host, rel, progress);
      } catch (err) {
        this._stopped(`Could not get the emulator's core (${rel.split('/').pop()})`, err);
        throw err;
      }
    }
    return host.uiBytes(`data/${rel}`, progress);
  }

  /** What went wrong, in place of the game, with a Retry. */
  _stopped(what, err) {
    console.error(`[emulatorjs-integration] ${what}:`, err);
    this._closing = null;
    this.replaceChildren(this._host.failed(what, err, () => this._render()));
  }

  /** Says so over the game when its core aborts, which leaves a still or
   *  black picture. What it had saved is kept on closing as ever. */
  _watchCore(stage, label) {
    this._unwatchCore();
    this._onError = (event) => {
      if (!this._cores.aborted(event) || stage.querySelector('.emulator-notice')) return;
      console.error(`[emulatorjs-integration] The ${label} core stopped:`, event.message || event.reason);
      const notice = this._host.failed(`The ${label} emulator stopped`, 'it may not run this game', () => this._render());
      notice.classList.add('emulator-notice');
      stage.append(notice);
    };
    for (const at of CORE_ENDS) window.addEventListener(at, this._onError);
  }

  /** Follows the game's start (start.js): a step that moves nowhere for long
   *  is said over it, and its failure, each with a Retry. */
  _watchStart(ejs, stage, mount, watchStart, game) {
    const { el } = this._host;
    const again = () => this._render();
    const line = el('span', {});
    const waiting = el('div', { class: 'emulator-status emulator-waiting', role: 'status', hidden: true }, [
      line, el('button', { type: 'button', class: 'btn btn-xs', onclick: again }, 'Retry'),
    ]);
    stage.append(waiting);
    this._start = watchStart(ejs, mount, {
      watcher: this._host.watcher,
      game,
      // What a game's picture can't say: the core's own menu has one too.
      running: (is) => { stage.toggleAttribute('data-running', is); },
      show: (said) => { waiting.hidden = !said; line.textContent = said; },
      fail: (what, why) => {
        const notice = this._host.failed(`The game didn't start (${what})`, why, again);
        notice.classList.add('emulator-notice');
        stage.append(notice);
      },
    });
  }

  /** The start under way, if any, let go of: its requests end, and it
   *  starts nothing behind the one that takes its place. */
  _leaveStart() {
    if (this._start) this._start.leave();
    this._start = null;
    for (const xhr of this._asked) xhr.abort();
    this._asked.clear();
  }

  /** `xhr`, asked of the server by EmulatorJS itself (the game's file), and
   *  why it failed, if it does: EmulatorJS says only that it did. */
  _follow(xhr) {
    this._asked.add(xhr);
    xhr.addEventListener('loadend', () => {
      if (!this._asked.delete(xhr) || !this._start) return;
      if (xhr.status === 0) this._start.because(new Error("the server couldn't be reached for the game's file"));
      else if (xhr.status >= 400) this._start.because(new Error(`the server answered HTTP ${xhr.status} for the game's file`));
    });
  }

  _unwatchCore() {
    for (const at of CORE_ENDS) window.removeEventListener(at, this._onError);
  }

  _installDataFetchBridge(host) {
    if (this._origFetch) return;
    const origFetch = window.fetch.bind(window);
    this._origFetch = origFetch;
    window.fetch = (input, init) => {
      const url = typeof input === 'string' ? input : (input && input.url) || '';
      if (url.startsWith(DATA_ORIGIN)) {
        const rel = decodeURIComponent(url.slice(DATA_ORIGIN.length)).split('?')[0];
        return this._data(host, rel).then(({ bytes, content_type }) =>
          new Response(bytes, { status: 200, headers: { 'content-type': content_type || 'application/octet-stream' } }),
        );
      }
      return origFetch(input, init);
    };

    const data = (rel, progress) => this._data(host, rel, progress);
    const follow = (xhr) => this._follow(xhr);
    const because = (err) => { if (this._start) this._start.because(err); };
    const OrigXHR = window.XMLHttpRequest;
    this._origXhr = OrigXHR;
    window.XMLHttpRequest = class BridgeXHR extends OrigXHR {
      open(method, url, ...rest) {
        const s = typeof url === 'string' ? url : String(url || '');
        if (s.startsWith(DATA_ORIGIN)) {
          this._ejsRel = decodeURIComponent(s.slice(DATA_ORIGIN.length)).split('?')[0];
          return;
        }
        this._ejsRel = null;
        return super.open(method, url, ...rest);
      }
      send(body) {
        if (!this._ejsRel) { follow(this); return super.send(body); }
        const rel = this._ejsRel;
        // Its real progress, as it arrives: EmulatorJS shows it (a core is megabytes).
        const progress = (loaded, total) => this.dispatchEvent(new ProgressEvent('progress', { lengthComputable: total > 0, loaded, total }));
        data(rel, progress).then(({ bytes, content_type }) => {
          const ct = content_type || 'application/octet-stream';
          const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
          let val = u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength);
          if (this.responseType === 'blob') val = new Blob([u8], { type: ct });
          else if (this.responseType === 'text' || !this.responseType) val = new TextDecoder().decode(u8);
          else if (this.responseType === 'json') val = JSON.parse(new TextDecoder().decode(u8));
          const define = (k, v) => Object.defineProperty(this, k, { value: v, configurable: true });
          define('status', 200);
          define('statusText', 'OK');
          define('readyState', 4);
          define('response', val);
          if (typeof val === 'string') define('responseText', val);
          define('getAllResponseHeaders', () => `content-type: ${ct}\r\n`);
          define('getResponseHeader', (h) => (String(h).toLowerCase() === 'content-type' ? ct : null));
          this.dispatchEvent(new ProgressEvent('progress', { lengthComputable: true, loaded: u8.byteLength, total: u8.byteLength }));
          this.dispatchEvent(new Event('readystatechange'));
          this.dispatchEvent(new ProgressEvent('load', { lengthComputable: true, loaded: u8.byteLength, total: u8.byteLength }));
          this.dispatchEvent(new ProgressEvent('loadend', { lengthComputable: true, loaded: u8.byteLength, total: u8.byteLength }));
        }, (err) => {
          console.error(`[emulatorjs-integration] Failed to load data/${rel}:`, err);
          because(err);
          Object.defineProperty(this, 'status', { value: 404, configurable: true });
          Object.defineProperty(this, 'readyState', { value: 4, configurable: true });
          this.dispatchEvent(new Event('readystatechange'));
          this.dispatchEvent(new ProgressEvent('error'));
          this.dispatchEvent(new ProgressEvent('loadend'));
        });
      }
    };
  }

  async _loadScript(rel, { bytes }) {
    const url = URL.createObjectURL(new Blob([bytes], { type: 'text/javascript' }));
    this._blobUrls.push(url);
    await new Promise((resolve, reject) => {
      const s = document.createElement('script');
      s.src = url;
      s.onload = resolve;
      s.onerror = () => reject(new Error(`Failed to load EmulatorJS script: ${rel}`));
      document.head.append(s);
    });
  }

  /** The close's work: `save()` (whether all was kept). The first close
   *  that can't keep it all is held, with a notice and a Retry; closing
   *  again leaves without it. */
  _keeper(stage, save) {
    const host = this._host;
    let held = false;
    let notice = null;
    const tell = () => {
      notice = host.failed("Your saves or settings weren't kept", 'close again to leave without them', retry);
      notice.classList.add('emulator-notice');
      stage.append(notice);
    };
    const retry = async () => {
      notice.remove();
      if (await save()) host.toast('Your saves and settings are kept');
      else tell();
    };
    return async () => {
      if (await save()) return true;
      if (held) return true;
      held = true;
      tell();
      return false;
    };
  }

  /** What the user keeps (keep.js), listed in `panel`, each deletable; the
   *  running game's states loadable; a second copy (a conflict, kept both)
   *  its own entry, said so, kept over its document or deleted. */
  async _showKept(panel, keep, playing) {
    const host = this._host;
    const { el } = host;
    const again = () => this._showKept(panel, keep, playing);
    panel.replaceChildren(el('div', { class: 'muted text-sm' }, 'Reading what is kept for you…'));
    let rows;
    try {
      rows = await keep.keptList(host);
    } catch (err) {
      panel.replaceChildren(host.failed("Couldn't load what's kept for you", err, again));
      return;
    }
    playing.markTwice(rows.some((r) => r.conflict && playing.game.owns(r)));
    panel.replaceChildren(
      el('strong', {}, 'Kept for you on the server'),
      rows.length
        ? el('ul', {}, rows.map((r) => this._keptRow(r, keep, playing, again)))
        : el('div', { class: 'muted text-sm' }, 'Nothing yet.'),
    );
  }

  /** One of `_showKept`'s rows, with what can be done with it. */
  _keptRow(r, keep, { game, settings, ejs }, again) {
    const host = this._host;
    const { el } = host;
    const label = keep.keptLabel(r);
    const act = (what, done) => async () => {
      try {
        await done();
      } catch (err) {
        console.error(`[emulatorjs-integration] Could not ${what}:`, err);
        host.toast(`Could not ${what} ${label}: ${(err && err.message) || err}`, true);
      }
      again();
    };
    const remove = act('delete', async () => {
      if (!(await host.confirm(`Delete ${label}? It can't be undone.`))) return;
      await keep.forget(host, r);
      host.toast(`Deleted ${label}`);
    });
    const keepIt = act('keep', async () => {
      const over = keep.keptLabel({ ...r, key: r.conflict.of, conflict: null });
      if (!(await host.confirm(`Keep ${label}? It replaces ${over}, which can't be undone.`))) return;
      await keep.keepCopy(host, r);
      let later = r.collection === 'settings';
      if (game.owns(r)) later = !(await game.reload(ejs, r));
      if (r.collection === 'settings') await settings.load();
      host.toast(later ? `Kept ${label}: in use from the next launch` : `Kept ${label}`);
    });
    const button = (text, onclick) => el('button', { type: 'button', class: 'btn btn-xs', onclick }, text);
    return el('li', {}, [
      el('span', {}, label),
      el('span', { class: 'muted text-xs' }, host.bytes(r.bytes)),
      r.collection === 'saves' && game.owns(r) ? button('Load', () => game.load(ejs, r)) : null,
      r.conflict ? button('Keep', keepIt) : null,
      button('Delete', remove),
    ].filter(Boolean));
  }

  /** Those of a game's `discs` to load: all, changed in EmulatorJS's own
   *  menu, or where its core takes no playlist (`opens`) or they're more
   *  than a page holds, the one the user chooses. */
  async _discs(disc, assets, discs, opens) {
    const size = assets.reduce((sum, a) => sum + (a.size_bytes || 0), 0);
    if (discs.length === 1 || (opens.includes('m3u') && size <= disc.AT_ONCE)) return discs;
    const { el } = this._host;
    return new Promise((resolve) => {
      const choices = discs.map((d, i) => el('button', { type: 'button', class: 'btn', onclick: () => resolve([d]) }, `${i + 1}: ${d.filename}`));
      this.replaceChildren(el('div', { class: 'notice m-12' }, [el('p', {}, 'Which disc?'), ...choices]));
    });
  }

  async _render() {
    const host = this._host;
    const { el } = host;
    this._leaveStart();
    const loading = host.viewerLoading('Fetching game ROM assets…');
    this.replaceChildren(loading.node);

    try {
      const [{ assets: all = [] }, romMod, keep, cores, { readFirmware }, { watchStart }, disc] = await Promise.all([
        host.itemAssets(), host.module('rom.js'), host.module('keep.js'), host.module('cores.js'), host.module('firmware.js'), host.module('start.js'), host.module('disc.js'),
      ]);
      this._cores = cores;
      const assets = disc.inPlace(host.context && host.context.files, all);
      const files = assets.map(({ filename = '', content_type = '' }) => ({ filename, content_type }));
      const picked = await host.call('POST', 'game', { body: { types: (host.context && host.context.asset_types) || [], files } });
      if (!picked) {
        const had = assets.map((a) => a.filename).filter(Boolean).join(', ') || 'none';
        this._stopped("This game can't be opened", `none of its files is one EmulatorJS opens (${had})`);
        return;
      }
      const [rom, info] = [assets[picked.file], picked.system];
      if (picked.firmware.missing) {
        this._stopped("This game can't be opened", picked.firmware.missing);
        return;
      }
      const discs = await this._discs(disc, assets, disc.discsOf(assets, rom, info.opens), info.opens);
      this.replaceChildren(loading.node);
      const broken = await disc.brokenOf(host, discs);
      if (broken) {
        this._stopped("This game can't be opened", broken);
        return;
      }

      // Its core's report is small: whether the cores are approved, and can
      // be reached, is known before anything else is.
      loading.update(`Checking the ${info.label} core…`);
      const report = `cores/reports/${info.core}.json`;
      await cores.ready(host, report);
      this._ready.add(report);

      // What's kept is read first: one that can't be, isn't written over.
      // With what else the start needs: a busy server is asked fewer times in turn.
      loading.update('Reading your saves, emulator settings and EmulatorJS…');
      const title = (host.context && host.context.title) || rom.filename || 'Game';
      const settings = keep.keptSettings(host);
      const game = keep.keptGame(host, { game: romMod.saveKeyFor(host.context, rom), title, file: rom.filename, folder: romMod.folderOf(host.context && host.context.files, rom.filename) });
      const [cssAsset, script] = await Promise.all([
        host.uiBytes('data/emulator.min.css'),
        typeof window.EmulatorJS === 'function' ? null : host.uiBytes('data/emulator.min.js'),
        settings.load(),
        game.read(),
      ]);

      const reading = (name, got, size) => loading.update(`Reading ${name}…`, got, size);
      const firmware = await readFirmware(host, keep.base64ToBytes, info.system, picked.firmware.files, reading);
      const several = await disc.given(assets, discs, (asset) => disc.readWhole(host, asset, reading));
      this._own = several && several.bytes;
      const gameUrl = several
        ? romMod.namedUrl(`${DATA_ORIGIN}${OWN.slice(0, -1)}`, { filename: several.name })
        : romMod.namedUrl((await host.assetGrantUrl(discs[0].id)).url, discs[0]);

      loading.update(`Loading EmulatorJS (${info.label})…`);
      const backed = ensureStorage(settings.storage, keep.memoryStorage);
      this._installDataFetchBridge(host);

      host.injectStyle('emulatorjs-integration-ejs', new TextDecoder().decode(cssAsset.bytes));

      if (script) await this._loadScript('emulator.min.js', script);

      const mount = el('div', { id: 'ejs-player', class: 'emulator-mount' });
      const controlsBtn = el('button', {
        type: 'button',
        class: 'emulator-controls-toggle',
        'aria-pressed': 'false',
        title: 'Toggle on-screen virtual gamepad',
      }, 'On-screen controls');
      const keptBtn = el('button', {
        type: 'button',
        class: 'emulator-controls-toggle emulator-kept-toggle',
        'aria-pressed': 'false',
        title: "Your in-game saves, save states and settings, kept on the server",
      }, 'Saves');
      const status = el('div', { class: 'emulator-status', role: 'status', hidden: true });
      const stage = el('div', { class: 'emulator-stage' }, [mount, controlsBtn, keptBtn, status]);
      this.replaceChildren(stage);
      this._watchCore(stage, info.label);

      const ejs = new window.EmulatorJS('#ejs-player', {
        gameUrl,
        dataPath: DATA_ORIGIN,
        system: info.system,
        gameName: title,
        startOnLoad: true,
        disableDatabases: true,
        threads: info.threads === true,
        externalFiles: { ...firmware, ...(several && several.files) },
        // Its settings, where the window's storage is the user's (framed).
        disableLocalStorage: !backed,
      });
      this._watchStart(ejs, stage, mount, watchStart, rom.size_bytes ? `${rom.filename}, ${host.bytes(rom.size_bytes)}` : rom.filename);
      // Said on the button for as long as it's so: a toast is soon gone.
      const markTwice = (twice) => { keptBtn.textContent = twice ? 'Saves: kept twice, choose one' : 'Saves'; };
      markTwice(game.twice);
      // A state can be many megabytes: how far it's got, while it goes.
      const going = (what) => { status.hidden = !what; status.textContent = what || ''; };
      game.attach(ejs, () => markTwice(true), going);
      this._closing = this._keeper(stage, () => Promise.all([game.finish(ejs), settings.flush()]).then((all) => all.every(Boolean)));

      // The on-screen pad, hidden until asked for. EmulatorJS shows and
      // hides it through toggleVirtualGamepad (its own setting does, on a
      // touch screen), so the button follows every call, whoever makes it.
      let controlsShown = false;
      const toggle = ejs.toggleVirtualGamepad;
      ejs.toggleVirtualGamepad = (show) => {
        toggle(show);
        controlsShown = Boolean(show);
        controlsBtn.setAttribute('aria-pressed', String(controlsShown));
      };
      bridgeMouseToTouch(ejs.virtualGamepad);
      controlsBtn.addEventListener('click', () => ejs.toggleVirtualGamepad(!controlsShown));

      const panel = el('div', { class: 'emulator-kept', hidden: true });
      stage.append(panel);
      keptBtn.addEventListener('click', () => {
        panel.hidden = !panel.hidden;
        keptBtn.setAttribute('aria-pressed', String(!panel.hidden));
        if (!panel.hidden) this._showKept(panel, keep, { game, settings, ejs, markTwice });
      });
    } catch (err) {
      this._stopped('Could not launch emulator', err);
    }
  }
}

if (!customElements.get('palantarr-emulator')) {
  customElements.define('palantarr-emulator', PalantarrEmulatorElement);
}
