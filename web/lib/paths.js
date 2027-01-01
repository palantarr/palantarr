// A path inside a plugin's area (its app, UI files or docs), for a URL.

/** `a/b c` → `a/b%20c`: each segment encoded, the slashes kept. An empty,
 *  `.` or `..` segment throws: `fetch` would resolve it out of the plugin's
 *  area, so a plugin's screen could reach the rest of the API as the user. */
export function segments(path) {
  const text = String(path);
  if (text === '') return '';
  return text.split('/').map((s) => {
    if (s === '' || s === '.' || s === '..') throw new Error(`a path segment can't be empty, . or ..: ${text}`);
    return encodeURIComponent(s);
  }).join('/');
}
