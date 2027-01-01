// EmulatorJS: a visitor's in-game saves, save states and settings, as its
// backend keeps them (src/lib.rs, src/parts.rs). One browser tab writes
// them, so none is ever kept twice. The one core the demo has is built with
// the site.

const APP = '/plugins/emulatorjs-integration/app';
const collection = (name) => `${APP}/${name}`;
const NONE = { items: {} };

const bytesOf = (doc) => (doc.file ? doc.file.size : typeof doc.data === 'string' ? atob(doc.data).length : JSON.stringify(doc.data).length);

/** The routes of the documents in `name`. */
const documents = (name) => ({
  [`GET ${collection(name)}`]: async ({ query }, { read }) => {
    const { items } = await read(collection(name), {}, NONE);
    return {
      items: Object.entries(items).filter(([key]) => key.startsWith(query.prefix || ''))
        .map(([key, { version, updated_at, ...doc }]) => ({ key, title: doc.title, bytes: bytesOf(doc), version, updated_at })),
    };
  },
  [`GET ${collection(name)}/:key`]: async ({ key }, { read }) => {
    const doc = (await read(collection(name), {}, NONE)).items[key];
    return { found: !!doc, version: doc ? doc.version : 0, ...(doc && doc.file ? { file: doc.file } : { data: doc ? doc.data : null }) };
  },
  [`POST ${collection(name)}/:key`]: ({ key, body: { data, file, title } }, { change }) => change(collection(name), ({ items }) => {
    const version = (items[key]?.version || 0) + 1;
    items[key] = { ...(file ? { file } : { data }), title, version, updated_at: new Date().toISOString() };
    return { saved: true, bytes: bytesOf(items[key]), version };
  }, NONE),
  [`POST ${collection(name)}/:key/delete`]: ({ key }, { change }) => change(collection(name), ({ items }) => {
    const deleted = key in items;
    delete items[key];
    return { deleted };
  }, NONE),
});

const part = (sha256) => `${APP}/parts/${sha256}`;
const NOTHING = { data: '' };

export const routes = {
  [`GET ${APP}/core/*file`]: () => ({ held: true }),
  // Which of an item's files is its game: the demo's items have one file each.
  [`POST ${APP}/game`]: ({ body }) => (body.files.length ? { file: 0, system: { system: 'gb', label: 'Game Boy', core: 'gambatte' }, firmware: { files: [] } } : null),
  ...documents('settings'),
  ...documents('sram'),
  ...documents('saves'),
  [`GET ${APP}/parts/:sha256`]: async ({ sha256, query }, { read }) => {
    const bytes = atob((await read(part(sha256), {}, NOTHING)).data);
    if (query.from != null) return { data: btoa(bytes.slice(Number(query.from))) };
    return { held: bytes.length > 0 && bytes.length === Number(query.size), got: bytes.length };
  },
  [`POST ${APP}/parts/:sha256`]: ({ sha256, body }, { change }) => change(part(sha256), (d) => {
    const bytes = atob(d.data).slice(0, body.at) + atob(body.data);
    d.data = btoa(bytes);
    return { held: bytes.length === body.size, got: bytes.length };
  }, NOTHING),
};
