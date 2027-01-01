// What counts as a failure swallowed, and what doesn't: silent-failures.mjs
// over one of each, by the lines it names.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compare, inRust, inScript } from '../silent-failures.mjs';

const lines = (read) => (text) => read(text).map((f) => f.line);
const script = lines(inScript);
const rust = lines(inRust);

test('a catch that says nothing is found: empty, a default, or a different way on', () => {
  assert.deepEqual(script('try { await a(); } catch {}'), [1]);
  assert.deepEqual(script('try {\n  await a();\n} catch (e) { /* never mind */ }'), [3]);
  assert.deepEqual(script('async function f() {\n  try { return await a(); } catch (e) { return []; }\n}'), [2]);
  assert.deepEqual(script('try { save(JSON.parse(x)); } catch { x = null; }'), [1]);
  assert.deepEqual(script('try { await a(); } catch (e) { if (e.status === 404) return null; }'), [1], 'asked which, never told');
});

test('a promise whose failure goes nowhere is found', () => {
  assert.deepEqual(script('a().catch(() => {});'), [1]);
  assert.deepEqual(script('const x = await a()\n  .catch(() => null);'), [2]);
  assert.deepEqual(script('a().catch((e) => []);'), [1]);
  assert.deepEqual(script('a().catch(function (e) { done = true; });'), [1]);
  assert.deepEqual(script('a().then((x) => draw(x), () => {});'), [1]);
});

test('one shown, logged or passed on is not', () => {
  for (const told of [
    "try { await a(); } catch (e) { console.error('a:', e); }",
    'try { await a(); } catch (e) { host.toast(`Not done: ${e.message}`, true); }',
    'try { await a(); } catch (e) { box.replaceChildren(failed("Couldn\'t load", e, again)); }',
    'try { await a(); } catch (e) { clear(); throw e; }',
    'try { await a(); } catch (e) { why = e; }',
    'a().catch((e) => reject(e));',
    'a().catch(tell);',
    'a().then((x) => draw(x));',
    'try { a(); } finally { done(); }',
  ]) assert.deepEqual(script(told), [], told);
});

test('whether a text is a web address is an answer, not a failure', () => {
  assert.deepEqual(script('try { return new URL(x).host; } catch { return null; }'), []);
  assert.deepEqual(script('try { return decodeURIComponent(x); } catch { return x; }'), []);
  assert.deepEqual(script('try { return await a(new URL(x)); } catch { return null; }'), [1]);
});

test("a fetch whose status isn't looked at is found", () => {
  assert.deepEqual(script('async function f() {\n  const r = await fetch(u);\n  return r.json();\n}'), [2]);
  assert.deepEqual(script('async function f() {\n  const r = await fetch(u);\n  if (!r.ok) throw new Error(r.status);\n  return r.json();\n}'), []);
  assert.deepEqual(script('x = fetch(u).then((r) => (r.ok ? r.text() : Promise.reject(new Error(r.status))));'), []);
  assert.deepEqual(script('class A {\n  async fetch(n) { return this.get(n); }\n  b() { return this.fetch(1); }\n}'), [], "a method of that name isn't it");
});

test('"Loading…" with no way to an error is found', () => {
  assert.deepEqual(script("function f(box) {\n  box.text = 'Loading…';\n  read().then((x) => draw(box, x));\n}"), [2]);
  assert.deepEqual(script("async function f(box) {\n  box.text = 'Loading…';\n  try { draw(box, await read()); } catch (e) { box.replaceChildren(failed('x', e, f)); }\n}"), []);
  assert.deepEqual(script('// Says "Loading…" until then.\nf();'), []);
});

