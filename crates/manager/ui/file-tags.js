// A manager's File types (item.action), shared by the native managers: each
// serves this module as `file-tags.js` and its own screen hands it its
// element (`palantarr.module('file-tags.js')`).
//
//   show(screen, plugin)  in `screen`, for an item of `plugin`: a File types
//                         button that lists each of its files with what it is
//                         and why (`GET file-tags`), and saves what a person
//                         says it is instead (`POST file-tags`).

export function show(screen, plugin) {
  const host = screen.palantarr;
  const item = host.context || {};
  if (item.plugin !== plugin || !item.item_id) { screen.replaceChildren(); return; }
  const { el } = host;
  const list = el('div', {});
  const read = async () => {
    list.replaceChildren(el('div', { class: 'muted', text: 'Reading what its files are…' }));
    try {
      const found = await host.call('GET', 'file-tags', { query: { id: item.item_id } });
      const files = found.files || [];
      list.replaceChildren(...(files.length
        ? files.map((f) => file(host, item.item_id, f, found.fields || [], read))
        : [el('div', { class: 'muted', text: 'It has no files.' })]));
    } catch (e) {
      console.error('Could not read what its files are', e);
      list.replaceChildren(host.failed('Could not read what its files are', e, read));
    }
  };
  screen.replaceChildren(el('button', { class: 'btn', type: 'button', text: 'File types', onclick: read }), list);
}

const FORMAT = 'format';
const prefixOf = (tag) => tag.slice(0, tag.indexOf(':'));
const valueOf = (tag) => tag.slice(tag.indexOf(':') + 1);

/** The file `f` of the item `id`: what it goes by, what it was found to be
 *  and why, and an input for its format and each of `fields`. */
function file(host, id, f, fields, read) {
  const { el } = host;
  const byPerson = f.corrected || [];
  const found = f.detected || [];
  const inputs = [{ id: FORMAT, label: 'Format', options: [] }, ...fields].map((field) => {
    const theirs = byPerson.find((t) => prefixOf(t) === field.id);
    return { prefix: field.id, label: field.label, input: input(el, field, theirs ? valueOf(theirs) : '') };
  });
  const status = el('div', { class: 'muted text-sm' });
  const buttons = [];
  const save = async (tags) => {
    for (const b of buttons) b.disabled = true;
    status.textContent = 'Saving…';
    try {
      const res = await host.call('POST', 'file-tags', { body: { id, path: f.path, tags } });
      host.toast(res.message);
      await read();
    } catch (e) {
      console.error('Could not save what the file is', e);
      status.replaceChildren(host.failed('Could not save what the file is', e, () => save(tags)));
      for (const b of buttons) b.disabled = false;
    }
  };
  // What was corrected of a kind that has no input here is kept.
  const others = byPerson.filter((t) => !inputs.some((i) => i.prefix === prefixOf(t)));
  buttons.push(el('button', {
    class: 'btn btn-xs btn-primary',
    type: 'button',
    text: 'Save',
    onclick: () => save([
      ...others,
      ...inputs.filter((i) => i.input.value.trim()).map((i) => `${i.prefix}:${i.input.value.trim()}`),
    ]),
  }));
  if (byPerson.length) {
    buttons.push(el('button', { class: 'btn btn-xs', type: 'button', text: 'Use what was found', onclick: () => save([]) }));
  }
  const why = !f.asked
    ? 'Nothing has said what it is yet: the next scan asks.'
    : f.unread ? `Judged by its name and folder: ${f.unread}.` : '';
  return el('div', { class: 'mt-8' }, [
    el('div', { text: f.path }),
    ...(f.broken ? [el('div', { class: 'notice text-sm', text: `It can't be whole: ${f.broken}. Put a whole one in its place, or pick another release.` })] : []),
    el('div', { class: 'muted text-sm', text: (f.tags || []).join(', ') || 'Not known' }),
    ...found.map((t) => el('div', { class: 'muted text-sm', text: `${t.tag}, ${t.confidence}%: ${t.why || ''}` })),
    ...(why ? [el('div', { class: 'muted text-sm', text: why })] : []),
    el('div', { class: 'flex flex-wrap items-center gap-8 mt-4' }, [
      ...inputs.map((i) => el('label', { class: 'flex items-center gap-4 text-sm' }, [i.label, i.input])),
      ...buttons,
    ]),
    status,
  ]);
}

/** An input for `field` at `value`: its options to pick from, else text.
 *  Empty is what was found. */
function input(el, field, value) {
  const options = field.options || [];
  if (!options.length) {
    return el('input', { class: 'field-input max-w-90', type: 'text', placeholder: 'As found', value });
  }
  const select = el('select', { class: 'field-input max-w-90' }, [
    el('option', { value: '', text: 'As found' }),
    ...options.map((o) => el('option', { value: o.value, text: o.label || o.value })),
  ]);
  select.value = value;
  return select;
}
