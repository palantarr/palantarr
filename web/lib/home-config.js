// A Home widget's settings, in a modal: its title, and each parameter its
// fill declares (a button list and HTML for the shell's own).

import { api } from './api.js';
import { el, clear, toast } from './dom.js';
import { openModal } from './modal.js';
import { optionNodes } from './plugin-settings.js';
import { defaultButtons } from './widget-params.js';

const TONES = [['default', 'Default'], ['accent', 'Accent'], ['ok', 'Green'], ['warn', 'Amber'], ['err', 'Red']];

/** One button's row in the button editor: its icon, label, link and tone,
 *  edited in place, and moved or removed in `items` (then `redraw`n). */
function buttonEditorRow(items, idx, redraw) {
  const btn = items[idx];
  const input = (key, attrs) => {
    const node = el('input', { type: 'text', class: 'field-input', value: btn[key] || '', oninput: () => { btn[key] = node.value; }, ...attrs });
    return node;
  };
  const toneIn = el('select', {
    class: 'field-input home-btn-editor-tone',
    onchange: () => { btn.tone = toneIn.value; },
  }, TONES.map(([val, lbl]) => el('option', { value: val, selected: (btn.tone || 'default') === val }, lbl)));
  const swap = (other) => { [items[other], items[idx]] = [items[idx], items[other]]; redraw(); };
  return el('div', { class: 'home-btn-editor-row' }, [
    input('icon', { class: 'field-input home-btn-editor-icon', placeholder: 'Icon', title: 'Optional emoji or short text' }),
    input('label', { placeholder: 'Label' }),
    input('url', { placeholder: '#plugins or https://…' }),
    toneIn,
    el('div', { class: 'home-btn-editor-acts' }, [
      el('button', { class: 'icon-btn', type: 'button', title: 'Move up', disabled: idx === 0, onclick: () => { if (idx > 0) swap(idx - 1); } }, '↑'),
      el('button', {
        class: 'icon-btn', type: 'button', title: 'Move down', disabled: idx === items.length - 1,
        onclick: () => { if (idx < items.length - 1) swap(idx + 1); },
      }, '↓'),
      el('button', { class: 'icon-btn danger', type: 'button', title: 'Remove button', onclick: () => { items.splice(idx, 1); redraw(); } }, '✕'),
    ]),
  ]);
}

/** The button panel's editor for parameter `p`: `{ node, value }`. */
function buttonsEditor(p, current, views) {
  const items = Array.isArray(current) ? JSON.parse(JSON.stringify(current)) : defaultButtons(views);
  const rowsHost = el('div', { class: 'home-btn-editor-list' });
  const drawRows = () => {
    clear(rowsHost);
    if (!items.length) rowsHost.appendChild(el('div', { class: 'muted text-sm' }, 'No buttons yet — click "+ Add button" below.'));
    items.forEach((_, idx) => rowsHost.appendChild(buttonEditorRow(items, idx, drawRows)));
  };
  drawRows();
  const node = el('div', { class: 'field mb-10' }, [
    el('div', { class: 'flex items-center justify-between mb-6' }, [
      el('span', { class: 'muted' }, p.label),
      el('button', {
        class: 'btn btn-xs',
        type: 'button',
        onclick: () => { items.push({ label: 'New link', url: '#plugins', icon: '', tone: 'default' }); drawRows(); },
      }, '+ Add button'),
    ]),
    rowsHost,
    p.description ? el('span', { class: 'muted text-xs mt-4' }, p.description) : null,
  ]);
  const value = () => items
    .map((b) => ({
      label: String(b.label || '').trim(),
      url: String(b.url || '').trim(),
      icon: String(b.icon || '').trim(),
      tone: String(b.tone || 'default'),
    }))
    .filter((b) => b.label);
  return { node, value };
}

/** A parameter's input by its kind; `choices` are those the plugin
 *  answered for an `options_from` one. */
