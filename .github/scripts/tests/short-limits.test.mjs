// What counts as a short time limit on what's meant to come, and what
// doesn't: short-limits.mjs over one of each, by the lines it names.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { inTests, testsOf } from '../short-limits.mjs';

const lines = (text) => inTests(text).map((f) => f.line);

test('a wait held to a short limit is found, however it is asked for', () => {
  assert.deepEqual(lines('let a = tokio::time::timeout(Duration::from_secs(5), work).await.unwrap();'), [1]);
  assert.deepEqual(lines('let done = timeout(std::time::Duration::from_millis(300), work).await;\nassert!(done.is_ok(), "waited");'), [1]);
  assert.deepEqual(lines('assert!(rx.recv_timeout(Duration::from_secs(30)).is_ok());'), [1]);
  assert.deepEqual(lines('let last = eventually_within(Duration::from_secs(10), EVERY, probe, done).await;'), [1]);
  assert.deepEqual(lines('ask.timeout(Duration::from_millis(300)).send().await.expect("answered");'), [1]);
});

test('its length is read through a constant or a name of the same file', () => {
  assert.deepEqual(lines('const WITHIN: Duration = Duration::from_secs(10);\nasync fn a() { timeout(WITHIN, work).await.unwrap(); }'), [1, 2]);
  assert.deepEqual(lines('let limit = Duration::from_millis(200);\ntimeout(limit * 4, work).await.unwrap();'), [2]);
  assert.deepEqual(lines('const WITHIN: Duration = Duration::from_secs(90);\nasync fn a() { timeout(WITHIN, work).await.unwrap(); }'), []);
});

test('a time taken held under a short one is found', () => {
  assert.deepEqual(lines('assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());'), [1]);
  assert.deepEqual(lines('assert!(\n  ok && started.elapsed() <= Duration::from_millis(1500)\n);'), [2]);
  assert.deepEqual(lines('let took = since.elapsed();\nassert!(took < Duration::from_secs(5));'), [2]);
});

test('a loop asking for a short while is found', () => {
  assert.deepEqual(lines('for _ in 0..50 {\n  if ready() { return; }\n  sleep(Duration::from_millis(100)).await;\n}'), [1]);
  assert.deepEqual(lines('for _ in 0..600 {\n  if ready() { return; }\n  sleep(Duration::from_millis(100)).await;\n}'), []);
  assert.deepEqual(lines('let until = Instant::now() + WITHIN;\nwhile Instant::now() < until {\n  if ready() { return; }\n  sleep(EVERY);\n}\nconst WITHIN: Duration = Duration::from_secs(10);'), [1, 6]);
  assert.deepEqual(lines('let pass = Pass { until: Instant::now() + Duration::from_secs(5) };\npass.run();'), [], 'given to what is tested');
  assert.deepEqual(lines('for _ in 0..3 {\n  save();\n  sleep(Duration::from_millis(100)).await;\n}'), [], 'nothing is asked');
});

test('a minute, and what is not meant to come, are left', () => {
  assert.deepEqual(lines('timeout(Duration::from_secs(60), work).await.unwrap();'), []);
  assert.deepEqual(lines('comes("its answer", work).await;'), []);
  assert.deepEqual(lines('assert!(timeout(Duration::from_millis(50), work).await.is_err(), "it waits");'), []);
  assert.deepEqual(lines('let still = timeout(Duration::from_millis(50), work).await;\nassert!(still.is_err());'), []);
  assert.deepEqual(lines('let e = ask.timeout(Duration::from_millis(100)).send().await.unwrap_err();'), []);
  assert.deepEqual(lines('let ask = ask.timeout(Duration::from_millis(100));\nlet e = ask.send().await.err().expect("no answer");'), []);
  assert.deepEqual(lines('assert!(!eventually_within(Duration::from_secs(1), EVERY, probe, done).await);'), []);
  assert.deepEqual(lines('while let Ok(Some(part)) = timeout(Duration::from_millis(300), r.chunk()).await {}'), [], 'what is said in a moment');
  assert.deepEqual(lines('assert!(took > Duration::from_millis(200), "it waited");'), []);
});

test('one that says why it is short is left, and a comment or a string is no code', () => {
  assert.deepEqual(lines('// short: under the launcher\'s own five seconds\ntimeout(Duration::from_secs(4), work).await.unwrap();'), []);
  assert.deepEqual(lines('// a word on time\ntimeout(Duration::from_secs(4), work).await.unwrap();'), [2]);
  assert.deepEqual(lines('// timeout(Duration::from_secs(4), work).await.unwrap()\nlet s = "timeout(Duration::from_secs(4), work)";'), []);
});

test("only tests are read: a file's own, or all of a test's", () => {
  const src = 'fn a() { timeout(Duration::from_secs(4), work).await.unwrap(); }\n#[cfg(test)]\nmod tests {\n  fn b() { timeout(Duration::from_secs(4), work).await.unwrap(); }\n}\n';
  const found = (path) => testsOf(path, src).map((f) => f.line);
  assert.deepEqual(found('crates/a/src/lib.rs'), [4]);
  assert.deepEqual(found('crates/a/tests/b.rs'), [1, 4]);
  assert.deepEqual(found('crates/sdk/src/testing/files.rs'), [1, 4]);
  assert.deepEqual(found('tests/stack/src/lib.rs'), [1, 4]);
  assert.deepEqual(found('web/app.js'), []);
});
