// How the library draws items with their art: as covers, or as a list. The
// size is the page's `--cover`, a cover's least width.
//
// Each takes the host's `el`, the items, and `how`: `open(item, button)` on a click;
// `under(item)`, what's under its title; `details(item)`, a list's
// `[label, value]`s; `colour(type)`; `typeIcon(item, size)`; `typed`, whether
// each says its media type; `elsewhere(item)`, whether to grey it. An item
// the user is partway through (its row's `progress`) has a bar for how far.

export const STYLE = `
.covers { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--cover)), 1fr)); gap: 18px 14px; }
.no-titles .cover-title, .no-titles .cover-sub { display: none; }
.no-titles .covers { gap: 10px; }
.cover { display: flex; flex-direction: column; align-items: stretch; gap: 4px; padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; min-width: 0; }
.cover-art { width: 100%; aspect-ratio: 2 / 3; object-fit: cover; border-radius: 6px; background: var(--bg-elevated); border: 1px solid var(--border); }
.cover:hover .cover-art, .cover:focus-visible .cover-art { border-color: var(--accent-primary); }
.cover-place { height: 3px; border-radius: 2px; background: linear-gradient(to right, var(--accent-primary) var(--at), var(--border) var(--at)); }
.cover-blank { display: flex; flex-direction: column; justify-content: space-between; padding: 10px; background: linear-gradient(160deg, color-mix(in srgb, var(--type) 22%, var(--bg-elevated)), var(--bg-elevated)); font-size: 12px; font-weight: 600; color: var(--fg-primary); overflow: hidden; }
.cover-blank .type-icon { width: 20px; height: 20px; }
.cover-badge { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; margin: auto 0; opacity: 0.9; }
.cover-ext-label { font-size: 11px; font-weight: 700; letter-spacing: 0.08em; padding: 2px 7px; border-radius: 4px; background: rgba(0, 0, 0, 0.35); border: 1px solid rgba(255, 255, 255, 0.12); color: var(--fg-primary); }
.cover-title { font-size: 12px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.cover.elsewhere { opacity: 0.45; }
.cover-sub { font-size: 11px; color: var(--fg-muted); display: flex; gap: 6px; align-items: center; min-height: 20px; }
.lib-row { display: flex; align-items: center; gap: 12px; width: 100%; padding: 6px 8px; border: 0; border-bottom: 1px solid var(--border); background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
.lib-row:hover, .lib-row:focus-visible { background: var(--hover); }
.lib-row.elsewhere { opacity: 0.45; }
.lib-row .cover-art { --w: calc(var(--cover) * 0.35); --sit: 0.5; flex: none; width: var(--w); border-radius: 4px; }
.lib-row .cover-blank { align-items: center; justify-content: center; padding: 0; }
.lib-row-main { flex: 1 1 200px; min-width: 0; }
.lib-row .cover-title { font-size: 13px; }
.lib-row-details { flex: 2 1 0; min-width: 0; display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 2px 14px; font-size: 12px; }
@media (max-width: 640px) {
  .lib-row { flex-wrap: wrap; }
  .lib-row-details { flex: 1 1 100%; justify-content: flex-start; }
}
`;

function fileExtension(item) {
  const candidates = [
    item && Array.isArray(item.files) && item.files[0] && item.files[0].name,
    item && item.fields && item.fields.file_path,
    item && item.title,
  ];
  for (const raw of candidates) {
    const m = /\.([a-z0-9]{2,5})$/i.exec(String(raw || '').trim());
    if (m) return m[1].toUpperCase();
  }
  return '';
}

/** A media type's icon (`type`, as the host lists it), or its colour. */
export function typeIcon(el, colour, type, size = 14) {
  return type.icon
    ? el('img', { class: 'type-icon', src: type.icon, alt: '', style: `width:${size}px;height:${size}px` })
    : el('span', { class: 'type-dot', style: `background:${colour(type.id)}` });
}

/** How far into `item` the user is, in percent; null, not partway, or not known. */
const at = (item) => (item.progress && !item.progress.finished && item.progress.position > 0
  ? Math.max(1, Math.min(99, Math.round(item.progress.position * 100))) : null);

/** What's said under an item's title: how far into it the user is, and its
 *  subtitle. */
export const subtitle = (item) => [at(item) === null ? '' : `${at(item)}%`, item.subtitle].filter(Boolean).join(' · ');

const placeBar = (el, item) => (at(item) === null ? null : el('div', { class: 'cover-place', style: `--at:${at(item)}%` }));

/** An item's art. One that doesn't load is a blank cover, never a broken
 *  image: its media type's icon and, unless `small`, its file's extension
 *  as it is and its title. */
function art(el, item, how, { small = false } = {}) {
  const blank = () => {
    const ext = small ? '' : fileExtension(item);
    return el('div', { class: 'cover-art cover-blank', style: `--type:${how.colour(item.media_type)}` }, [
      how.typeIcon(item),
      ext ? el('div', { class: 'cover-badge' }, [el('span', { class: 'cover-ext-label', text: ext })]) : null,
      small ? null : el('span', { text: item.title }),
    ]);
  };
  return how.picture(item.image, { of: item.title, class: 'cover-art', cover: true, instead: blank });
}

const words = (el, item, how) => [
  el('div', { class: 'cover-title' }, how.typed ? [how.typeIcon(item, 12), ' ', item.title] : [item.title]),
  el('div', { class: 'cover-sub' }, how.under(item)),
];

const button = (el, item, how, cls, children) => el('button', {
  type: 'button', class: cls + (how.elsewhere(item) ? ' elsewhere' : ''), title: item.title, onclick: (e) => how.open(item, e.currentTarget),
}, children);

/** `items` as a grid of covers. */
export function covers(el, items, how) {
  return el('div', { class: 'covers' }, items.map((i) => button(el, i, how, 'cover', [art(el, i, how), placeBar(el, i), ...words(el, i, how)])));
}

/** `items` as a list: small art, the title over what's under it, and its
 *  details. */
export function rows(el, items, how) {
  return el('div', { class: 'lib-rows' }, items.map((i) => button(el, i, how, 'lib-row', [
    art(el, i, how, { small: true }),
    el('div', { class: 'lib-row-main' }, words(el, i, how)),
    el('div', { class: 'lib-row-details' }, how.details(i).map(([label, value]) =>
      el('span', {}, [el('span', { class: 'muted', text: `${label} ` }), value]))),
  ])));
}
