// The dev stack's real media (deploy/dev/media.json), through the server's
// API as its admin would: every running plugin's grants approved, the loop's
// seeded settings stored where none are, each title requested (one with no
// id is only listed; one slow to answer says where its request stands); then the library looked at (once, or until the seed's
// bound) for each held, available, from the plugin it was asked of. One not
// held says where its request stands, and its media type's downloads.
//
//   node .github/scripts/lib/media.mjs plugins <seed> [configured..]   the loop's plugins, one a line
//   node .github/scripts/lib/media.mjs lacks <seed> [configured..]     those of them left without a provider
//   LOGIN_SECRET=... node .github/scripts/lib/media.mjs seed <server> <user> <seed>
//   LOGIN_SECRET=... node .github/scripts/lib/media.mjs look <server> <user> <seed>   held yet?
//   LOGIN_SECRET=... node .github/scripts/lib/media.mjs wait <server> <user> <seed>   held within the seed's bound?
//
// <server> is the server's app port, straight (past the login proxy).
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** Every object in `value`, however deep. */
function objects(value, out = []) {
  if (Array.isArray(value)) value.forEach((v) => objects(v, out));
  else if (value && typeof value === "object") {
    out.push(value);
    Object.values(value).forEach((v) => objects(v, out));
  }
  return out;
}

/** The plugins the loop runs: the seed's own, and each title's and what it
 *  needs, where those needs have their settings given (`configured`). */
export function loop(seed, configured) {
  const titles = seed.titles.filter((t) => (t.needs ?? []).every((n) => configured.includes(n)));
  return [...new Set([...seed.plugins, ...titles.flatMap((t) => [t.plugin, ...(t.needs ?? [])])])];
}

/** The plugins the loop runs with a title of theirs left out, as what it
 *  needs hasn't its settings given: they may say something's missing. */
export function lacks(seed, configured) {
  const running = loop(seed, configured);
  const left = seed.titles.filter((t) => (t.needs ?? []).some((n) => !configured.includes(n)));
  return [...new Set(left.map((t) => t.plugin))].filter((p) => running.includes(p));
}

/** Every plugin the loop may run: the seed's, each title's and what it needs. */
export function consumers(seed) {
  return loop(seed, seed.titles.flatMap((t) => t.needs ?? []));
}

/** The plugins whose grants the dev stack approves: the loop's, and every
 *  one `registered` (running), so no screen waits on an admin's approval. */
export function approvable(seed, registered) {
  return [...new Set([...consumers(seed), ...registered])];
}

/** The plugins the Doctor shows without their settings given. */
export function unconfigured(doctor) {
  return objects(doctor)
    .filter((o) => typeof o.id === "string" && o.id.startsWith("plugin-config:") && o.ok === false)
    .map((o) => o.id.slice("plugin-config:".length));
}

/** The titles to ask for, and those skipped and why: a title's plugin and
 *  what it `needs` must be running, and configured. */
export function plan(seed, { registered, unconfigured: bare }) {
  const asks = [];
  const skipped = [];
  for (const title of seed.titles) {
    const missing = [title.plugin, ...(title.needs ?? [])].map((p) =>
      !registered.includes(p) ? `${p} isn't running` : bare.includes(p) ? `${p} has no settings given` : null,
    );
    const why = missing.find(Boolean);
    if (why) skipped.push({ title, why });
    else asks.push(title);
  }
  return { asks, skipped };
}

/** Whether `title` is in the library (`items`) from its plugin, available;
 *  where it names its `file` (a pattern), with a file of that path. */
export function held(title, items) {
  const name = title.title.toLowerCase();
  const file = title.file && new RegExp(title.file, "i");
  return items.some(
    (i) =>
      i.plugin === title.plugin &&
      i.available === true &&
      String(i.title).toLowerCase() === name &&
      (!file || (i.files ?? []).some((f) => file.test(f.name))),
  );
}

/** Whether `title` is only listed: one with no id is in its plugin's
 *  library as it is (an open directory's file), nothing to ask for. */
export function listed(title) {
  return title.item_id === undefined;
}

/** The user's request (in `mine`) for `title`, if there is one. */
function request(mine, title) {
  return objects(mine).find((r) => r.plugin === title.plugin && r.item_id === title.item_id);
}

/** Whether the user's requests (`mine`) hold `title` already. */
export function asked(mine, title) {
  return request(mine, title) !== undefined;
}

/** Where the request for `title` stands in `mine`: its status and message. */
export function standing(mine, title) {
  const r = request(mine, title);
  if (!r) return "not kept yet";
  return r.message ? `${r.status}: ${r.message}` : r.status;
}

