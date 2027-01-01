// Minimal markdown-to-HTML renderer. Hand-rolled (no dep) because the
// docs subset we ship uses a known feature set: headings (h1-h3),
// paragraphs, ordered/unordered lists, inline `code`, fenced ```code
// blocks```, tables, blockquotes, **bold**, *italic*, links, hr.
//
// Why hand-rolled: marked.js is ~30KB of features we don't use, and a
// 200-line renderer is much easier to audit + keep XSS-free than
// pulling in a parser-generator.
//
// XSS posture: a plugin's docs are its author's, not ours. Text is
// escaped, and a link or image keeps its URL only if the Home widget's
// sanitizer would (`cleanAttribute`: web, mail and relative URLs), an image
// also one relative to the doc (the docs viewer places it).

import { cleanAttribute } from './sanitize.js';

function headingId(raw) {
    return raw
        .toLowerCase()
        .replace(/`([^`]+)`/g, '$1')
        .replace(/[^\w\s-]/g, '')
        .trim()
        .replace(/\s+/g, '-');
}

// Rendered HTML is held aside as a token while the passes after it run, so
// none of them reads it as markdown or puts it inside an attribute.
const HOLD = '\u0000';
const HELD = /\u0000(\d+)\u0000/g;

/** `url` (escaped text), escaped again for an attribute, if `tag`'s
 * `attr` may hold it; else null. One holding rendered HTML never may. */
function safeUrl(tag, attr, url) {
    if (url.includes(HOLD)) return null;
    const entities = { amp: '&', lt: '<', gt: '>', quot: '"', '#39': "'" };
    const raw = url.replace(/&(amp|lt|gt|quot|#39);/g, (_, e) => entities[e]).trim();
    return cleanAttribute(tag, attr, raw, { relativeImages: true }) === null ? null : escapeHtml(raw);
}

function escapeHtml(s) {
    return s
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

/// Inline-markdown pass: code spans, bold, italic, links. Code spans
/// run FIRST so their contents (which often contain `*` and friends)
/// don't get re-interpreted as emphasis.
function renderInline(text) {
    const held = [];
    const hold = (html) => `${HOLD}${held.push(html) - 1}${HOLD}`;
    text = text.split(HOLD).join('');
    // Pull inline `code` spans out first, so their content isn't touched by
    // emphasis/link passes.
    text = text.replace(/`([^`]+)`/g, (_, code) => hold(`<code>${escapeHtml(code)}</code>`));
    text = escapeHtml(text);
    // Images ![alt](url) — must run BEFORE the link pattern, since
    // `![alt](url)` contains `[alt](url)` and would otherwise be
    // matched as a link with a stray `!` left in front. A URL that isn't
    // kept leaves the alt text; a link's, its label.
    text = text.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, (_, alt, url) => {
        const src = safeUrl('img', 'src', url);
        return src === null ? alt : hold(`<img src="${src}" alt="${alt.split(HOLD).join('')}">`);
    });
    text = text.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label, url) => {
        const href = safeUrl('a', 'href', url);
        return href === null ? label : hold(`<a href="${href}">${label}</a>`);
    });
    // Bold **text**.
    text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
    // Italic *text* — match `*text*` only when not abutting `**`.
    text = text.replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, '$1<em>$2</em>');
    // Put the held HTML back (a link's may hold an image's).
    while (text.includes(HOLD)) text = text.replace(HELD, (_, i) => held[Number(i)]);
    return text;
}

function renderTableRow(line, isHeader) {
    const cells = line
        .replace(/^\||\|$/g, '')
        .split('|')
        .map((c) => c.trim());
    const tag = isHeader ? 'th' : 'td';
    return `<tr>${cells.map((c) => `<${tag}>${renderInline(c)}</${tag}>`).join('')}</tr>`;
}

