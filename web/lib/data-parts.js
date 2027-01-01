// What a copy of all that's the user's is made of, each part ticked but
// those they leave out: of a download, and of the copies in their storage.

import { el } from './el.js';

/** `parts` as they're ticked: the server's own, then each plugin's under it,
 *  then what's `left` out and isn't here now: `[{ id, label, things, of }]`,
 *  `of` the id of the plugin's row above it. */
export function partRows(parts, left = []) {
  const rows = parts.filter((p) => !p.plugin).map(({ id, label, things }) => ({ id, label, things }));
  const plugins = new Map();
  for (const p of parts.filter((p) => p.plugin)) {
    const [id] = p.id.split('/');
    if (!plugins.has(id)) plugins.set(id, [{ id, label: p.plugin }]);
    plugins.get(id).push({ id: p.id, label: p.label, things: p.things, of: id });
  }
  rows.push(...[...plugins.values()].flat());
  const here = new Set(rows.map((r) => r.id));
  return [...rows, ...left.filter((id) => !here.has(id)).map((id) => ({ id, label: `${id.replace(/^@/, '')} (nothing of it here now)` }))];
}

/** What's left out, in words, or that nothing is. */
export function leftOut(rows, left) {
  const out = rows.filter((r) => left.has(r.id) && !left.has(r.of)).map((r) => r.label);
  return out.length ? `Left out: ${out.join(', ')}` : 'Everything goes in it';
}

/** The parts to tick, folded under what's left out:
 *  `{ node, read }`, `read()` the ids left out. */
export function partsList(parts, chosen = []) {
  const [rows, left] = [partRows(parts, chosen), new Set(chosen)];
  const summary = el('summary', {}, leftOut(rows, left));
  const boxes = rows.map((r) => {
    const box = el('input', {
      type: 'checkbox',
      onchange: () => { if (box.checked) left.delete(r.id); else left.add(r.id); draw(); },
    });
    return { r, box };
  });
  const draw = () => {
    for (const { r, box } of boxes) {
      box.disabled = left.has(r.of);
      box.checked = !box.disabled && !left.has(r.id);
    }
    summary.textContent = leftOut(rows, left);
  };
  draw();
  const list = el('ul', { class: 'data-parts' }, boxes.map(({ r, box }) => el('li', { class: r.of ? 'data-part-of' : '' },
    el('label', {}, [box, ` ${r.label}`, r.things ? el('span', { class: 'muted text-sm' }, ` (${r.things})`) : null].filter(Boolean)))));
  return {
    node: el('details', { class: 'my-8' }, [
      summary,
      el('p', { class: 'muted text-sm' }, 'Untick what to leave out. Anything new here later goes in it, unless its plugin is left out whole.'),
      list,
    ]),
    read: () => [...left].sort(),
  };
}
