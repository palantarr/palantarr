import test from 'node:test';
import assert from 'node:assert/strict';
import { present } from '../ui/session.js';

/** A media element, as far as it's read here. */
class Media extends EventTarget {
  constructor() { super(); Object.assign(this, { currentTime: 12, duration: 600, playbackRate: 1.5, paused: true, videoWidth: 0 }); }
  play() { this.paused = false; this.dispatchEvent(new Event('play')); return Promise.resolve(); }
  pause() { this.paused = true; this.dispatchEvent(new Event('pause')); }
}
class Metadata { constructor(of) { Object.assign(this, of); } }
/** A browser's media session, that doesn't know `unknown` actions. */
const browser = (unknown = []) => ({
  metadata: null, playbackState: 'none', position: null, handlers: {},
  setActionHandler(action, f) { if (unknown.includes(action)) throw new TypeError(action); this.handlers[action] = f; },
  setPositionState(p) { this.position = p; },
});
const about = { title: 'Orbital Podcast', artist: 'Intro', artwork: 'blob:art' };

test("the system is told what plays, where it is, and its keys work it", () => {
  const [media, session, went] = [new Media(), browser(), []];
  present(media, about, { seek: (by) => went.push(by), next: () => went.push('next') }, session, Metadata);
  assert.deepEqual({ ...session.metadata }, { title: 'Orbital Podcast', artist: 'Intro', artwork: [{ src: 'blob:art' }] });
  session.handlers.play();
  assert.equal(session.playbackState, 'playing');
  assert.deepEqual(session.position, { duration: 600, position: 12, playbackRate: 1.5 });
  session.handlers.pause();
  assert.equal(session.playbackState, 'paused');
  session.handlers.seekbackward();
  session.handlers.seekforward();
  session.handlers.nexttrack();
  assert.deepEqual(went, [-15, 30, 'next']);
  assert.equal(session.handlers.previoustrack, null, 'no track before: no key');
  session.handlers.seekto({ seekTime: 40 });
  assert.equal(media.currentTime, 40);
});

test('over, nothing is left of it; a stream with no end yet has no place to tell', () => {
  const [media, session] = [new Media(), browser(['seekto'])];
  media.duration = Infinity;
  const over = present(media, about, { seek: () => {} }, session, Metadata);
  media.play();
  assert.equal(session.position, null);
  over(true);
  assert.equal(session.playbackState, 'playing', 'another track comes next');
  media.pause();
  assert.equal(session.playbackState, 'playing', "and the last one's end isn't told");
  over();
  assert.deepEqual([session.metadata, session.playbackState, session.handlers.play], [null, 'none', null]);
  media.play();
  assert.equal(session.playbackState, 'none', 'and it no longer listens');
});

test('a browser with no media session plays on without', () => {
  present(new Media(), about, { seek: () => {} }, undefined, undefined)();
});