/// Parse a `<!-- tabs --> ... <!-- /tabs -->` body into `{ label, body }[]`.
/// The first heading inside the block sets the tab delimiter level (e.g. `###`
/// under `##`, or `####` under `###`), so deeper subheadings stay inside their
/// tab panel. Fenced code blocks are skipped so headings or comment examples
/// inside code aren't mistaken for tabs.
function parseTabs(lines) {
    const tabs = [];
    let level = null;
    let current = null;
    let inFence = false;
    for (const line of lines) {
        if (/^```/.test(line)) {
            inFence = !inFence;
            if (current) current.lines.push(line);
            continue;
        }
        if (!inFence) {
            const h = line.match(HEADING);
            if (h && (level === null || h[1].length === level)) {
                level = h[1].length;
                current = { label: h[2].trim(), lines: [] };
                tabs.push(current);
                continue;
            }
        }
        if (current) current.lines.push(line);
    }
    return tabs;
}

// The blocks, each a reader: at line `i` of `lines`, `{ html, next }` (its
// HTML, null for none, and the line after it), or null when it isn't one.

const TABS_OPEN = /^\s*<!--\s*tabs\s*-->\s*$/i;
const TABS_CLOSE = /^\s*<!--\s*\/tabs\s*-->\s*$/i;
const TABLE_ROW = /^\s*\|.*\|\s*$/;
const BULLET = /^\s*[-*]\s+/;
const NUMBERED = /^\s*\d+\.\s+/;
const HEADING = /^(#{1,6})\s+(.*)$/;

/// Tabbed section: `<!-- tabs -->` ... `<!-- /tabs -->`. Degrades to
/// normal subsections on GitHub where comments are hidden; unclosed or
/// empty, the opening comment is skipped and the rest drawn as it is.
function tabsBlock(lines, i) {
    if (!TABS_OPEN.test(lines[i])) return null;
    const inner = [];
    let j = i + 1;
    let inFence = false;
    for (; j < lines.length; j++) {
        if (/^```/.test(lines[j])) inFence = !inFence;
        if (!inFence && TABS_CLOSE.test(lines[j])) break;
        inner.push(lines[j]);
    }
    const tabs = j < lines.length ? parseTabs(inner) : [];
    if (!tabs.length) return { html: null, next: i + 1 };
    const buttons = tabs.map((t, idx) =>
        `<button type="button" class="docs-tab${idx === 0 ? ' active' : ''}" role="tab" aria-selected="${idx === 0 ? 'true' : 'false'}" data-tab="${idx}">${renderInline(t.label)}</button>`).join('');
    const panels = tabs.map((t, idx) =>
        `<div class="docs-tab-panel" role="tabpanel" data-tab="${idx}"${idx === 0 ? '' : ' hidden'}>${renderMarkdown(t.lines.join('\n'))}</div>`).join('');
    return { html: `<div class="docs-tabs"><div class="docs-tabs-bar" role="tablist">${buttons}</div>${panels}</div>`, next: j + 1 };
}

