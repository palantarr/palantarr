import test from 'node:test';
import assert from 'node:assert/strict';
import { attach, isPlaylist, lengthOf, onFailure, tracks, ways } from '../ui/stream.js';

const film = { id: 'f', content_type: 'video/x-matroska', role: 'primary' };
const live = { id: 'live:f', content_type: 'application/vnd.apple.mpegurl', role: 'primary', converts: 'f' };

test("a file plays as it is, and beside it as its server converts it", () => {
  assert.deepEqual(ways([film, live, { id: 'live:g', converts: 'g' }], film), { file: film, converted: live });
  assert.deepEqual(ways([film], film), { file: film, converted: null });
});

test('one kept converted, without its file, is what plays', () => {
  const sub = { id: 's', content_type: 'text/vtt', role: 'subtitle' };
  assert.deepEqual(tracks([film, live, sub]), [film], 'the file, and beside it how else it plays');
  assert.deepEqual(tracks([live, sub]), [live]);
  assert.deepEqual(ways([live, sub], live), { file: live, converted: null });
});

test('what comes with a film plays when picked, after it and no part of it', () => {
  const trailer = { id: 't', content_type: 'video/mp4', kind: 'trailer' };
  const episode = { id: 'e', content_type: 'video/mp4', kind: 'pack', part_id: 's1e1' };
  assert.deepEqual(tracks([trailer, film, live]), [film, trailer]);
  assert.equal(lengthOf([film, trailer]), 1);
  assert.equal(lengthOf([film, episode, trailer]), 2);
  assert.equal(lengthOf([trailer]), 1, 'when that is all there is, it is what plays');
});

test('what a failure to play leads to', () => {
  const now = (more) => onFailure({ code: 4, converted: false, canConvert: true, played: 0, retried: false, ...more });
  assert.equal(now(), 'convert', "a file the browser can't play");
  assert.equal(now({ code: 3 }), 'convert');
  assert.equal(now({ canConvert: false }), 'say');
  assert.equal(now({ converted: true }), 'say', 'converted, and still not: said');
  // A grant ends when it's not used (a film paused over dinner).
  assert.equal(now({ code: 2, played: 90 }), 'again');
  assert.equal(now({ code: 4, played: 90 }), 'again', 'a browser says 4 too when the address is gone');
  assert.equal(now({ code: 2, played: 90, retried: true }), 'say', 'not for ever');
  assert.equal(now({ code: 2, played: 0 }), 'say');
});

test("a playlist is played by the browser that can, else by hls.js; a file is just its address", async () => {
  assert.ok(isPlaylist(live) && !isPlaylist(film));
  const made = [];
  class Hls {
    static isSupported() { return Hls.can; }
    static Events = { ERROR: 'e' };
    constructor(config) { this.config = config; made.push(this); }
    on(name, f) { this.failed = f; }
    loadSource(url) { this.url = url; }
    attachMedia(media) { this.media = media; }
    destroy() { this.gone = true; }
  }
  const media = (native) => ({ canPlayType: () => (native ? 'maybe' : '') });
  const load = async () => ({ default: Hls });

  const file = media(false);
  await attach(file, film, '/g/1', load, () => {});
  assert.equal(file.src, '/g/1');

  Hls.can = true;
  const errors = [];
  const detach = await attach(media(true), live, '/g/2', load, (e) => errors.push(e));
  assert.equal(made[0].url, '/g/2/index.m3u8', 'a session of its own, told from its parts');
  assert.equal(made[0].config.enableWorker, false);
  made[0].failed('e', { fatal: false, type: 'networkError' });
  made[0].failed('e', { fatal: true, type: 'networkError', details: 'fragLoadError' });
  assert.deepEqual(errors.map((e) => [e.code, e.message]), [[2, 'fragLoadError']]);
  detach();
  assert.ok(made[0].gone);

  Hls.can = false;
  const phone = media(true);
  await attach(phone, live, '/g/3', load, () => {});
  assert.equal(phone.src, '/g/3/index.m3u8');
  await assert.rejects(attach(media(false), live, '/g/4', load, () => {}), /can't play a converted/);
});
