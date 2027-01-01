// A stand-in for the comics' catalogue: the scenario's titles, by what the
// integration asks of it, in the shapes of its recorded answers
// (plugins/mangadex-integration/tests/upstream).
import { createServer } from 'node:http';

import { COMICS } from './titles.mjs';

const listed = Object.values(COMICS).filter((c) => c.id);
const ratingOf = (c) => c.listedAs || 'safe';
const entry = (c) => ({
  id: c.id,
  type: 'manga',
  attributes: { title: { en: c.title }, altTitles: [], description: {}, links: {}, originalLanguage: 'en', year: c.year, status: 'completed', contentRating: ratingOf(c), tags: [] },
  relationships: [],
});

function answer(path, query) {
  if (path === '/manga') {
    const q = (query.get('title') || '').toLowerCase();
    // Only those rated as asked for.
    const ratings = query.getAll('contentRating[]');
    return { result: 'ok', data: listed.filter((c) => c.title.toLowerCase().includes(q) && ratings.includes(ratingOf(c))).map(entry) };
  }
  const [, id, part] = path.match(/^\/manga\/([^/]+)(\/aggregate)?$/) || [];
  const comic = listed.find((c) => c.id === id);
  if (comic && part) return { result: 'ok', volumes: [] };
  return comic ? { result: 'ok', data: entry(comic) } : null;
}

createServer((req, res) => {
  const { pathname, searchParams } = new URL(req.url, 'http://catalogue');
  if (pathname === '/ping') return res.end('pong');
  const said = answer(pathname, searchParams);
  if (!said) console.log(`nothing at ${pathname}`);
  res.writeHead(said ? 200 : 404, { 'content-type': 'application/json' });
  return res.end(JSON.stringify(said || { result: 'error' }));
}).listen(80);