test('one that says why is passed over, there or on the line above; a marker with no reason is not', () => {
  assert.deepEqual(script('try { await a(); } catch { /* told: storage blocked */ }'), []);
  assert.deepEqual(script('a().catch(() => null); // told: by b(), which awaits it too'), []);
  assert.deepEqual(script('// told: by b().\na().catch(() => null);'), []);
  assert.deepEqual(script('a().catch(() => null); // told:'), [1]);
  assert.deepEqual(script("a('// told: in a string').catch(() => null);"), [1]);
  assert.deepEqual(script('// told: by b().\n\na().catch(() => null);'), [3]);
});

test("strings, templates, comments and patterns aren't code", () => {
  assert.deepEqual(script("const s = 'try {} catch {}';"), []);
  assert.deepEqual(script('// a().catch(() => {})'), []);
  assert.deepEqual(script('const r = /["\'`]/; a().catch(() => {});'), [1]);
  assert.deepEqual(script('const t = `it\'s ${x ? `${y}` : "}"} here`; a().catch(() => {});'), [1]);
});

test('a failed read, call or write dropped in Rust is found', () => {
  assert.deepEqual(rust('let _ = std::fs::remove_file(&p);'), [1]);
  assert.deepEqual(rust('let _ = s.store.put(&x).await;'), [1]);
  assert.deepEqual(rust('let x = s.store.all().await.unwrap_or_default();'), [1]);
  assert.deepEqual(rust('let x = host\n    .get(&url)\n    .await\n    .map(|r| r.items)\n    .unwrap_or_default();'), [1]);
  assert.deepEqual(rust('let x = get(&url).await.ok()?;'), [1]);
  assert.deepEqual(rust('let n = std::fs::metadata(p).unwrap_or(none);'), [1]);
  assert.deepEqual(rust('if let Ok(x) = get(&url).await {\n    keep(x);\n}'), [1]);
  assert.deepEqual(rust('let x = s.inner.lock().await.get(&url).await.unwrap_or_default();'), [1]);
});

test('one logged, passed on or asked for nothing outside is not', () => {
  for (const told of [
    'let x = s.store.all().await.inspect_err(|e| tracing::warn!(error = %e, "none")).unwrap_or_default();',
    'let _ = s.store.put(&x).await?;',
    'let x = s.store.all().await?.pop().unwrap_or_default();',
    'let x = timeout(d, get(&url)).await.unwrap_or_else(|_| Err(Failure::timed_out()));',
    'if let Ok(x) = get(&url).await { keep(x) } else { tracing::warn!("not kept") }',
    'let x = settings.get("a").cloned().unwrap_or_default();',
    'let n: u64 = text.parse().unwrap_or(0);',
    'let _ = tx.send(step).await;',
    'let _ = stopped.await;',
    'let x = s.inner.lock().await.all.get(id).cloned().unwrap_or_default();',
    'discard(&part);',
    'let x = spawn_blocking(move || work()).await.unwrap_or_default();',
    'let _ = h.store().put(LOG, &key, &entry, Expect::Any).await;',
    'let s = "let _ = std::fs::remove_file(&p);";',
    'let _ = std::fs::remove_file(&p); // told: by the sweep at the next start',
  ]) assert.deepEqual(rust(told), [], told);
});

test("a file's tests aren't read, what follows them is", () => {
  const text = "#[cfg(test)]\nmod tests {\n    fn a() {\n        let _ = std::fs::remove_file('{');\n    }\n}\nfn b() {\n    let _ = std::fs::remove_file(p);\n}";
  assert.deepEqual(rust(text), [8]);
});

test('the baseline knows one by its file and text: a new one fails, and so does one gone', () => {
  const one = { path: 'a.rs', text: 'let _ = fs::remove_file(p)' };
  const other = { path: 'b.rs', text: one.text };
  const moved = { ...one, line: 90 };
  assert.deepEqual(compare([one], [moved]), { added: [], gone: [] });
  assert.deepEqual(compare([one], [moved, other]), { added: [other], gone: [] });
  assert.deepEqual(compare([one], [one, one]).added, [one], 'the same text twice is two');
  assert.deepEqual(compare([one, other], [one]), { added: [], gone: [other] });
});
