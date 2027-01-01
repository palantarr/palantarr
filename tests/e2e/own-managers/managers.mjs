// The programs the person already has: each set up by its own API, as its
// pages would, and what each says it has and did.
import { readFile } from 'node:fs/promises';
import path from 'node:path';

import { names } from '../scenario/files.mjs';
import { LIBRARY, PROGRAMS } from './places.mjs';

/** The key both managers were given (run.sh). */
export const KEY = process.env.E2E_KEY;

export const QBITTORRENT = { url: 'http://qbittorrent:8080', username: 'admin', password: 'password-of-the-scenario' };

/** Has the download client fetch no more than `bytes` a second, all told,
 *  and what it's fetching now no more than half that each, so what's asked
 *  for next has its share. */
export async function fetchingAt(bytes) {
  const ask = async (at, form, cookie = '') => {
    const res = await fetch(`${QBITTORRENT.url}/api/v2/${at}`, { method: 'POST', headers: { cookie }, body: new URLSearchParams(form) });
    if (!res.ok) throw new Error(`qBittorrent: ${at}: HTTP ${res.status} ${await res.text()}`);
    return res;
  };
  const { username, password } = QBITTORRENT;
  const [session = ''] = (await ask('auth/login', { username, password })).headers.getSetCookie();
  const cookie = session.split(';')[0];
  await ask('transfer/setDownloadLimit', { limit: bytes }, cookie);
  await ask('torrents/setDownloadLimit', { hashes: 'all', limit: bytes / 2 }, cookie);
}

/** Each manager: where it is, what it calls a title and a title's files,
 *  and how it's set up. */
export const RADARR = {
  name: 'Radarr', url: 'http://radarr:7878', titles: 'movie', of: 'tmdbId', root: `${LIBRARY}/movies`,
  lookup: (id) => `movie/lookup/tmdb?tmdbId=${id}`,
  naming: { movieFolderFormat: '{Movie CleanTitle} ({Release Year}) [tmdbid-{TmdbId}]' },
  category: ['movieCategory', 'films'], searched: 2000,
  add: { addOptions: { searchForMovie: false } },
};
export const SONARR = {
  name: 'Sonarr', url: 'http://sonarr:8989', titles: 'series', of: 'tvdbId', root: `${LIBRARY}/tv`,
  lookup: (id) => `series/lookup?term=tvdb:${id}`,
  naming: { seriesFolderFormat: '{Series CleanTitleWithoutYear} ({Series Year}) [tvdbid-{TvdbId}]', seasonFolderFormat: 'Season {season:00}' },
  category: ['tvCategory', 'series'], searched: 5000,
  // What it has is all that's wanted of it.
  add: { seasonFolder: true, addOptions: { monitor: 'existing', searchForMissingEpisodes: false } },
};
export const managerOf = ({ type }) => (type === 'Movies' ? RADARR : SONARR);

async function api(manager, method, at, body) {
  const res = await fetch(`${manager.url}/api/v3/${at}`, {
    method, headers: { 'x-api-key': KEY, 'content-type': 'application/json' }, body: body && JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok) throw new Error(`${manager.name}: ${method} ${at}: HTTP ${res.status} ${text}`);
  return text ? JSON.parse(text) : null;
}

/** Whether it answers, past its own start. */
export const answers = (manager) => api(manager, 'GET', 'system/status').then(() => true, () => false);

/** The `kind` of thing it can be given called `implementation`, its fields
 *  set to `fields`. */
async function given(manager, kind, implementation, name, fields, more = {}) {
  const schema = (await api(manager, 'GET', `${kind}/schema`)).find((s) => s.implementation === implementation);
  const set = schema.fields.map((f) => (f.name in fields ? { ...f, value: fields[f.name] } : f));
  await api(manager, 'POST', kind, { ...schema, name, fields: set, ...more });
}

/** Has it write each title's details beside its files, as a media server
 *  reads them, and no pictures. */
async function details(manager) {
  const kodi = (await api(manager, 'GET', 'metadata')).find((m) => m.implementation === 'XbmcMetadata');
  const fields = kodi.fields.map((f) => (f.type === 'checkbox' ? { ...f, value: /(movie|series|episode)Metadata$/.test(f.name) } : f));
  await api(manager, 'PUT', `metadata/${kodi.id}`, { ...kodi, enable: true, fields });
}

/** Sets a new `manager` up: its folder, how it names one, what it writes
 *  beside its files, the download client and the indexer. */
export async function setUp(manager) {
  await api(manager, 'POST', 'rootfolder', { path: manager.root });
  await api(manager, 'PUT', 'config/naming', { ...await api(manager, 'GET', 'config/naming'), ...manager.naming });
  await details(manager);
  const { hostname: host, port } = new URL(QBITTORRENT.url);
  const [category, called] = manager.category;
  const client = { host, port: Number(port), username: QBITTORRENT.username, password: QBITTORRENT.password, [category]: called };
  await given(manager, 'downloadclient', 'QBittorrent', 'qBittorrent', client, { enable: true });
  await given(manager, 'indexer', 'Torznab', 'Open media', { baseUrl: 'http://indexer', categories: [manager.searched] }, {
    enableRss: true, enableAutomaticSearch: true, enableInteractiveSearch: true,
  });
}

/** Has it take on `title`, whose files are in its folder already. */
export async function takeOn(title) {
  const manager = managerOf(title);
  const found = [await api(manager, 'GET', manager.lookup(title.id))].flat()[0];
  await api(manager, 'POST', manager.titles, {
    ...found, ...manager.add, qualityProfileId: 1, monitored: true, rootFolderPath: manager.root,
    path: path.join(LIBRARY, title.files[0].at.split('/').slice(0, 2).join('/')),
  });
}

/** Every file it has, by its path in the library: the title it's of. */
export async function holds(manager) {
  const all = await api(manager, 'GET', manager.titles);
  const files = await Promise.all(all.map(async (t) => {
    const its = manager === RADARR ? [t.movieFile].filter(Boolean) : await api(manager, 'GET', `episodefile?seriesId=${t.id}`);
    return its.map((f) => `${path.relative(LIBRARY, path.join(t.path, f.relativePath))}: ${t[manager.of]}`);
  }));
  return files.flat().sort();
}

/** The ids of the titles it has, each as often as it has it. */
export const titlesIn = async (manager) => (await api(manager, 'GET', manager.titles)).map((t) => t[manager.of]).sort();

/** What it had the download client fetch: each release, as often as it did. */
export async function grabbed(manager) {
  const { records } = await api(manager, 'GET', 'history?page=1&pageSize=200&eventType=1');
  return records.map((r) => r.sourceTitle).sort();
}

/** What it was asked to change, by its own log: `POST /api/v3/movie: 201`. */
export async function changes(manager) {
  const logs = `${PROGRAMS}/${manager.name.toLowerCase()}/logs`;
  const debug = (await names(logs)).filter((n) => n.includes('.debug'));
  const lines = (await Promise.all(debug.map((n) => readFile(path.join(logs, n), 'utf8')))).join('\n');
  return [...lines.matchAll(/^(\S+ \S+?)\|Debug\|Api\|\[(POST|PUT|DELETE|PATCH)\] ([^:]+): (\d+)/gm)]
    .map(([, at, method, asked, status]) => ({ at, said: `${method} ${asked}: ${status}` }))
    .sort((a, b) => a.at.localeCompare(b.at));
}