function paramInput(p, current, choices) {
  if (p.kind === 'select') {
    return el('select', { class: 'field-input' },
      (p.options || []).map((o) => el('option', { value: o.value, selected: String(current) === String(o.value) }, o.label)));
  }
  if (p.kind === 'bool') return el('input', { type: 'checkbox', ...(current === true || current === 'true' ? { checked: '' } : {}) });
  if (p.kind === 'number') return el('input', { type: 'number', class: 'field-input', value: current === '' ? '' : String(current) });
  if (choices) {
    const known = choices.some((o) => String(o.value) === String(current));
    return el('select', { class: 'field-input', value: known ? String(current) : '' }, optionNodes([{ value: '', label: 'Choose…' }, ...choices]));
  }
  return el('input', { type: 'text', class: 'field-input', value: String(current ?? '') });
}

/** A parameter's value from its input, or undefined to leave it out. */
function paramValue(p, input) {
  if (p.kind === 'bool') return !!input.checked;
  if (p.kind === 'number') return input.value.trim() !== '' ? Number(input.value) : undefined;
  return input.value !== '' ? input.value : undefined;
}

/** Choices the plugin learns as it runs (`options_from`), by parameter:
 *  without them, the parameter is typed in. */
async function fetchedChoices(def) {
  const asked = (def.parameters || []).filter((p) => p.options_from).map(async (p) => {
    try {
      const choices = await api.pluginApp(def.plugin, 'GET', p.options_from);
      return Array.isArray(choices) && choices.length ? [p.id, choices] : null;
    } catch (e) {
      console.error(`Couldn't load the choices for ${p.label || p.id}:`, e);
      toast(`Couldn't load the choices for ${p.label || p.id}, so type it in: ${e.message || e}`, true);
      return null;
    }
  });
  return new Map((await Promise.all(asked)).filter(Boolean));
}

/** A parameter's field: its editor and a way to read its value. */
function paramField(p, current, { views, choices }) {
  if (p.kind === 'buttons') return buttonsEditor(p, current, views);
  const note = p.description ? el('span', { class: 'muted text-xs' }, p.description) : null;
  if (p.kind === 'html') {
    const area = el('textarea', {
      class: 'field-input home-html-editor',
      rows: '8',
      placeholder: '<h3>Heading</h3><p>Your custom HTML here…</p>',
    }, String(current ?? ''));
    return { node: el('label', { class: 'field mb-10' }, [el('span', { class: 'muted' }, p.label), area, note]), value: () => area.value };
  }
  const input = paramInput(p, current, choices);
  return { node: el('label', { class: 'field mb-10' }, [el('span', { class: 'muted' }, p.label), input, note]), value: () => paramValue(p, input) };
}

/** Widget `w`'s settings (its fill `def`'s parameters) in a modal; applied,
 *  they're set on `w` and `onApply` is called. */
export async function openConfigureModal(w, def, { views, onApply }) {
  let close = () => {};
  const titleInput = el('input', { type: 'text', class: 'field-input', value: w.title || '', placeholder: def.label });
  const fetched = await fetchedChoices(def);
  const params = (def.parameters || []).map((p) => {
    const current = w.parameters && w.parameters[p.id] != null ? w.parameters[p.id] : (p.default ?? '');
    return [p.id, paramField(p, current, { views, choices: fetched.get(p.id) })];
  });
  const apply = () => {
    const t = titleInput.value.trim();
    if (t) w.title = t; else delete w.title;
    w.parameters = Object.fromEntries(params.map(([id, f]) => [id, f.value()]).filter(([, v]) => v !== undefined));
    close();
    onApply();
  };
  const wide = def.plugin === 'shell' && (def.id === 'buttons' || def.id === 'html');
  close = openModal('home-configure', el('div', { class: `settings-modal ${wide ? 'w-620' : 'w-460'}` }, [
    el('div', { class: 'settings-head' }, [
      el('h3', {}, `Configure ${def.label}`),
      el('button', { class: 'icon-btn', type: 'button', title: 'Close', 'aria-label': 'Close', onclick: () => close() }, '✕'),
    ]),
    el('div', { class: 'settings-body' }, [
      el('label', { class: 'field mb-10' }, [el('span', { class: 'muted' }, 'Title override (optional)'), titleInput]),
      ...params.map(([, f]) => f.node),
      el('div', { class: 'flex gap-8 justify-end mt-14' }, [
        el('button', { class: 'btn btn-xs', type: 'button', onclick: () => close() }, 'Cancel'),
        el('button', { class: 'btn btn-xs btn-primary', type: 'button', onclick: apply }, 'Apply'),
      ]),
    ]),
  ]));
}
