// A title's other copies (item.action), shared by the native managers: each
// serves this module as `copies.js` and its own screen hands it its element
// (`palantarr.module('copies.js')`).
//
//   show(screen, plugin)  in `screen`, for an item of `plugin` that has other
//                         copies (`GET copies`): a Copies button that lists
//                         them, each with a button that makes it the one
//                         opened (`POST copies`). One with none shows nothing.

export async function show(screen, plugin) {
  const host = screen.palantarr;
  const item = host.context || {};
  screen.replaceChildren();
  if (item.plugin !== plugin || !item.item_id) return;
  const { el } = host;
  const list = el('div', { hidden: true });
  const button = el('button', { class: 'btn', type: 'button', text: 'Copies', onclick: () => { list.hidden = !list.hidden; } });
  const read = async () => {
    try {
      const { copies = [] } = await host.call('GET', 'copies', { query: { id: item.item_id } });
      list.replaceChildren(...copies.map((c) => copy(host, item.item_id, c, read)));
      screen.replaceChildren(...(copies.length ? [button, list] : []));
    } catch (e) {
      console.error('Could not read its copies', e);
      screen.replaceChildren(host.failed('Could not read its copies', e, read));
    }
  };
  await read();
}

/** The copy `c` of the item `id`, and the button that chooses it. */
function copy(host, id, c, read) {
  const { el } = host;
  const status = el('div', { class: 'muted text-sm' });
  const button = el('button', { class: 'btn btn-xs', type: 'button', text: 'Use this one' });
  const choose = async () => {
    button.disabled = true;
    status.textContent = 'Changing…';
    try {
      const { message } = await host.call('POST', 'copies', { body: { id, path: c.path } });
      host.toast(message);
      await read();
    } catch (e) {
      console.error('Could not use that copy', e);
      status.replaceChildren(host.failed('Could not use that copy', e, choose));
      button.disabled = false;
    }
  };
  button.addEventListener('click', choose);
  const more = (c.with || []).length;
  const about = [more ? `and ${more} more file${more === 1 ? '' : 's'}` : '', c.size_bytes ? host.bytes(c.size_bytes) : ''];
  return el('div', { class: 'mt-8' }, [
    el('div', { text: c.path }),
    el('div', { class: 'flex flex-wrap items-center gap-8 mt-4' }, [
      el('span', { class: 'muted text-sm', text: about.filter(Boolean).join(', ') }),
      button,
    ]),
    status,
  ]);
}
