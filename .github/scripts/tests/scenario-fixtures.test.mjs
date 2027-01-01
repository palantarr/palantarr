// A scenario's open media comes from others' servers, which fail now and
// then: one failure isn't the run's.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { test } from 'node:test';

import { fetched } from '../../../tests/e2e/scenario/fixtures.mjs';

/** What `fetched` makes of a server answering `statuses` in turn, and how
 *  often it asked. */
async function asked(...statuses) {
  return askedWithin(undefined, ...statuses);
}

/** The same, one that says nothing for `quiet` ms given up on: 'silent'
 *  answers nothing at all, 'stalled' some of it, neither closing. */
async function askedWithin(quiet, ...statuses) {
  let asks = 0;
  const server = createServer((req, res) => {
    const status = statuses[Math.min(asks++, statuses.length - 1)];
    if (!status) return req.socket.destroy();
    if (status === 'silent') return undefined;
    if (status === 'stalled') return res.writeHead(200).write('a b');
    return res.writeHead(status).end('a book');
  }).listen(0, '127.0.0.1');
  await new Promise((up) => server.once('listening', up));
  try {
    const got = await fetched(`http://127.0.0.1:${server.address().port}/book`, {}, [1, 1, 1], quiet).then(String, (e) => e.message.replace(/^.*book: /, ''));
    return [got, asks];
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

test('a server that fails, drops the connection or is busy is asked again', async () => {
  assert.deepEqual(await asked(500, 0, 429, 200), ['a book', 4]);
});

test('one that goes quiet without closing, before its answer or part way, is asked again', async () => {
  assert.deepEqual(await askedWithin(100, 'silent', 'stalled', 200), ['a book', 3]);
  assert.deepEqual(await askedWithin(50, 'stalled'), ['nothing came for 0.05s', 4]);
});

test('one that goes on failing is given up on, and says how', async () => {
  assert.deepEqual(await asked(503), ['HTTP 503', 4]);
});

test("a file that isn't there isn't asked for again", async () => {
  assert.deepEqual(await asked(404), ['HTTP 404', 1]);
});
