// The Log: what the server did and what went wrong, newest first, as it
// happens, for who tends it.

import { followLog, isDemo } from './api.js';
import { copyText, el, failed, toast } from './dom.js';
import { SERVER, SHOWS, levelName, lineOf, shown, withMore, wordsOf } from './log-lines.js';
import { can, currentRoute, pageHead, pluginName } from '../app.js';

/** How many lines are drawn, and how many more each time they're asked for. */
const DRAWN = 200;

/** Whether the user may read it: who may run the Doctor's fixes. */
export const mayReadLog = () => isDemo() || can('run_fixes');

/** Stops following the log for the page open before, or left. */
let leave = () => {};
window.addEventListener('hashchange', () => { if (currentRoute() !== 'log') leave(); });

const when = (at) => {
  const d = new Date(at);
  const time = d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}, ${time}`;
};

/** One entry's row: focusable, so the arrows and a pad move along them. */
function row(e) {
  const { text, more } = wordsOf(e);
  const level = levelName(e);
  return el('li', { class: `log-line ${e.level}`, tabindex: '0' }, [
    el('time', { class: 'log-at', datetime: e.at, title: new Date(e.at).toLocaleString() }, when(e.at)),
    el('span', { class: 'log-level' }, level),
    el('span', { class: 'log-of' }, e.plugin ? pluginName(e.plugin) : 'Server'),
    el('span', { class: 'log-said' }, [text, more ? el('span', { class: 'log-more' }, more) : null]),
  ]);
}

/** Makes `list`'s children `nodes`, those already there left where they are:
 *  the focused one stays so, and what's being read isn't moved. */
function arrange(list, nodes) {
  const wanted = new Set(nodes);
  for (const n of [...list.children]) if (!wanted.has(n)) n.remove();
  nodes.forEach((n, i) => { if (list.children[i] !== n) list.insertBefore(n, list.children[i] || null); });
}

export function renderLog() {
  leave();
  if (!mayReadLog()) {
    return el('div', {}, [pageHead('Log', 'What the server does'),
      el('div', { class: 'page-body' }, el('div', { class: 'empty-state' }, "Your group may not read the server's log: an administrator's may."))]);
  }
  let entries = [];
  let held = null; // what came while paused
  let most = DRAWN;
  let rows = new Map();
  const by = { show: SHOWS[0][0], plugin: '', text: '' };
  const visible = () => entries.filter((e) => shown(e, by, pluginName));

  const pause = el('button', { class: 'btn', type: 'button', 'aria-pressed': 'false', onclick: () => hold(held === null) }, 'Pause');
  const copy = el('button', { class: 'btn', type: 'button', onclick: async () => {
    const lines = visible();
    try {
      await copyText(lines.map((e) => lineOf(e, pluginName)).join('\n'));
      toast(`Copied ${lines.length} ${lines.length === 1 ? 'line' : 'lines'}`);
    } catch (e) { toast("Couldn't copy the log: " + (e.message || e), true); }
  } }, 'Copy');
  const again = (change) => { change(); most = DRAWN; draw(); };
  const show = el('select', { class: 'field-input', 'aria-label': 'Show', onchange: () => again(() => { by.show = show.value; }) },
    SHOWS.map(([value, label]) => el('option', { value }, label)));
  const plugin = el('select', { class: 'field-input', 'aria-label': 'Plugin', onchange: () => again(() => { by.plugin = plugin.value; }) });
  const text = el('input', { class: 'field-input', type: 'search', placeholder: 'Find in the log…', 'aria-label': 'Find in the log',
    oninput: () => again(() => { by.text = text.value.trim(); }) });
  const status = el('p', { class: 'muted text-sm', role: 'status' }, 'Opening the log…');
  const trouble = el('div', {});
  const list = el('ol', { class: 'log', 'aria-label': 'Log' });
  const under = el('div', {});

  function hold(on) {
    if (on) held = [];
    else { entries = withMore(entries, held); held = null; }
    pause.setAttribute('aria-pressed', String(on));
    draw();
    say();
  }
  let began = null;
  let broken = false;
  const say = () => {
    pause.textContent = held === null ? 'Pause' : `Resume${held.length ? ` (${held.length} new)` : ''}`;
    if (broken) status.textContent = 'The server stopped answering: trying again…';
    else if (began) status.textContent = `${held === null ? 'As it happens' : 'Paused'}, since ${when(began)}`;
  };
  /** The plugins with something in the log, to choose among. */
  const choices = () => {
    const ids = [...new Set(entries.map((e) => e.plugin).filter(Boolean))].sort((a, b) => pluginName(a).localeCompare(pluginName(b)));
    if (by.plugin && by.plugin !== SERVER && !ids.includes(by.plugin)) ids.push(by.plugin);
    const offered = [['', 'Every plugin, and the server'], [SERVER, 'The server itself'], ...ids.map((id) => [id, pluginName(id)])];
    if (plugin.options.length === offered.length && offered.every(([v], i) => plugin.options[i].value === v)) return;
    plugin.replaceChildren(...offered.map(([value, label]) => el('option', { value }, label)));
    plugin.value = by.plugin;
  };
  function draw() {
    choices();
    const found = visible();
    const drawn = found.slice(0, most);
    rows = new Map(drawn.map((e) => [e.id, rows.get(e.id) || row(e)]));
    arrange(list, [...rows.values()]);
    const older = found.length - drawn.length;
    under.replaceChildren(...[
      found.length ? null : el('div', { class: 'empty-state' }, entries.length ? 'Nothing in the log like that.' : 'Nothing logged yet.'),
      older ? el('button', { class: 'btn', type: 'button', onclick: () => { most += DRAWN; draw(); } }, `Show older (${older})`) : null,
    ].filter(Boolean));
  }

  function follow() {
    trouble.replaceChildren();
    leave = followLog({
      onEntries: (batch) => {
        broken = false;
        began = batch.began;
        if (batch.whole) {
          // Another run's numbers begin again: nothing of the one before stays.
          rows = new Map();
          entries = [];
          if (held) held = [];
        }
        // Paused, the first of it is still shown.
        if (held && !batch.whole) held = held.concat(batch.entries);
        else { entries = withMore(entries, batch.entries); draw(); }
        say();
      },
      onBreak: () => { broken = true; say(); },
      onEnd: (e) => {
        status.textContent = '';
        trouble.replaceChildren(failed("Couldn't follow the log", e, () => { leave(); status.textContent = 'Opening the log…'; follow(); }));
      },
    });
  }
  follow();
  return el('div', {}, [
    pageHead('Log', 'What the server did, newest first', el('div', { class: 'log-does' }, [pause, copy])),
    el('div', { class: 'page-body' }, [
      el('div', { class: 'log-by' }, [show, plugin, text]),
      status, trouble, list, under,
      el('p', { class: 'muted text-sm' }, "Kept in the server's memory: a restart begins it again, and the oldest make room for the new. A plugin's warnings and errors come here as it checks in; the rest of what it logs is in its own container's log."),
    ]),
  ]);
}
