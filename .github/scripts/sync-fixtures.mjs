// The static demo's answers from the demo plugins (plugins/demo-*), each
// as the plugin itself answers it (its binary's `--answer`, `--fill` and
// `--app`): their library, search and calendar merged with the fixture's
// other plugins', their fills and their apps' answers; and what's counted
// from them. Checks that every plugin and media type the answers name is
// one the demo has.
//
//   node .github/scripts/sync-fixtures.mjs           rewrite them
//   node .github/scripts/sync-fixtures.mjs --check   fail if any is out of date
//
// Needs `cargo build --bins` first. Run it before demo-files.mjs, which
// reads the library and calendar it writes.

import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { servedImage } from './lib/demo-covers.mjs';
import { binary } from './lib/manifests.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const checkOnly = process.argv.includes('--check');

const readJson = (rel) => JSON.parse(readFileSync(resolve(root, rel), 'utf8'));
const readText = (rel) => readFileSync(resolve(root, rel), 'utf8');

/** The demo plugins, by id: what each prints when asked (`args`), as JSON;
 *  nothing for a capability it doesn't offer. */
const demos = Object.fromEntries(
  readdirSync(resolve(root, 'plugins'))
    .filter((dir) => dir.startsWith('demo-'))
    .sort()
    .map((dir) => {
      const name = /^name = "([^"]+)"/m.exec(readText(`plugins/${dir}/Cargo.toml`))[1];
      const exe = binary(root, name);
      if (!existsSync(exe)) throw new Error(`${exe} isn't built: cargo build --bins`);
      const print = (...args) =>
        JSON.parse(execFileSync(exe, args, { encoding: 'utf8', env: { ...process.env, RUST_LOG: 'off' } }));
      const { id, offers = [] } = print('--manifest');
      const offered = (capability) => offers.some((o) => o.capability === capability);
      const ask = (how, what, ...args) => (how !== '--answer' || offered(what) ? print(how, what, ...args) : []);
      return [id, ask];
    }),
);
const isDemo = (i) => Object.hasOwn(demos, i.plugin);
/** What each demo plugin answers `capability`, as the server does: each its
 *  plugin's, a plugin-served image the server's path to it. */
const each = (capability, payload) =>
  Object.entries(demos).flatMap(([plugin, ask]) =>
    ask('--answer', capability, payload).map((i) => ({ plugin, ...i, ...(i.image ? { image: servedImage(plugin, i.image) } : {}) })),
  );

/** `YYYY-MM-DD`, `offset` days from `date`. */
function addDays(date, offset) {
  const [y, m, d] = date.split('-').map(Number);
  return new Date(Date.UTC(y, m - 1, d + offset)).toISOString().slice(0, 10);
}

const updates = [];
/** `rel` as this run writes it. */
const written = (rel) => {
  const update = updates.find(([at]) => at === rel);
  return update ? JSON.parse(update[1]) : readJson(rel);
};
/** How many of a field's values the summary lists (the server's
 *  `BROWSE_VALUES`). */
const BROWSE_VALUES = 500;
/** The values of `field` over `items` as the server's summary has them:
 *  most items first, then by value; none for fewer than two. */
function browseOf(field, items) {
  const counts = new Map();
  for (const v of items.flatMap((i) => i.fields?.[field] ?? []).map(String)) counts.set(v, (counts.get(v) ?? 0) + 1);
  if (counts.size < 2) return {};
  const values = [...counts]
    .map(([value, total]) => ({ value, total }))
    .sort((a, b) => b.total - a.total || (a.value.toLowerCase() < b.value.toLowerCase() ? -1 : 1));
  return { browse: { field, values: values.slice(0, BROWSE_VALUES), more: Math.max(0, values.length - BROWSE_VALUES) } };
}
const json = (value) => JSON.stringify(value, null, 2) + '\n';

const library = each('library', '{}');
const found = each('search', '{"q":""}');

