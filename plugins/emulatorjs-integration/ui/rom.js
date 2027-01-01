// How EmulatorJS is given a game: its name, and the key its saves are kept
// by. Which of an item's files it is, src/games.rs says.

/** `url` with the file's name after `#`, which is never sent: EmulatorJS
 *  names the game by what follows the last `/`, and a core goes by its
 *  extension. */
export function namedUrl(url, asset) {
  const name = String((asset && asset.filename) || 'game').split(/[/\\]/).pop();
  return `${url}#/${name.replace(/[^\p{L}\p{N}._ ()[\]-]/gu, '_')}`;
}

/** The library's folder `filename` is in, however deep, by its item's `files`
 *  (each a path within its library): the file of that name's, else, for one
 *  from inside an archive, the only folder they're in. None known, null. */
export function folderOf(files, filename) {
  const paths = (files || []).map((f) => String((f && f.name) || '').split(/[\\/]/));
  const named = paths.filter((p) => p.at(-1).toLowerCase() === String(filename).toLowerCase());
  const folders = new Set((named.length ? named : paths).map((p) => (p.length > 1 && !p[0].endsWith(':') ? p[0] : '')));
  return (folders.size === 1 && [...folders][0]) || null;
}

export function saveKeyFor(ctx, asset) {
  const raw = `${ctx?.plugin || 'game'}:${ctx?.item_id || asset?.id || 'rom'}`;
  return raw.replace(/[^a-zA-Z0-9:._-]/g, '_').slice(0, 180);
}
