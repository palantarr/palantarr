// A session recorded as its player was sent it (docs/developing/plugins/sessions.md),
// whatever plugin runs it: its pictures as stills and its sound as plain
// samples, each at its time, for ffmpeg to make a clip of. The static demo
// shows such a clip where it has no server (.github/demo-media.json).
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const HEADER_BYTES = 12;
const [PICTURE, SOUND] = [1, 2];
const seconds = (micros) => micros / 1e6;

/** A WAV file of 16-bit `pieces` (`{ at, data }`, `at` in seconds), each at
 *  its time or straight after the one before, silence where there's none. */
export function wav({ rate, channels }, pieces, from, to) {
  const block = channels * 2;
  const at = (s) => Math.max(0, Math.round((s - from) * rate)) * block;
  const sound = Buffer.alloc(at(to));
  let next = 0;
  for (const { at: start, data } of pieces.filter((p) => p.at >= from && p.at < to)) {
    // A piece a little early or late is one of a run.
    const begins = Math.abs(at(start) - next) < rate * block * 0.1 ? next : at(start);
    data.copy(sound, begins);
    next = begins + data.length;
  }
  const head = Buffer.alloc(44);
  head.write('RIFF', 0);
  head.writeUInt32LE(36 + sound.length, 4);
  head.write('WAVEfmt ', 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(channels, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * block, 28);
  head.writeUInt16LE(block, 32);
  head.writeUInt16LE(16, 34);
  head.write('data', 36);
  head.writeUInt32LE(sound.length, 40);
  return Buffer.concat([head, sound]);
}

/** ffmpeg's list of `pictures` (`{ at, name }`), each shown until the next,
 *  the last until `to`. */
export function pictureList(pictures, to) {
  const lines = pictures.map(({ at, name }, i) => `file ${name}\nduration ${((pictures[i + 1]?.at ?? to) - at).toFixed(6)}`);
  return `ffconcat version 1.0\n${lines.join('\n')}\n`;
}

/** Records the session `page` opens next. `save(dir)` writes its pictures,
 *  `pictures.txt` (their times) and `sound.wav`, and answers how many
 *  pictures and seconds there are. */
export async function recordSession(page) {
  // Without these the player asks for stills and samples: whole, each alone.
  await page.addInitScript(() => { delete globalThis.VideoDecoder; delete globalThis.AudioDecoder; });
  const got = { codec: null, sound: null, pictures: [], samples: [] };
  page.on('websocket', (socket) => socket.on('framereceived', ({ payload }) => {
    if (typeof payload === 'string') {
      const m = JSON.parse(payload);
      if (m.type === 'picture') got.codec = m.codec;
      if (m.type === 'sound') got.sound = m;
      return;
    }
    const piece = { at: seconds(Number(payload.readBigUInt64BE(4))), data: payload.subarray(HEADER_BYTES) };
    if (payload[0] === PICTURE) got.pictures.push(piece);
    if (payload[0] === SOUND) got.samples.push(piece);
  }));
  return {
    save(dir) {
      if (!got.pictures.length) throw new Error('nothing was recorded: no session sent a picture');
      mkdirSync(dir, { recursive: true });
      const from = got.pictures[0].at;
      const to = got.pictures.at(-1).at + 0.04;
      const pictures = got.pictures.map(({ at, data }, i) => {
        const name = `${String(i).padStart(5, '0')}.${got.codec}`;
        writeFileSync(path.join(dir, name), data);
        return { at, name };
      });
      writeFileSync(path.join(dir, 'pictures.txt'), pictureList(pictures, to));
      if (got.sound) writeFileSync(path.join(dir, 'sound.wav'), wav(got.sound, got.samples, from, to));
      return { pictures: pictures.length, seconds: to - from };
    },
  };
}