/** The request body for `t`: its plugin, media type, id and title, and
 *  the variant and the parts it means, where it names them (none: the
 *  whole title). */
export function asking(t) {
  const { title, media_type, plugin, item_id, variant, parts } = t;
  return { plugin, media_type, item_id, title, ...(variant ? { variant } : {}), ...(parts?.length ? { parts } : {}) };
}

/** A download's statuses, in the order they're told. */
const STATUSES = ["downloading", "queued", "paused", "failed", "completed"];
const NAMED = 3;
const mb = (bytes) => (bytes / 1e6).toFixed(1);

/** One download, in a few words: its title, and how far it has got or why it failed. */
function download(row) {
  if (row.status === "downloading") {
    const size = row.size_bytes ? ` of ${mb(row.size_bytes)}` : "";
    return `${row.title}: ${mb(row.downloaded_bytes ?? 0)}${size} MB`;
  }
  return row.status === "failed" && row.error ? `${row.title}: ${row.error}` : row.title;
}

/** What a downloader's `downloads` dataset (`rows`) says of `media_type`'s
 *  downloads (all, with none given): how many of each status, a few named. */
export function downloads(rows, media_type) {
  const mine = rows.filter((r) => media_type === undefined || r.media_type === media_type);
  const told = STATUSES.map((status) => {
    const these = mine.filter((r) => r.status === status);
    if (!these.length) return null;
    const named = these.slice(0, NAMED).map(download).join(", ");
    return `${these.length} ${status} (${named}${these.length > NAMED ? ", ..." : ""})`;
  });
  return told.filter(Boolean).join(", ") || "none";
}

/** Where `t`, not held, stands: its request (in `mine`), and its media
 *  type's downloads in each of `downloaders` (`{ plugin, rows }`, or
 *  `{ plugin, error }` where they couldn't be read). */
export function stuck(t, mine, downloaders) {
  const lines = [listed(t) ? `listed by ${t.plugin}, nothing asked` : `its request: ${standing(mine, t)}`];
  for (const d of downloaders) {
    lines.push(d.error ? `${d.plugin}'s downloads: unknown (${d.error})` : `${d.plugin}'s ${t.media_type} downloads: ${downloads(d.rows, t.media_type)}`);
  }
  if (!downloaders.length) lines.push("no downloader's downloads to read");
  return lines;
}

/** The undecided grants of `consumers` (an admin's refusal is kept).
 *  A program to run (`runs.<program>`) isn't: it's approved with its path
 *  on the server's own machine, and a stack's server runs none. Nor is a
 *  file set (`fetches.<set>`): what needs one approves it. */
export function pendingGrants(answer, consumers) {
  return (answer.grants ?? [])
    .filter((g) => consumers.includes(g.consumer) && (g.approved === null || g.approved === undefined))
    .filter((g) => !/^(runs|fetches)\./.test(g.capability))
    .map(({ consumer, capability }) => ({ consumer, capability }));
}

/** Of `values` (by setting id), what to store over the plugin's settings
 *  (`views`): those that hold nothing, and a list lacking some of its
 *  entries (by `name`, or else `title`), those added to the ones there. */
export function lacking(values, views) {
  const called = (e) => e?.name ?? e?.title;
  const stored = new Map((views.settings ?? []).filter((s) => s.stored).map((s) => [s.id, s.value]));
  const out = {};
  for (const [id, value] of Object.entries(values)) {
    if (!stored.has(id)) out[id] = value;
    else if (Array.isArray(value) && Array.isArray(stored.get(id))) {
      const there = new Set(stored.get(id).map(called));
      const more = value.filter((e) => called(e) && !there.has(called(e)));
      if (more.length) out[id] = [...stored.get(id), ...more];
    }
  }
  return out;
}

/** Whether the plugin has taken each of `values` (by setting id): its
 *  settings (`views`) say it reads the stored value, or its environment's,
 *  which wins. */
export function taken(values, views) {
  const source = new Map((views.settings ?? []).map((s) => [s.id, s.source]));
  return Object.keys(values).every((id) => ["stored", "env"].includes(source.get(id)));
}

// --- The command line ---