// The library: the demo plugins' and the fixture's others', by title.
{
  const cur = readJson('web/assets/demo/library.json');
  const items = [...library, ...cur.items.filter((i) => !isDemo(i))].sort((a, b) => a.title.localeCompare(b.title));
  updates.push(['web/assets/demo/library.json', json({ ...cur, items })]);
}

// Search: everything the demo plugins have, then the fixture's others.
{
  const cur = readJson('web/assets/demo/search.json');
  updates.push(['web/assets/demo/search.json', json({ ...cur, results: [...found, ...cur.results.filter((r) => !isDemo(r))] })]);
}

// The calendar, in the server's default window (a week back, four on): the
// plugins date their events from today, the fixture from its `_anchor`.
{
  const cur = readJson('web/assets/demo/calendar.json');
  const anchor = cur._anchor;
  const today = new Date().toISOString().slice(0, 10);
  const shift = (Date.parse(anchor) - Date.parse(today)) / 86400000;
  const window = JSON.stringify({ start: addDays(today, -7), end: addDays(today, 28) });
  const ours = each('calendar', window).map((e) => ({
    ...e,
    at: `${addDays(e.at.slice(0, 10), shift)}${e.at.slice(10)}`,
  }));
  const entries = [...ours, ...cur.data.entries.filter((e) => !isDemo(e))].sort((a, b) => a.at.localeCompare(b.at));
  updates.push(['web/assets/demo/calendar.json', json({ ...cur, data: { ...cur.data, entries } })]);

  // The calendar's week on Home: the demo plugins' entries in the next 7 days.
  const weekCur = readJson('web/assets/demo/fills-calendar-week.json');
  const items = ours
    .filter((e) => e.at > `${anchor}T00:00:00Z` && e.at <= `${addDays(anchor, 7)}T00:00:00Z`)
    .sort((a, b) => a.at.localeCompare(b.at))
    .map((e) => ({ title: e.title, subtitle: `${e.label} · ${e.subtitle}`, link: `#calendar?open=${e.plugin}:${e.id}`, at: e.at }));
  updates.push(['web/assets/demo/fills-calendar-week.json', json({ ...weekCur, data: { kind: 'list', items } })]);
}

// The demo plugins' fills: an item's panel answered for each of the
// plugin's items in the library (by `item_id`), the rest once.
for (const f of readJson('web/assets/demo/contributions.json').fills.filter((f) => isDemo(f) && f.content.kind !== 'component')) {
  const ask = demos[f.plugin];
  let out;
  if (f.slot === 'item.panel') {
    out = { _by: 'item_id', _default: { kind: f.content.kind, items: [] } };
    for (const i of library.filter((i) => i.plugin === f.plugin)) {
      out[i.id] = ask('--fill', f.id, JSON.stringify({ plugin: i.plugin, media_type: i.media_type, item_id: i.id }));
    }
  } else {
    out = ask('--fill', f.id, '{}');
  }
  updates.push([`web/assets/demo/fills-${f.plugin}-${f.id}.json`, json(out)]);
}

// The demo plugins' app answers that need no server (the rest, kept per
// user, the fixtures have as they are).
for (const [plugin, path] of [
  ['demo-games', 'consoles'],
  ['demo-games', 'play-log'],
]) {
  updates.push([`web/assets/demo/plugins-${plugin}-app-${path}.json`, json(demos[plugin]('--app', path))]);
}

// The requests' titles, as the demo plugins name the items asked for.
{
  const titleByKey = new Map(found.map((i) => [`${i.plugin}|${i.id}`, i.title]));
  const titled = (r) => titleByKey.get(`${r.plugin}|${r.item_id}`);
  for (const rel of ['web/assets/demo/plugins-palantarr-requests-app-all.json', 'web/assets/demo/plugins-palantarr-requests-app-mine.json']) {
    const cur = readJson(rel);
    updates.push([rel, json({ ...cur, requests: cur.requests.map((r) => (titled(r) ? { ...r, title: titled(r) } : r)) })]);
  }
}

