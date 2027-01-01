import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { frameAllow } from '../../../web/lib/frame-policy.js';

const SCRIPT = readFileSync(new URL('../android/src/main/res/raw/palantarr_media.js', import.meta.url), 'utf8');
const VIEWING = readFileSync(new URL('../android/src/main/res/raw/palantarr_viewing.js', import.meta.url), 'utf8');
const settled = () => new Promise((resolve) => { setTimeout(resolve, 0); });

/** A frame of the app's WebView that ran the script; `sent`, what it told the app. */
function frame({ has = {}, bridge = true } = {}) {
  const sent = [];
  class Video { requestFullscreen() { this.full = true; return Promise.resolve(); } }
  const window = Object.assign(new EventTarget(), { HTMLVideoElement: Video });
  const document = { exitFullscreen: async () => { document.left = true; }, fullscreenElement: null };
  const app = { postMessage: (text) => sent.push(JSON.parse(text)) };
  if (bridge) window.palantarrMedia = app;
  const context = { window, document, navigator: { ...has }, Event, JSON, Promise, queueMicrotask, HTMLVideoElement: Video };
  vm.runInNewContext(SCRIPT, context);
  return { ...context, sent, app, says: (what) => app.onmessage({ data: JSON.stringify(what) }) };
}

test('the app is told of what plays once for what is set together, and its keys come back', async () => {
  const { navigator, window, sent, says } = frame();
  const session = navigator.mediaSession;
  const did = [];
  session.metadata = new window.MediaMetadata({ title: 'T', artist: 'A' });
  session.playbackState = 'playing';
  session.setActionHandler('pause', () => did.push('pause'));
  session.setActionHandler('seekto', (to) => did.push(to.seekTime));
  session.setActionHandler('nexttrack', null);
  session.setPositionState({ duration: 60, position: 5, playbackRate: 1 });
  await settled();
  assert.deepEqual(sent, [{ session: { state: 'playing', title: 'T', artist: 'A', duration: 60, position: 5, rate: 1, actions: ['pause', 'seekto'] } }]);
  says({ action: 'pause' });
  says({ action: 'seekto', seekTime: 9 });
  says({ action: 'nexttrack' });
  assert.deepEqual(did, ['pause', 9]);
  window.dispatchEvent(new Event('pagehide'));
  assert.equal(sent.at(-1).session.state, 'none', 'a viewer closed is over');
});

test('a film is popped out full screen, and told when it is back', async () => {
  const { window, document, sent, says } = frame();
  const video = Object.assign(new window.HTMLVideoElement(), { videoWidth: 1920, videoHeight: 1080 });
  const heard = [];
  video.dispatchEvent = (e) => heard.push(e.type);
  assert.equal(document.pictureInPictureEnabled, true);
  await video.requestPictureInPicture();
  assert.deepEqual([video.full, sent], [true, [{ popOut: { width: 1920, height: 1080 } }]]);
  assert.equal(document.pictureInPictureElement, video);
  document.fullscreenElement = video;
  says({ poppedOut: false });
  assert.deepEqual([document.pictureInPictureElement, document.left, heard], [null, true, ['enterpictureinpicture', 'leavepictureinpicture']]);
});

test('a WebView with its own, or an app that listens to none, is left as it is', () => {
  const own = {};
  assert.equal(frame({ has: { mediaSession: own } }).navigator.mediaSession, own);
  assert.equal(frame({ bridge: false }).navigator.mediaSession, undefined);
});

test("what plays is a viewer's: the app's page says whether one is open, whatever a frame says", () => {
  /** The answer with frames as the app makes them, given `options` each. */
  const viewing = (...options) => {
    const frames = options.map((o) => ({ allow: frameAllow(o) ?? '' }));
    const document = { querySelectorAll: (what) => (what === 'iframe.plugin-frame' ? frames : []) };
    return vm.runInNewContext(VIEWING, { document });
  };
  assert.equal(viewing(), false);
  assert.equal(viewing({}, {}), false, 'views and widgets');
  assert.equal(viewing({}, { mediaOrigin: 'http://palantarr.localhost' }), true);
  assert.equal(viewing({ streamOrigin: 'ws://palantarr.localhost' }), true, "a session's player");
});

test('the app shows, pops out and holds nothing for a frame without asking that first', () => {
  const kotlin = readFileSync(new URL('../android/src/main/java/io/github/palantarr/android/MediaControls.kt', import.meta.url), 'utf8');
  const uses = [...kotlin.matchAll(/^.*(?:PlayingService\.show\(|enterPictureInPictureMode\().*$/gm)].map((m) => m[0].trim());
  assert.equal(uses.length, 2, uses.join('\n'));
  assert.match(kotlin, /ifViewing\(webView, isMain\) \{ viewing ->\s+if \(viewing && !none\) PlayingService\.show\(/);
  assert.match(kotlin, /ifViewing\(webView, isMain\) \{ viewing ->\s+val out = viewing && can && /);
});
