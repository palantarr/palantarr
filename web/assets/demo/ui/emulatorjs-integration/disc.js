// A disc of several files, or a game of several discs, as EmulatorJS takes
// them: one file that opens it, and the others put where that one looks.

/** The most bytes of discs loaded together: past it, one is chosen. A page
 *  holds every file it plays in memory. */
export const AT_ONCE = 1.5 * 1024 ** 3;

/** Text naming a disc's other files, and the formats that name none, which
 *  go with the files of their own name. */
const SHEETS = ['m3u', 'cue', 'toc'];
const OF_THEIR_NAME = ['ccd', 'mds'];

const base = (path) => path.split('/').pop();
const folder = (path) => path.slice(0, path.length - base(path).length);
const extension = (path) => (base(path).includes('.') ? path.split('.').pop().toLowerCase() : '');
const stem = (path) => base(path).replace(/\.[^.]*$/, '').toLowerCase();
const isSheet = (path) => [...SHEETS, ...OF_THEIR_NAME].includes(extension(path));

/** Those of `assets` that are the game itself, each with its `path` in the
 *  library and its `kind`, by the item's `files`: not its copies, updates,
 *  add-ons, patches or manuals, unless there's nothing else. */
export function inPlace(files, assets) {
  const left = (files || []).map((f) => ({ path: String((f && f.name) || '').replace(/\\/g, '/'), kind: (f && f.kind) || null }));
  const placed = assets.map((asset) => {
    const name = String(asset.filename || '');
    const at = left.findIndex((f) => base(f.path).toLowerCase() === name.toLowerCase());
    return { ...asset, ...(at < 0 ? { path: name, kind: null } : left.splice(at, 1)[0]) };
  });
  const own = placed.filter((a) => !a.kind || a.kind === 'data' || a.kind === 'disc');
  return own.length ? own : placed;
}

/** The discs of the game that `game`, of `assets`, opens, in order: itself
 *  alone where it's a playlist, or there's no other its core `opens`. */
export function discsOf(assets, game, opens) {
  if (extension(game.path) === 'm3u') return [game];
  return [game, ...assets.filter((a) => a !== game && a.kind === 'disc' && opens.includes(extension(a.path)))];
}

/** `name` as the sheet `text` spells it; null where it isn't named. */
function said(text, name) {
  const plain = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const found = new RegExp(`(?:^\\s*|["\\\\/]|\\bFILE\\s+)(${plain})(?=\\s*$|["|]|\\s+\\w+\\s*$)`, 'im').exec(text);
  return found && found[1];
}

/** What of `assets` the `sheet`, holding `bytes`, goes with: each, and its
 *  name there. Of two of one name, the one in the sheet's own folder. */
function goesWith(sheet, bytes, assets) {
  const others = assets.filter((a) => a !== sheet);
  if (OF_THEIR_NAME.includes(extension(sheet.path))) {
    const its = others.filter((a) => stem(a.path) === stem(sheet.path) && !isSheet(a.path));
    return its.map((asset) => ({ asset, name: base(asset.path) }));
  }
  const text = new TextDecoder().decode(bytes);
  const near = (a) => folder(a.path) === folder(sheet.path);
  const named = new Map();
  for (const asset of [...others.filter(near), ...others.filter((a) => !near(a))]) {
    const name = said(text, base(asset.path));
    if (name && !named.has(name.toLowerCase())) named.set(name.toLowerCase(), { asset, name });
  }
  return [...named.values()];
}

/** The first file the `.cue` holding `bytes` names that isn't one of `its`:
 *  some cores say nothing of it, and start with no disc. */
function lacking(bytes, its) {
  const named = [...new TextDecoder().decode(bytes).matchAll(/^\s*FILE\s+(?:"([^"]+)"|(\S+))/gim)];
  const names = named.map(([, quoted, bare]) => (quoted || bare).split(/[\\/]/).pop());
  return names.find((name) => !its.some((of) => of.name.toLowerCase() === name.toLowerCase()));
}

/** The folder all of `paths` are in. */
function together(paths) {
  const [first, ...rest] = paths.map((p) => folder(p).split('/').slice(0, -1));
  const same = first.findIndex((part, i) => rest.some((p) => p[i] !== part));
  const parts = same < 0 ? first : first.slice(0, same);
  return parts.map((p) => `${p}/`).join('');
}

/** The bytes at a file's start that say whether it can be whole. */
const HEAD = 64;

/** The first bytes of `asset`, from the server. */
async function readHead(host, asset) {
  const { url } = await host.assetGrantUrl(asset.id);
  try {
    return await host.fetchStart(url, HEAD);
  } catch (e) {
    throw new Error(`couldn't read ${asset.filename}: ${e.message}`, { cause: e });
  }
}

/** Why one of `discs` can't be played, known before it's fetched, as the
 *  plugin reads its first bytes (src/games.rs); null where nothing says so.
 *  Only a `.chd`'s say. */
export async function brokenOf(host, discs) {
  for (const asset of discs.filter((d) => extension(d.path) === 'chd')) {
    const head = btoa(String.fromCharCode(...await readHead(host, asset)));
    const { broken } = await host.call('POST', 'whole', { body: { head, size_bytes: asset.size_bytes || null } });
    if (broken) return `${base(asset.path)}: ${broken}`;
  }
  return null;
}

/** What EmulatorJS is given to play `discs` (one, or several as a
 *  playlist), of an item's `assets`: the `name` and `bytes` of what opens
 *  them, and the other `files`, each by where that looks for it. Null for
 *  one file alone, which EmulatorJS fetches itself. `read(asset)` answers
 *  an asset's bytes. */
export async function given(assets, discs, read) {
  const [first] = discs;
  if (discs.length === 1 && !isSheet(first.path)) return null;
  const root = together(discs.map((d) => d.path));
  const at = (path) => `/${path.startsWith(root) ? path.slice(root.length) : base(path)}`;
  const files = {};
  const add = async (asset, path) => {
    if (files[path]) return;
    files[path] = await read(asset);
    if (!isSheet(asset.path)) return;
    const its = goesWith(asset, files[path], assets);
    const gone = extension(asset.path) === 'cue' && lacking(files[path], its);
    if (gone) throw new Error(`${base(asset.path)} names ${gone}, which isn't among this game's files`);
    for (const { asset: other, name } of its) {
      await add(other, at(folder(other.path) + name));
    }
  };
  for (const disc of discs) await add(disc, at(disc.path));
  if (discs.length > 1) {
    const list = discs.map((d) => at(d.path).slice(1)).join('\n');
    return { name: 'discs.m3u', bytes: new TextEncoder().encode(list), files };
  }
  const { [at(first.path)]: bytes, ...others } = files;
  return { name: base(first.path), bytes, files: others };
}

/** `asset`'s bytes, from the server. `onProgress(name, got, size)`. */
export async function readWhole(host, asset, onProgress = () => {}) {
  const { url } = await host.assetGrantUrl(asset.id);
  const said = (got, size) => onProgress(asset.filename, got, size || asset.size_bytes || got);
  try {
    return await host.fetchWithProgress(url, said);
  } catch (err) {
    throw new Error(`couldn't read ${asset.filename}: ${(err && err.message) || err}`);
  }
}