// What's counted from the library: its summary and Home's sizes.
{
  const plugins = readJson('web/assets/demo/plugins.json');
  const types = readJson('web/assets/demo/media-types.json');
  const items = written('web/assets/demo/library.json').items;
  const counts = [...new Set(items.map((i) => i.media_type))].sort().map((media_type) => {
    const of = items.filter((i) => i.media_type === media_type);
    const by = types.find((t) => t.id === media_type)?.browse_by;
    return { media_type, total: of.length, available: of.filter((i) => i.available).length, ...(by ? browseOf(by, of) : {}) };
  });
  const summary = { counts, failures: [] };
  updates.push(['web/assets/demo/library-summary.json', JSON.stringify(summary, null, 2) + '\n']);
  const sizes = types
    .filter((t) => t.services.includes('library'))
    .map((t) => ({
      label: t.name,
      value: String(counts.find((c) => c.media_type === t.id)?.total ?? 0),
      link: `#view?plugin=library&id=library&type=${t.id}`,
      ...(t.icon ? { icon: t.icon } : {}),
    }));
  updates.push(['web/assets/demo/fills-library-sizes.json', JSON.stringify({ kind: 'stats', items: sizes }, null, 2) + '\n']);

  // Every plugin and media type the demo's answers name, the demo has.
  const ids = new Set(plugins.map((p) => p.id));
  const typeIds = new Set(types.map((t) => t.id));
  const named = [
    ...items,
    ...written('web/assets/demo/search.json').results,
    ...written('web/assets/demo/calendar.json').data.entries,
    ...written('web/assets/demo/plugins-palantarr-requests-app-all.json').requests,
  ];
  const strays = [
    ...new Set([
      ...named.filter((i) => !ids.has(i.plugin)).map((i) => `plugin ${i.plugin}`),
      ...named.filter((i) => !typeIds.has(i.media_type)).map((i) => `media type ${i.media_type}`),
    ]),
  ];
  if (strays.length) {
    console.error(`the demo's answers name what plugins.json and media-types.json haven't: ${strays.join(', ')}`);
    process.exitCode = 1;
  }
}

// What a plugin that isn't a demo one shows in the demo is invented: each
// item and entry says so ("demo" in its subtitle), so it never passes for
// what that plugin would show.
{
  const shown = [
    ...written('web/assets/demo/library.json').items,
    ...written('web/assets/demo/search.json').results,
    ...written('web/assets/demo/calendar.json').data.entries,
  ];
  const unlabelled = [
    ...new Set(shown.filter((i) => !i.plugin.startsWith('demo-') && !/\bdemo\b/.test(i.subtitle || '')).map((i) => `${i.plugin}: ${i.title}`)),
  ];
  if (unlabelled.length) {
    console.error(`the demo shows invented items unlabelled (a subtitle saying demo): ${unlabelled.join(', ')}`);
    process.exitCode = 1;
  }
}

// The plugins the demo runs in the app are plugins the demo has.
{
  const ids = new Set(readJson('web/assets/demo/plugins.json').map((p) => p.id));
  const stray = readJson('web/assets/demo/contributions.json').in_app.filter((id) => !ids.has(id));
  if (stray.length) {
    console.error(`contributions.json runs in the app plugins the demo hasn't: ${stray.join(', ')}`);
    process.exitCode = 1;
  }
}

let drifted = 0;
for (const [rel, next] of updates) {
  const full = resolve(root, rel);
  const prev = existsSync(full) ? readText(rel).replace(/\r\n/g, '\n') : '';
  const norm = next.replace(/\r\n/g, '\n');
  if (prev !== norm) {
    if (checkOnly) {
      console.error(`OUT OF SYNC: ${rel}`);
      drifted++;
    } else {
      mkdirSync(dirname(full), { recursive: true });
      writeFileSync(full, norm, 'utf8');
      console.log(`updated ${rel}`);
    }
  }
}

if (checkOnly) {
  if (drifted > 0) {
    console.error(`${drifted} demo fixture file(s) out of sync. Run: node .github/scripts/sync-fixtures.mjs`);
    process.exit(1);
  }
  console.log(`All ${updates.length} demo fixtures are what the demo plugins answer`);
}
