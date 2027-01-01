import test from 'node:test';
import assert from 'node:assert/strict';
import { PLAYBACK_RATES, audioArtwork, clampSeek, formatRate, progressCursor, progressPosition, resumePoint, resumeSeconds, srtToVtt } from '../ui/srt.js';

test('srtToVtt converts timestamps, strips cue numbers and BOM, and prepends WEBVTT', () => {
  const srt = '\uFEFF1\r\n00:00:01,500 --> 00:00:04,250\r\nHello, world!\r\n\r\n2\r\n00:01:02,000 --> 00:01:05,125\r\nSecond line\r\n';
  const vtt = srtToVtt(srt);
  assert.equal(
    vtt,
    'WEBVTT\n\n00:00:01.500 --> 00:00:04.250\nHello, world!\n\n00:01:02.000 --> 00:01:05.125\nSecond line\n',
  );
});

test('a cursor names its track and the second in it', () => {
  assert.equal(progressCursor(3, 125.9, 5), '3:125:5');
  assert.equal(progressCursor(0, NaN, 1), '0:0:1');
});

test('the position is across every track, not within one', () => {
  assert.equal(progressPosition(0, 4, 30, 60), 0.125);
  assert.equal(progressPosition(2, 4, 0, 60), 0.5);
  assert.equal(progressPosition(1, 2, 10, 0), 0.5, 'no duration yet: the track start');
});

test('resuming picks the saved track, and the second in it', () => {
  assert.deepEqual(resumePoint([{ cursor: '3:125:5', position: 0.6 }], 5), { track: 3, seconds: 125 });
  assert.equal(resumePoint([{ cursor: '3:125:5', finished: true }], 5), null, 'finished: from the start');
  assert.equal(resumePoint([], 5), null);
  assert.equal(resumePoint([{ cursor: '9:10:5' }], 5), null, 'no such track');
  assert.equal(resumePoint([{ cursor: '3:125:5' }], 8), null, 'another copy, of other files: not whichever is third there');
  assert.equal(resumePoint([{ cursor: 'junk' }], 5), null);
});

test('without a cursor, the position finds the track and the fraction into it', () => {
  assert.deepEqual(resumePoint([{ position: 0.625 }], 4), { track: 2, fraction: 0.5 });
  assert.deepEqual(resumePoint([{ position: 0.25 }], 1), { track: 0, fraction: 0.25 });
});

test('the resume point applies to its own track only', () => {
  assert.equal(resumeSeconds({ track: 3, seconds: 125 }, 3, 1000), 125);
  assert.equal(resumeSeconds({ track: 3, seconds: 125 }, 4, 1000), 0, 'another track starts at 0');
  assert.equal(resumeSeconds({ track: 2, fraction: 0.5 }, 2, 400), 200);
  assert.equal(resumeSeconds(null, 0, 400), 0);
});

test('clampSeek bounds relative skips to [0, duration] and handles unknown duration', () => {
  assert.equal(clampSeek(10, -15, 200), 0);
  assert.equal(clampSeek(50, -15, 200), 35);
  assert.equal(clampSeek(185, 30, 200), 200);
  assert.equal(clampSeek(10, 30, NaN), 40);
  assert.equal(clampSeek(5, -15, 0), 0);
});

test('PLAYBACK_RATES and formatRate cover 0.75x through 2x', () => {
  assert.deepEqual(PLAYBACK_RATES, [0.75, 1, 1.25, 1.5, 2]);
  assert.equal(formatRate(0.75), '0.75×');
  assert.equal(formatRate(1), '1×');
  assert.equal(formatRate(1.5), '1.5×');
  assert.equal(formatRate(2), '2×');
});

test('audioArtwork prefers poster artwork, falls back to image, then null', () => {
  assert.equal(audioArtwork({ artwork: { poster: '/p.jpg' }, image: '/i.jpg' }), '/p.jpg');
  assert.equal(audioArtwork({ image: '/i.jpg' }), '/i.jpg');
  assert.equal(audioArtwork({}), null);
});
