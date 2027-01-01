// The book server, as whoever runs it has it: claimed, one library, an age
// on each book, a key for palantarr; and what it has.
import { BOOKS as FOLDER } from './places.mjs';
import { BOOKS } from './titles.mjs';

/** Where it is, to palantarr and to this browser alike. */
export const KOMGA = 'http://komga:25600';
const WHO = { email: 'admin@example.com', password: 'password-of-the-scenario' };

async function asked(method, path, { headers = {}, body } = {}) {
  const res = await fetch(`${KOMGA}/api/${path}`, {
    method,
    headers: { ...headers, ...(body ? { 'content-type': 'application/json' } : {}) },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`Komga: ${method} ${path}: HTTP ${res.status} ${await res.text()}`);
  const text = await res.text();
  return text ? JSON.parse(text) : null;
}

const signed = { authorization: `Basic ${Buffer.from(`${WHO.email}:${WHO.password}`).toString('base64')}` };
const series = async () => (await asked('GET', 'v1/series?size=50', { headers: signed })).content.filter((s) => !s.deleted);

/** Whether it answers, past its own start. */
export const ready = () => asked('GET', 'v1/claim').then(() => true, () => false);

/** Sets it up: a key for palantarr. */
export async function setUp() {
  await asked('POST', 'v1/claim', { headers: { 'X-Komga-Email': WHO.email, 'X-Komga-Password': WHO.password } });
  await asked('POST', 'v1/libraries', { headers: signed, body: { name: 'Books', root: FOLDER } });
  const { key } = await asked('POST', 'v2/users/me/api-keys', { headers: signed, body: { comment: 'palantarr' } });
  return key;
}

/** Every book it has, by its series' name; one it has twice is there twice. */
export const has = async () => (await series()).flatMap((s) => Array(s.booksCount).fill(s.name)).sort();

/** Gives each book the age it's for. */
export async function rate() {
  for (const { id, name } of await series()) {
    const { age } = Object.values(BOOKS).find((b) => b.title === name);
    await asked('PATCH', `v1/series/${id}/metadata`, { headers: signed, body: { ageRating: age, ageRatingLock: true } });
  }
}
