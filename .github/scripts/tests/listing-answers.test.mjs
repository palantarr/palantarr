// What a plugin's upstream answers while its listing's pictures are taken.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { answerTo, recorded, requestKey } from '../../../crates/sdk/e2e/answers.mjs';

test("a request is known by its method, path and query pairs in order", () => {
  assert.equal(requestKey('GET', '/api?mode=queue&apikey=k'), 'GET /api?apikey=k&mode=queue');
  assert.equal(requestKey('GET', '/api?'), 'GET /api');
});

test('a request is answered by its body, its query, its path, then a pattern', () => {
  const answers = {
    'POST /list {"page": 1}': 'by its body',
    'GET /list?a=1&b=2': 'by its query',
    'GET /list': 'by its path',
    like: [[/^\/art\/(.+)$/, ({ match }) => match[1]]],
  };
  const ask = (method, target, body) => answerTo(answers, { method, target, body });
  assert.equal(ask('POST', '/list', '{"page":\n 1}'), 'by its body');
  assert.equal(ask('GET', '/list?b=2&a=1'), 'by its query');
  assert.equal(ask('GET', '/list?b=3'), 'by its path');
  assert.equal(ask('GET', '/art/a%20b.png'), 'a b.png');
  assert.equal(ask('GET', '/nothing'), undefined);
});

test("a function is given what was asked", () => {
  assert.equal(answerTo({ 'GET /api': ({ query }) => query.get('cmd') }, { method: 'GET', target: '/api?cmd=list' }), 'list');
});

test("a plugin's recorded answers are read by their request", (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'answers-'));
  t.after(() => rmSync(dir, { recursive: true }));
  writeFileSync(path.join(dir, 'api-list.json'), JSON.stringify({ request: 'GET /api/list', status: 200, answer: [{ id: 1 }], set_cookie: ['s=1'] }));
  assert.deepEqual(recorded(pathToFileURL(dir)), { 'GET /api/list': { status: 200, body: [{ id: 1 }], cookies: ['s=1'] } });
});
