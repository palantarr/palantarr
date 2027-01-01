// What the Home html widget keeps of a widget's HTML: an allowlist, since a
// blocklist misses what a browser still runs (`java&#9;script:`).

import { imageSrc } from './el.js';

const TAGS = new Set([
  'a', 'abbr', 'b', 'blockquote', 'br', 'caption', 'cite', 'code', 'col', 'colgroup', 'dd', 'del', 'details', 'div',
  'dl', 'dt', 'em', 'figcaption', 'figure', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'i', 'img', 'ins', 'kbd', 'li',
  'mark', 'ol', 'p', 'pre', 'q', 's', 'small', 'span', 'strong', 'sub', 'summary', 'sup', 'table', 'tbody', 'td',
  'tfoot', 'th', 'thead', 'tr', 'u', 'ul',
]);

// Attributes kept, by tag (`*` for any kept tag); URLs are checked apart.
const ATTRIBUTES = {
  '*': ['title', 'lang', 'dir'],
  a: ['href'],
  img: ['src', 'alt', 'width', 'height'],
  td: ['colspan', 'rowspan'],
  th: ['colspan', 'rowspan', 'scope'],
  col: ['span'],
  colgroup: ['span'],
  ol: ['start'],
};

// Schemes a URL may have, by attribute: parsed as the browser would, so tabs,
// newlines and case can't disguise another.
const SCHEMES = { href: ['http:', 'https:', 'mailto:'], src: ['http:', 'https:'] };

// What a URL without a scheme is read against.
const BASE = 'https://app.invalid/';

/** Whether an element named `tag` is kept (with its children). */
export function allowedTag(tag) {
  return TAGS.has(String(tag).toLowerCase());
}

/** The value `name` keeps on `tag`, or null to drop it. A URL with no
 *  scheme is the app's: a link's only if the browser reads it so (not
 *  `//evil.example`); an image's only as `imageSrc` allows, or, with
 *  `relativeImages` (a doc's, placed by the docs viewer), relative to the
 *  page and not its root. */
export function cleanAttribute(tag, name, value, { relativeImages = false } = {}) {
  const t = String(tag).toLowerCase();
  const n = String(name).toLowerCase();
  if (![...ATTRIBUTES['*'], ...(ATTRIBUTES[t] || [])].includes(n)) return null;
  const schemes = SCHEMES[n];
  if (!schemes) return String(value);
  const text = String(value).trim();
  let url;
  try {
    url = new URL(text, BASE);
  } catch {
    return null;
  }
  if (!schemes.includes(url.protocol)) return null;
  // As the browser reads it: tabs and newlines dropped.
  const plain = text.replace(/[\t\n\r]/g, '');
  const schemed = /^[a-z][a-z\d+.-]*:/i.test(plain);
  if (n === 'src') return relativeImages && !schemed && !/^[/\\]/.test(plain) ? text : imageSrc(text);
  return schemed || url.origin === new URL(BASE).origin ? text : null;
}
