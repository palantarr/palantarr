// Requests: a visitor is its one approver, so what they ask for goes
// straight through, as an approver's does (src/ask.rs, follows.rs, tags.rs,
// problems.rs). Removing media needs a server.

const APP = '/plugins/palantarr-requests/app';
const VIEW = '#view?plugin=palantarr-requests&id=requests';
const VISITOR = { id: 'default', name: 'you' };

const OPEN = ['waiting', 'requested', 'approved', 'downloading', 'partially_available'];
const LABELS = {
  waiting: 'Waiting for approval',
  requested: 'Requested',
  approved: 'On its way',
  downloading: 'Downloading',
  partially_available: 'Partially available',
  declined: 'Declined',
  failed: 'Failed',
  available: 'Available',
};

const now = () => new Date().toISOString();

/** Changes both lists requests are in, theirs and everyone's: `edit` answers each list anew. */
async function lists(change, edit) {
  for (const list of ['mine', 'all']) await change(`${APP}/${list}`, (d) => { d.requests = edit(d.requests); });
}

/** Decides the request `key`, waiting still. */
async function decide({ read, change }, key, decision) {
  const rec = (await read(`${APP}/all`)).requests.find((r) => r.key === key);
  if (!rec) throw new Error('no such request');
  if (rec.status !== 'waiting') throw new Error('already decided');
  const decided = { ...rec, ...decision, decided_by: VISITOR.id, updated_at: now() };
  await lists(change, (requests) => requests.map((r) => (r.key === key ? decided : r)));
  return decided;
}

const stat = (value, more = {}) => ({ kind: 'stat', value: String(value), ...more, link: VIEW });
const mine = async (read) => (await read(`${APP}/mine`)).requests;

const requests = {
  [`POST ${APP}/requests`]: async ({ body }, { read, change }) => {
    const { plugin, media_type, item_id, title, external_ids, image, variant, parts = [], on_behalf_of } = body;
    const owner = on_behalf_of || VISITOR.id;
    const key = [owner, plugin, item_id, ...(variant || parts.length ? [variant || ''] : []), ...(parts.length ? [parts.join(',')] : [])].join('|');
    const standing = (await read(`${APP}/all`)).requests.find((r) => r.key === key && !['declined', 'failed'].includes(r.status));
    if (standing) return standing;
    const at = now();
    const rec = {
      key, owner, owner_name: on_behalf_of || VISITOR.name, ...(on_behalf_of ? { requested_by: VISITOR.id } : {}),
      plugin, media_type, item_id, title, ...(external_ids ? { external_ids } : {}), ...(image ? { image } : {}), ...(variant ? { variant } : {}), ...(parts.length ? { parts } : {}),
      status: 'requested', decided_by: VISITOR.id, created_at: at, updated_at: at,
    };
    await lists(change, (all) => [rec, ...all.filter((r) => r.key !== key)]);
    return rec;
  },
  [`POST ${APP}/withdraw`]: async ({ body: { key } }, { change }) => {
    await lists(change, (all) => all.filter((r) => r.key !== key));
    return { withdrawn: key };
  },
  [`POST ${APP}/approve`]: ({ body: { key } }, demo) => decide(demo, key, { status: 'requested' }),
  [`POST ${APP}/decline`]: ({ body: { key, reason } }, demo) => decide(demo, key, { status: 'declined', ...(reason ? { message: reason } : {}) }),
  [`POST ${APP}/config`]: ({ body }, { change }) => change(`${APP}/config`, (d) => {
    d.config = body.config;
    d.version += 1;
    return d;
  }),
  'GET /fills/palantarr-requests/open': async (_, { read }) => stat((await mine(read)).filter((r) => OPEN.includes(r.status)).length),
  'GET /fills/palantarr-requests/waiting': async (_, { read }) => {
    const n = (await read(`${APP}/all`)).requests.filter((r) => r.status === 'waiting').length;
    return stat(n, n ? { tone: 'warn' } : {});
  },
  'GET /fills/palantarr-requests/latest': async (_, { read }) => ({
    kind: 'list',
    items: (await mine(read)).slice(0, 5).map((r) => ({ title: r.title, subtitle: LABELS[r.status], ...(r.image ? { image: r.image } : {}), link: VIEW })),
  }),
};

const titleKey = (plugin, id) => `${plugin}|${id}`;

const follows = {
  [`POST ${APP}/follow`]: ({ body }, { change }) => change(`${APP}/follows`, (d) => {
    const { plugin, media_type, item_id, title, external_ids, image } = body;
    const key = titleKey(plugin, item_id);
    const rec = { key, plugin, media_type, item_id, title, ...(external_ids ? { external_ids } : {}), ...(image ? { image } : {}), created_at: now() };
    d.follows = [rec, ...d.follows.filter((f) => f.key !== key)];
    return rec;
  }),
  [`POST ${APP}/unfollow`]: ({ body }, { change }) => change(`${APP}/follows`, (d) => {
    const key = body.key || titleKey(body.plugin, body.item_id);
    d.follows = d.follows.filter((f) => f.key !== key);
    return { unfollowed: key };
  }),
  // What a tag finds: the titles with it that aren't here yet.
  [`POST ${APP}/tags/follow`]: async ({ body: { prefix, value, mode = 'notify', media_types = [] } }, { read, change }) => {
    const { results } = await read('/search', {});
    const titles = results
      .filter((i) => !i.available && (!media_types.length || media_types.includes(i.media_type)))
      .filter((i) => [i.fields?.[prefix] ?? []].flat().some((v) => String(v).toLowerCase() === value.toLowerCase()))
      .map(({ plugin, media_type, id, title, link }) => ({ plugin, media_type, id, title, link, requested: mode === 'request' }));
    return change(`${APP}/follows`, (d) => {
      const key = [VISITOR.id, prefix, value.toLowerCase()].join('|');
      const before = d.tags.find((t) => t.key === key);
      const rec = { key, prefix, value, media_types, mode, created_at: before?.created_at || now(), checked_at: now(), titles };
      d.tags = before ? d.tags.map((t) => (t === before ? rec : t)) : [rec, ...d.tags];
      return rec;
    });
  },
  [`POST ${APP}/tags/unfollow`]: ({ body: { key } }, { change }) => change(`${APP}/follows`, (d) => {
    d.tags = d.tags.filter((t) => t.key !== key);
    return { unfollowed: key };
  }),
};

const problems = {
  [`POST ${APP}/problems`]: ({ body }, { change }) => change(`${APP}/problems`, (d) => {
    if (!String(body.message || '').trim()) throw new Error('problem description is required');
    const at = now();
    const { plugin, media_type, item_id, title, kind = 'other', message } = body;
    const id = `problem-${d.problems.length + 1}`;
    const rec = { key: id, id, reporter: VISITOR.id, reporter_name: VISITOR.name, plugin, media_type, item_id, title, kind, message: message.trim(), status: 'open', created_at: at, updated_at: at };
    d.problems.unshift(rec);
    return rec;
  }),
  [`POST ${APP}/problems/resolve`]: ({ body: { key, status = 'resolved', resolution } }, { change }) => change(`${APP}/problems`, (d) => {
    const rec = d.problems.find((p) => p.key === key);
    if (!rec) throw new Error('no such problem report');
    return Object.assign(rec, { status, ...(resolution ? { resolution } : {}), resolved_by: VISITOR.id, updated_at: now() });
  }),
};

export const routes = { ...requests, ...follows, ...problems };
