// A manager's Releases (item.action), shared by the native managers: each
// serves this module as `releases.js` and its own screen hands it its
// element (`palantarr.module('releases.js')`).
//
//   show(screen, plugin, fields)  in `screen`, for an item of `plugin`: a
//                                 Releases button that lists every release the
//                                 indexers have (`GET releases`), as its profile
//                                 judges it, and Grab on any (`POST grab`).
//                                 `fields` ask for a part of the title first:
//                                 [{ name, label, required }], numbers, passed
//                                 in the query. Blocklist (`POST blocklist`) on
//                                 any, and on each release its files came from
//                                 (the context's `releases`). Before them, for a
//                                 title kept, whether it's monitored (`GET
//                                 monitor`) and Monitor or Unmonitor (`POST
//                                 monitor`).

export function show(screen, plugin, fields = []) {
  const host = screen.palantarr;
  const item = host.context || {};
  if (item.plugin !== plugin || !item.item_id) { screen.replaceChildren(); return; }
  const { el } = host;
  const inputs = fields.map((f) => el('input', {
    class: 'field-input max-w-90', type: 'number', min: '0', placeholder: f.label, title: f.label,
  }));
  const list = el('div', {});
  const search = async () => {
    const query = { id: item.item_id };
    for (const [i, f] of fields.entries()) {
      const v = inputs[i].value.trim();
      if (!v && f.required) { host.toast(`${f.label} is needed`, true); return; }
      if (v) query[f.name] = v;
    }
    list.replaceChildren(el('div', { class: 'muted', text: 'Searching…' }));
    let found;
    try {
      found = await host.call('GET', 'releases', { query });
    } catch (e) {
      list.replaceChildren(host.failed("Couldn't search", e, search));
      return;
    }
    list.replaceChildren(...table(host, item.item_id, found));
  };
  const from = (Array.isArray(item.releases) ? item.releases : []).map((name) =>
    el('div', { class: 'muted text-sm' }, [`From ${name} `, blocklist(host, item.item_id, name)]));
  screen.replaceChildren(
    monitoring(host, item.item_id),
    ...from,
    ...inputs,
    el('button', { class: 'btn', type: 'button', text: 'Releases', onclick: search }),
    list,
  );
}

/** Whether the item `id` is monitored (searched for while it's wanted or
 *  below its cutoff), and a button changing that; nothing for a title not
 *  kept. */
function monitoring(host, id) {
  const { el } = host;
  const box = el('span', {});
  const show = (on) => {
    const button = el('button', {
      class: 'btn',
      type: 'button',
      text: on ? 'Unmonitor' : 'Monitor',
      title: on ? 'Stop searching for it' : 'Search for it while it is wanted or below its cutoff',
      onclick: async () => {
        button.disabled = true;
        button.textContent = on ? 'Unmonitoring…' : 'Monitoring…';
        try {
          const res = await host.call('POST', 'monitor', { body: { id, monitored: !on } });
          host.toast(res.message);
          show(res.monitored);
        } catch (e) {
          console.error('Could not change whether it is monitored', e);
          host.toast(e.message, true);
          show(on);
        }
      },
    });
    box.replaceChildren(el('span', { class: 'muted text-sm', text: on ? 'Monitored ' : 'Unmonitored ' }), button);
  };
  const read = async () => {
    box.replaceChildren(el('span', { class: 'muted text-sm', text: 'Reading whether it is monitored…' }));
    try {
      const res = await host.call('GET', 'monitor', { query: { id } });
      if (res.kept) show(res.monitored); else box.replaceChildren();
    } catch (e) {
      box.replaceChildren(host.failed('Could not read whether it is monitored', e, read));
    }
  };
  read();
  return box;
}

/** A button blocklisting the release `name` for the item `id`. */
function blocklist(host, id, name) {
  const button = host.el('button', {
    class: 'btn btn-xs',
    type: 'button',
    text: 'Blocklist',
    title: 'Never grab it again; searched again if it is being fetched',
    onclick: async () => {
      button.disabled = true;
      try {
        const res = await host.call('POST', 'blocklist', { body: { id, release: name } });
        host.toast(res.searched ? `Blocklisted ${name}. ${res.searched}` : `Blocklisted ${name}`);
      } catch (e) {
        host.toast(e.message, true);
        button.disabled = false;
      }
    },
  });
  return button;
}

function table(host, id, found) {
  const { el } = host;
  const releases = found.releases || [];
  const rows = releases.map((r) => {
    const c = r.candidate || {};
    const grab = el('button', {
      class: r.rejected ? 'btn btn-xs' : 'btn btn-xs btn-primary',
      type: 'button',
      text: 'Grab',
      onclick: async () => {
        grab.disabled = true;
        try {
          const res = await host.call('POST', 'grab', { body: { id, release: c } });
          host.toast(res.grabbed ? `Grabbed ${c.title}` : `Couldn't hand off ${c.title}: see its history`, !res.grabbed);
        } catch (e) {
          host.toast(e.message, true);
        }
        grab.disabled = false;
      },
    });
    return el('tr', {}, [
      el('td', { text: c.title }),
      el('td', { class: 'muted', text: r.quality || '' }),
      el('td', { class: 'muted', text: host.bytes(c.size_bytes) }),
      el('td', { text: r.rejected ? '' : String(r.score) }),
      el('td', { class: r.rejected ? 'muted' : '', text: r.rejected || 'taken' }),
      el('td', {}, [grab, ' ', r.rejected === 'blocklisted' ? null : blocklist(host, id, c.title)]),
    ]);
  });
  const failed = host.unanswered(found.failures);
  return [
    ...(failed ? [failed] : []),
    releases.length
      ? el('table', { class: 'table' }, [
        el('thead', {}, [el('tr', {}, ['Release', 'Quality', 'Size', 'Score', 'Verdict', ''].map((h) => el('th', { text: h })))]),
        el('tbody', {}, rows),
      ])
      : el('div', { class: 'muted', text: 'No releases found.' }),
  ];
}