function client(server, user) {
  const headers = { "X-Auth-Request-Email": user, "X-Palantarr-Login": process.env.LOGIN_SECRET ?? "" };
  return async (method, path, body) => {
    const r = await fetch(`${server}/api/v1${path}`, {
      method,
      headers: body === undefined ? headers : { ...headers, "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(60_000),
    });
    const text = await r.text();
    if (!r.ok) throw new Error(`${method} ${path}: HTTP ${r.status} ${text.slice(0, 300)}`);
    // NDJSON (the Doctor's): the list of its lines.
    if (r.headers.get("content-type")?.includes("ndjson")) {
      return text.split("\n").filter((l) => l.trim()).map((l) => JSON.parse(l));
    }
    return text ? JSON.parse(text) : null;
  };
}

const say = (line) => console.log(`   ${line}`);
const REQUESTS = "/plugins/palantarr-requests/app";
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

/** `changes` less the entries whose outside service is down, by each's own
 *  test (`tested(id, entry)`, of a setting `views` says can be), and what
 *  was left out. Only an outage there leaves one out (the plugin's answer
 *  says HTTP 5xx): anything else wrong, a test that fails to run included,
 *  is for the checks after to find. */
export async function reachable(changes, views, tested) {
  const testable = new Set((views.settings ?? []).filter((s) => s.testable).map((s) => s.id));
  const held = new Map((views.settings ?? []).map((s) => [s.id, s.value]));
  const out = {};
  const down = [];
  for (const [id, value] of Object.entries(changes)) {
    if (!testable.has(id) || !Array.isArray(value)) { out[id] = value; continue; }
    const there = [held.get(id)].flat();
    const said = await Promise.all(value.map(async (entry) => (there.includes(entry) ? null : tested(id, entry).catch(() => null))));
    const isDown = (i) => said[i]?.ok === false && /\bHTTP 5\d\d\b/.test(said[i].message);
    value.forEach((entry, i) => { if (isDown(i)) down.push({ id, name: entry.name ?? entry.title, why: said[i].message }); });
    const up = value.filter((_, i) => !isDown(i));
    if (up.length > there.filter(Boolean).length) out[id] = up;
  }
  return { changes: out, down };
}

/** Stores the seed's settings where they're lacking, and waits for each plugin to
 *  take them (it fetches them on its heartbeat). */
async function settle(api, settings) {
  for (const [plugin, values] of Object.entries(settings)) {
    const views = await api("GET", `/plugins/${plugin}/settings`);
    const { changes, down } = await reachable(lacking(values, views), views, (id, entry) =>
      api("POST", `/plugins/${plugin}/settings/${id}/test`, { entry }));
    for (const { id, name, why } of down) say(`skipped ${plugin}'s ${id}: ${name}, whose service is down (${why})`);
    if (!Object.keys(changes).length) continue;
    await api("PUT", `/plugins/${plugin}/settings`, { values: changes });
    let ok = false;
    for (let i = 0; i < 30 && !ok; i++) {
      await pause(3_000);
      ok = taken(changes, await api("GET", `/plugins/${plugin}/settings`));
    }
    say(`${plugin}: stored ${Object.keys(changes).join(", ")}${ok ? "" : ", not taken yet"}`);
  }
}

async function seed(api, s) {
  const registered = (await api("GET", "/plugins")).map((p) => p.id);
  const grants = pendingGrants(await api("GET", "/broker/grants"), approvable(s, registered));
  for (const g of grants) await api("PUT", `/broker/grants/${g.consumer}/${g.capability}`, { approved: true });
  if (grants.length) say(`approved ${grants.length} grants the running plugins ask for`);
  await settle(api, s.settings ?? {});
  const { asks, skipped } = plan(s, { registered, unconfigured: unconfigured(await api("GET", "/doctor")) });
  for (const { title, why } of skipped) say(`skipped ${title.title} (${title.media_type}): ${why}`);
  const mine = await api("GET", `${REQUESTS}/mine`);
  // One title refused doesn't keep the others from being asked for.
  let ok = true;
  for (const t of asks) {
    if (listed(t)) {
      say(`${t.title} (${t.media_type}): listed by ${t.plugin}, nothing to ask`);
      continue;
    }
    if (asked(mine, t)) {
      say(`${t.title} (${t.media_type}): asked of ${t.plugin} already`);
      continue;
    }
    try {
      await ask(api, t);
      say(`${t.title} (${t.media_type}): asked of ${t.plugin}`);
    } catch (e) {
      say(`${t.title} (${t.media_type}): ${e.message}; its request: ${await stands(api, t)}`);
      ok = false;
    }
  }
  return ok;
}

/** Where `t`'s request stands now, or why that can't be read. */
async function stands(api, t) {
  return api("GET", `${REQUESTS}/mine`).then(
    (mine) => standing(mine, t),
    (e) => `unknown (${e.message})`,
  );
}

/** Asks for `t`, saying every few seconds where its request stands until
 *  Requests answers (the plugins log each step by the request). */
async function ask(api, t) {
  const began = Date.now();
  let done = false;
  const sent = api("POST", `${REQUESTS}/requests`, asking(t));
  sent.then(
    () => (done = true),
    () => (done = true),
  );
  for (;;) {
    await Promise.race([sent.catch(() => {}), pause(5_000)]);
    if (done) return sent;
    const now = await stands(api, t);
    if (!done) say(`${t.title} (${t.media_type}): still asking ${t.plugin} after ${Math.round((Date.now() - began) / 1000)} s; its request: ${now}`);
  }
}

/** Every title of `media_type` in `plugin`'s library, however many it and
 *  the others have. */
export async function kept(api, plugin, media_type) {
  const rows = [];
  for (;;) {
    const page = await api("GET", `/library/page?plugins=${encodeURIComponent(plugin)}&media_types=${encodeURIComponent(media_type)}&limit=500&offset=${rows.length}`);
    rows.push(...(page.rows ?? []));
    if (!page.rows?.length || rows.length >= page.total) return rows;
  }
}

/** Each requested title's state: held, or not yet. With `within` (seconds),
 *  looks again until each is held or that runs out. */
async function wait(api, s, within) {
  const registered = (await api("GET", "/plugins")).map((p) => p.id);
  const { asks } = plan(s, { registered, unconfigured: unconfigured(await api("GET", "/doctor")) });
  const began = Date.now();
  const deadline = began + within * 1000;
  // What was asked for, or is only listed: one refused isn't waited on.
  const mine = await api("GET", `${REQUESTS}/mine`);
  let left = asks.filter((t) => listed(t) || asked(mine, t));
  for (;;) {
    // A failed look is tried again: the server answers slowly at times.
    const lists = await Promise.all(
      [...new Set(left.map((t) => `${t.plugin} ${t.media_type}`))].map((of) => kept(api, ...of.split(" ")).catch((e) => (say(e.message), []))),
    );
    const items = lists.flat();
    const at = Math.round((Date.now() - began) / 1000);
    for (const t of left.filter((t) => held(t, items))) say(`${t.title} (${t.media_type}): in ${t.plugin}'s library, available (${at} s)`);
    left = left.filter((t) => !held(t, items));
    if (!left.length || Date.now() >= deadline) break;
    await pause(10_000);
  }
  if (!left.length) return true;
  // Where each stands, so a timeout says why.
  const [now, downloaders] = await Promise.all([api("GET", `${REQUESTS}/mine`).catch((e) => (say(`its requests: unknown (${e.message})`), {})), fetching(api)]);
  for (const t of left) {
    say(`${t.title} (${t.media_type}): not available from ${t.plugin}${within ? ` within ${within} s` : " yet"}`);
    for (const line of stuck(t, now, downloaders)) say(`   ${line}`);
  }
  for (const d of downloaders.filter((d) => !d.error)) say(`${d.plugin}'s downloads in all: ${downloads(d.rows)}`);
  return false;
}

/** Each running downloader's downloads (its `downloads` dataset's rows),
 *  or why they couldn't be read. */
async function fetching(api) {
  const sets = await api("GET", "/datasets").catch((e) => (say(`the datasets: unknown (${e.message})`), []));
  const plugins = [...new Set(sets.filter((d) => d.id === "downloads").map((d) => d.plugin))];
  return Promise.all(
    plugins.map((plugin) =>
      api("GET", `/datasets/${encodeURIComponent(plugin)}/downloads`).then(
        (d) => ({ plugin, rows: d?.rows ?? [] }),
        (e) => ({ plugin, error: e.message }),
      ),
    ),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [command, ...args] = process.argv.slice(2);
  const read = (file) => JSON.parse(readFileSync(file, "utf8"));
  if (command === "plugins" || command === "lacks") {
    console.log((command === "lacks" ? lacks : loop)(read(args[0]), args.slice(1)).join("\n"));
  } else if (["seed", "look", "wait"].includes(command)) {
    const [server, user, file] = args;
    const api = client(server, user);
    const s = read(file);
    const run = command === "seed" ? seed(api, s) : wait(api, s, command === "wait" ? s.within : 0);
    run.then((ok) => process.exit(ok ? 0 : 1)).catch((e) => {
      console.error(`   ${e.message}`);
      process.exit(1);
    });
  } else {
    console.error("usage: media.mjs plugins|lacks <seed> [configured..] | seed|look|wait <server> <user> <seed>");
    process.exit(2);
  }
}
