// What stands in for a plugin's upstream answers with (listing.mjs): the
// answers its tests recorded (crates/corpus), and others in their shape.
import { readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** A request's key, as crates/corpus names a recorded one: its method, path
 *  and query pairs in order. */
export function requestKey(method, target) {
  const at = target.indexOf('?');
  if (at < 0) return `${method} ${target}`;
  const pairs = target.slice(at + 1).split('&').filter(Boolean).sort();
  return `${method} ${target.slice(0, at)}${pairs.length ? `?${pairs.join('&')}` : ''}`;
}

/** The answers recorded in the folder at `url`, by their request. */
export function recorded(url) {
  const dir = fileURLToPath(url);
  return Object.fromEntries(readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => {
    const { request, status, answer, set_cookie: cookies } = JSON.parse(readFileSync(path.join(dir, f), 'utf8'));
    return [request, { status, body: answer, cookies }];
  }));
}

/** `answers`' answer to a request: by its method, path and query, with its
 *  body for a write's; else by its method and path alone; else by a pattern
 *  the address matches, decoded (`[pattern, answer]` pairs under `like`). A
 *  function is given what was asked, and the pattern's match. */
export function answerTo({ like = [], ...answers }, { method, target, body = '' }) {
  const key = requestKey(method, target);
  const plain = target.split('?')[0];
  const text = body.trim().replace(/\s+/g, ' ');
  let found = answers[text ? `${key} ${text}` : key] ?? answers[key] ?? answers[`${method} ${plain}`];
  let match;
  if (found === undefined) {
    const asked = decodeURIComponent(target);
    const entry = like.find(([pattern]) => { match = pattern.exec(asked); return match; });
    found = entry?.[1];
  }
  return typeof found === 'function' ? found({ target, body, match, query: new URLSearchParams(target.slice(plain.length)) }) : found;
}