/// Fenced code (```lang ... ```); what follows the language isn't shown.
function fenceBlock(lines, i) {
    const fence = lines[i].match(/^```(\S*)[^`]*$/);
    if (!fence) return null;
    let j = i + 1;
    const buf = [];
    for (; j < lines.length && !/^```\s*$/.test(lines[j]); j++) buf.push(lines[j]);
    const classAttr = fence[1] ? ` class="lang-${escapeHtml(fence[1])}"` : '';
    return { html: `<pre><code${classAttr}>${escapeHtml(buf.join('\n'))}</code></pre>`, next: j + 1 };
}

/// A heading (h1-h3; deeper levels round to h3).
function headingBlock(lines, i) {
    const h = lines[i].match(HEADING);
    if (!h) return null;
    const level = Math.min(3, h[1].length);
    const slug = headingId(h[2]);
    const idAttr = slug ? ` id="${escapeHtml(slug)}"` : '';
    return { html: `<h${level}${idAttr}>${renderInline(h[2])}</h${level}>`, next: i + 1 };
}

function ruleBlock(lines, i) {
    return /^---+\s*$/.test(lines[i]) || /^\*\*\*+\s*$/.test(lines[i]) ? { html: '<hr>', next: i + 1 } : null;
}

/// A table: a header row, a separator, then body rows.
function tableBlock(lines, i) {
    if (!TABLE_ROW.test(lines[i]) || i + 1 >= lines.length || !/^\s*\|\s*:?-+/.test(lines[i + 1])) return null;
    const header = renderTableRow(lines[i], true);
    let j = i + 2;
    const rows = [];
    for (; j < lines.length && TABLE_ROW.test(lines[j]); j++) rows.push(renderTableRow(lines[j], false));
    return { html: `<table><thead>${header}</thead><tbody>${rows.join('')}</tbody></table>`, next: j };
}

/// A blockquote (single-level).
function quoteBlock(lines, i) {
    if (!/^\s*>/.test(lines[i])) return null;
    let j = i;
    const buf = [];
    for (; j < lines.length && /^\s*>/.test(lines[j]); j++) buf.push(lines[j].replace(/^\s*>\s?/, ''));
    return { html: `<blockquote>${renderInline(buf.join(' '))}</blockquote>`, next: j };
}

/// An unordered list; an item's continuation lines (no new marker, heading
/// or fence, non-blank) are its.
function bulletBlock(lines, i) {
    if (!BULLET.test(lines[i])) return null;
    const items = [];
    let j = i;
    while (j < lines.length && BULLET.test(lines[j])) {
        const buf = [lines[j].replace(BULLET, '')];
        for (j++; j < lines.length && lines[j].trim() !== '' && !BULLET.test(lines[j]) && !NUMBERED.test(lines[j])
            && !/^#{1,6}\s/.test(lines[j]) && !/^```/.test(lines[j]); j++) buf.push(lines[j].trim());
        items.push(`<li>${renderInline(buf.join(' '))}</li>`);
    }
    return { html: `<ul>${items.join('')}</ul>`, next: j };
}

function numberedBlock(lines, i) {
    if (!NUMBERED.test(lines[i])) return null;
    const items = [];
    let j = i;
    for (; j < lines.length && NUMBERED.test(lines[j]); j++) items.push(`<li>${renderInline(lines[j].replace(NUMBERED, ''))}</li>`);
    return { html: `<ol>${items.join('')}</ol>`, next: j };
}

/// A blank line: a paragraph break, nothing drawn.
function blankBlock(lines, i) {
    return lines[i].trim() === '' ? { html: null, next: i + 1 } : null;
}

/// A paragraph: consecutive lines that start no other block.
function paragraphBlock(lines, i) {
    const starts = (l) => l.trim() === '' || /^#{1,6}\s/.test(l) || /^```/.test(l) || BULLET.test(l) || NUMBERED.test(l)
        || /^\s*>/.test(l) || /^---+\s*$/.test(l) || TABLE_ROW.test(l);
    let j = i + 1;
    while (j < lines.length && !starts(lines[j])) j++;
    return { html: `<p>${renderInline(lines.slice(i, j).join(' '))}</p>`, next: j };
}

const BLOCKS = [tabsBlock, fenceBlock, headingBlock, ruleBlock, tableBlock, quoteBlock, bulletBlock, numberedBlock, blankBlock, paragraphBlock];

/// Block-pass renderer: walks the markdown a block at a time, the first
/// reader to take each line drawing it.
export function renderMarkdown(md) {
    const lines = md.replace(/\r\n?/g, '\n').split('\n');
    const out = [];
    for (let i = 0; i < lines.length;) {
        let block = null;
        for (const read of BLOCKS) if ((block = read(lines, i))) break;
        if (block.html !== null) out.push(block.html);
        i = block.next;
    }
    return out.join('\n');
}
