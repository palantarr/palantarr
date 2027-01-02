// The server's log as its page shows it: which lines, in what order and in
// what words.

/** What the page may show, by the value its choice has: the first, until
 *  another is chosen. */
export const SHOWS = [
  ['news', 'What matters', (e) => e.news],
  ['warn', 'Warnings and errors', (e) => e.level === 'warn' || e.level === 'error'],
  ['error', 'Errors', (e) => e.level === 'error'],
  ['all', 'Everything', () => true],
];

/** The plugin choice's value for what's about none. */
export const SERVER = '-';

/** The most lines the page holds: as many as the server keeps. */
export const MOST = 2000;

/** `entries` (newest first) with `more` among them, the newest first
 *  whatever order they came in, and no more than the page holds. A plugin's
 *  come as it checks in, after the server's own of the same moment. */
export function withMore(entries, more) {
  const at = (e) => Date.parse(e.at) || 0;
  return [...entries, ...more].sort((a, b) => at(b) - at(a) || b.id - a.id).slice(0, MOST);
}

/** An entry in words: `{ text, more }`, what happened (an administrator's
 *  act, in a sentence) and the rest of what it says. */
export function wordsOf(e) {
  const fields = { ...e.fields };
  if (fields.audit !== 'true') {
    return { text: e.message, more: Object.entries(fields).filter(([, v]) => v !== '').map(([k, v]) => `${k}: ${v}`).join(' · ') };
  }
  const about = [fields.target_kind, fields.target_id].filter(Boolean).join(' ');
  return { text: [`${fields.actor || 'Someone'}: ${fields.action}`, about].filter(Boolean).join(', '), more: fields.detail || '' };
}

/** What an entry's level is called. */
export const levelName = (e) => ({ error: 'Error', warn: 'Warning' })[e.level] || (e.fields && e.fields.audit === 'true' ? 'Action' : 'Info');

/** An entry on one line, to copy: `name` gives a plugin's. */
export function lineOf(e, name) {
  const { text, more } = wordsOf(e);
  return [e.at, levelName(e), e.plugin ? name(e.plugin) : 'Server', more ? `${text} (${more})` : text].join('  ');
}

/** Whether `e` is shown by `{ show, plugin, text }`: a choice of SHOWS, a
 *  plugin's id (SERVER, none; empty, any), and words that are all in it. */
export function shown(e, { show, plugin, text }, name) {
  if (!SHOWS.find(([value]) => value === show)[2](e)) return false;
  if (plugin && (e.plugin || SERVER) !== plugin) return false;
  const line = lineOf(e, name).toLowerCase();
  return text.toLowerCase().split(/\s+/).every((word) => line.includes(word));
}
