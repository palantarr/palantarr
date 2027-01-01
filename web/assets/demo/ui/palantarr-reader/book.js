// The reader's own helpers for what it opens: a CBZ's pages, an EPUB's
// container, spine and paths, image types, reading direction and spreads.
// Reading the ZIP itself is zip.js, served beside it from palantarr-zip-js.

const IMAGE_RE = /\.(jpe?g|png|webp|gif|avif)$/i;

/** Natural sort comparator so `page2.jpg` sorts before `page10.jpg`. */
export function naturalCompare(a, b) {
  return String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: 'base' });
}

/** Filters and naturally orders comic page image entries from a CBZ archive. */
export function comicPageEntries(entries) {
  return (entries || [])
    .filter((e) => e && !e.name.endsWith('/') && !e.name.startsWith('__MACOSX/') && IMAGE_RE.test(e.name))
    .sort((a, b) => naturalCompare(a.name, b.name));
}

/** Parses EPUB `container.xml` to find the root OPF path. */
export function parseContainerOpfPath(containerXml) {
  const m = /full-path\s*=\s*["']([^"']+)["']/i.exec(String(containerXml || ''));
  return m ? m[1] : null;
}

/** Resolves a relative href inside an EPUB ZIP against `baseFilePath` (e.g. `OEBPS/text/ch1.xhtml`). */
export function resolveZipPath(baseFilePath, relHref) {
  if (!relHref) return null;
  const clean = String(relHref).split('#')[0].split('?')[0].trim();
  if (!clean || /^[a-z]+:/i.test(clean)) return null;
  const decoded = (() => {
    try { return decodeURIComponent(clean); } catch { return clean; }
  })();
  const baseParts = String(baseFilePath || '').split('/').slice(0, -1);
  const parts = decoded.startsWith('/') ? [] : baseParts;
  for (const seg of decoded.split('/')) {
    if (!seg || seg === '.') continue;
    if (seg === '..') parts.pop();
    else parts.push(seg);
  }
  return parts.join('/');
}

/** Guesses an image MIME type from its archive path. */
export function imageMimeType(path) {
  const lower = String(path || '').toLowerCase();
  if (lower.endsWith('.jpg') || lower.endsWith('.jpeg')) return 'image/jpeg';
  if (lower.endsWith('.png')) return 'image/png';
  if (lower.endsWith('.webp')) return 'image/webp';
  if (lower.endsWith('.gif')) return 'image/gif';
  if (lower.endsWith('.svg')) return 'image/svg+xml';
  if (lower.endsWith('.avif')) return 'image/avif';
  return 'application/octet-stream';
}

/** The reading direction to start in (`rtl` or `ltr`): the item's
 *  `reading_direction` field, else rtl for manga. */
export function defaultReadingDirection(context, mediaType) {
  const explicit = String(context?.fields?.reading_direction || '').toLowerCase();
  if (explicit === 'rtl' || explicit === 'ltr') return explicit;
  const mt = String(mediaType || context?.media_type || '').toLowerCase();
  return mt === 'manga' ? 'rtl' : 'ltr';
}

/** Parses an EPUB OPF document into ordered chapter paths relative to the archive root. */
export function parseEpubSpine(opfXml, opfPath) {
  const baseDir = opfPath && opfPath.includes('/') ? opfPath.slice(0, opfPath.lastIndexOf('/') + 1) : '';
  const manifest = new Map();
  const itemRe = /<item\b([^>]+)>/gi;
  let m;
  while ((m = itemRe.exec(String(opfXml || '')))) {
    const attrs = m[1];
    const id = /\bid\s*=\s*["']([^"']+)["']/i.exec(attrs);
    const href = /\bhref\s*=\s*["']([^"']+)["']/i.exec(attrs);
    if (id && href) manifest.set(id[1], decodeURIComponent(href[1]));
  }
  const chapters = [];
  const refRe = /<itemref\b[^>]*\bidref\s*=\s*["']([^"']+)["']/gi;
  while ((m = refRe.exec(String(opfXml || '')))) {
    const href = manifest.get(m[1]);
    if (href) chapters.push(baseDir + href.replace(/^\.\//, ''));
  }
  return chapters;
}

/** The first of 0 to `count` that `reached` takes, as it takes every one
 *  after it; `count` if none. */
export function firstReached(count, reached) {
  let [from, to] = [0, count];
  while (from < to) {
    const middle = Math.floor((from + to) / 2);
    if (reached(middle)) to = middle; else from = middle + 1;
  }
  return from;
}

/** A chapter's `parts` in order (a text's string, or null for a picture)
 *  counted by what's read in them: a character that isn't a space, or a
 *  picture, is one, so the count is the same however the chapter is laid
 *  out. `count`, and `at(n)`: which part the nth is in, and where. */
export function readingUnits(parts) {
  const units = parts.map((text) => (text === null ? 1 : text.replace(/\s/g, '').length));
  const ends = [];
  let count = 0;
  for (const n of units) ends.push(count += n);
  const at = (n) => {
    const part = ends.findIndex((end) => n < end);
    if (part < 0) return null;
    let left = n - (ends[part] - units[part]);
    if (parts[part] === null) return { part, offset: 0 };
    return { part, offset: [...parts[part].matchAll(/\S/g)][left].index };
  };
  return { count, at };
}

/** Returns true when `viewportWidth` is at least double `singlePageWidth` (default 2-page spread). */
export function shouldDefaultTwoPage(viewportWidth, singlePageWidth) {
  return Number.isFinite(viewportWidth) && Number.isFinite(singlePageWidth)
    && singlePageWidth > 0 && viewportWidth >= singlePageWidth * 2;
}

/** Returns the 0-based page indices for the current spread (1 or 2 pages). */
export function spreadIndices(index, total, twoPage) {
  if (total <= 0) return [];
  const i = Math.max(0, Math.min(total - 1, index));
  if (!twoPage || i + 1 >= total) return [i];
  return [i, i + 1];
}
