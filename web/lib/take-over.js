// What a plugin can take over of those it replaces, in its details: all
// that another kept, its users' too, once an admin says so.

import { el, failed } from './el.js';

/** What `r` (`{ plugin, name, documents, running }`) has for `name`. */
export function replacedSays(name, { name: from, documents, running }) {
  const kept = `${from} keeps ${documents.toLocaleString()} ${documents === 1 ? 'document' : 'documents'} that ${name} can take over`;
  return running ? `${kept}, once ${from} is stopped.` : `${kept}.`;
}

/** What `name` can take over: `read()` answers what there is, `take(plugin)`
 *  has it moved, `confirm(title, text)` asks first. Empty with nothing to. */
export function takeOverPanel(name, { read, take, confirm, toast }) {
  const box = el('div', { class: 'plugin-settings' });
  const head = () => el('div', { class: 'group-head p-0 mt-18' }, 'Takes over from');
  const button = (text, onclick) => el('button', { type: 'button', class: 'btn btn-xs', onclick }, text);
  const line = (r) => {
    const said = el('div', { class: 'text-sm', role: 'status' }, replacedSays(name, r));
    const go = async () => {
      if (!await confirm(`Take over from ${r.name}?`, `${name} gets all that ${r.name} keeps, every user's too, and ${r.name} is left with nothing. This can't be undone here. ${r.name}'s settings and approvals aren't moved.`)) return;
      said.replaceChildren(`Moving what ${r.name} keeps…`);
      try {
        const { documents } = await take(r.plugin);
        toast(`${name}: took over ${documents.toLocaleString()} ${documents === 1 ? 'document' : 'documents'} from ${r.name}`);
      } catch (e) {
        console.error(`${name}: taking over from ${r.plugin} failed`, e);
        toast(`Nothing was moved: ${(e && e.message) || e}`, true);
      }
      await load();
    };
    return el('div', { class: 'plugin-setting' }, [said, r.running ? button('Check again', load) : button(`Take over from ${r.name}`, go)]);
  };
  const load = async () => {
    try {
      const { plugins } = await read();
      box.replaceChildren(...(plugins.length ? [head(), ...plugins.map(line)] : []));
    } catch (e) {
      box.replaceChildren(head(), failed(`Couldn't read what ${name} can take over`, e, load));
    }
  };
  box.ready = load();
  return box;
}
