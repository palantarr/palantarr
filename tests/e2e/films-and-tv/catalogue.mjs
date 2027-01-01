// A stand-in for the films and TV catalogue, which answers only an account:
// the scenario's titles, by what the integration asks of it, in the shapes
// of its recorded answers (plugins/tmdb-integration/tests/upstream).
import { createServer } from 'node:http';

import { FILMS, SERIES } from './titles.mjs';

const films = Object.values(FILMS);
const series = Object.values(SERIES);

const film = (f) => ({ id: f.id, title: f.title, original_title: f.title, original_language: 'en', release_date: `${f.year}-01-02`, overview: '', genre_ids: [] });
const show = (s) => ({ id: s.id, name: s.title, original_name: s.title, original_language: 'en', first_air_date: `${s.year}-01-02`, overview: '', genre_ids: [] });

const season = (s) => ({ id: s.id * 10 + 1, season_number: 1, name: 'Season 1', air_date: `${s.year}-01-02`, episode_count: s.episodes.length });
const episodes = (s) => s.episodes.map((name, n) => ({
  id: s.id * 100 + n + 1, name, season_number: 1, episode_number: n + 1, air_date: `${s.year}-01-0${n + 2}`, runtime: s.minutes, overview: '',
}));

const page = (results) => ({ page: 1, results, total_pages: 1, total_results: results.length });
const found = (all, q) => all.filter((t) => t.title.toLowerCase().includes(q.toLowerCase()));

/** What's asked for at `path`, or nothing. */
function answer(path, query) {
  const q = query.get('query') || '';
  if (path === '/configuration') return { images: {} };
  if (path === '/search/movie') return page(found(films, q).map(film));
  if (path === '/search/tv') return page(found(series, q).map(show));
  if (path === '/search/multi') {
    return page([...found(films, q).map((f) => ({ ...film(f), media_type: 'movie' })), ...found(series, q).map((s) => ({ ...show(s), media_type: 'tv' }))]);
  }
  const [, kind, id, part] = path.match(/^\/(movie|tv)\/(\d+)(\/season\/1)?$/) || [];
  const f = kind === 'movie' && films.find((t) => t.id === Number(id));
  if (f) return { ...film(f), runtime: f.minutes, genres: [], external_ids: {}, status: 'Released' };
  const s = kind === 'tv' && series.find((t) => t.id === Number(id));
  if (s && part) return { ...season(s), episodes: episodes(s) };
  if (s) return { ...show(s), genres: [], external_ids: {}, seasons: [season(s)], number_of_seasons: 1, status: 'Ended' };
  return null;
}

createServer((req, res) => {
  const { pathname, searchParams } = new URL(req.url, 'http://catalogue');
  const said = answer(pathname, searchParams);
  if (!said) console.log(`nothing at ${pathname}`);
  res.writeHead(said ? 200 : 404, { 'content-type': 'application/json' });
  res.end(JSON.stringify(said || { status_code: 34, status_message: 'The resource you requested could not be found.' }));
}).listen(80);
