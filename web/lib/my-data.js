// All that's the user's, taken away as a file and brought back, here or on
// another server (Your settings).

import { api, isDemo } from './api.js';
import { partsList } from './data-parts.js';
import { bytes, el, failed, viewerLoading } from './el.js';

/** What's sent of a file at once: a proxy may take no more than 1 MiB. */
const PART = 512 * 1024;

const some = (n, one, many = `${one}s`) => (n ? `${n} ${n === 1 ? one : many}` : null);

/** What the file has in it, in words. */
export function inIt(d) {
  const all = [
    some(d.settings, 'setting'), some(d.places, 'place you got to', 'places you got to'), some(d.tags, 'tag'),
    some(d.documents, 'thing plugins keep for you', 'things plugins keep for you'), some(d.files, 'file'),
  ].filter(Boolean);
  return all.length ? `${all.join(', ')}: about ${bytes(d.bytes)}.` : 'Nothing is kept for you here yet.';
}

/** What came of bringing one back, in words. */
export function cameOfIt(b) {
  return [
    b.added ? `${b.added} brought back.` : 'Nothing new was in it.',
    b.there ? `${b.there} here already, or changed or removed here since.` : null,
    b.both ? `${b.both} different here: both are kept.` : null,
  ].filter(Boolean).join(' ');
}

/** Sends `file` with `put(part, at, size)`, from where `sent.at` says, which
 *  it moves on: a failure goes on from there when it's sent again. */
export async function sendParts(file, sent, put, onBytes) {
  while (sent.at < file.size) {
    try {
      const { got } = await put(file.slice(sent.at, sent.at + PART), sent.at, file.size);
      sent.at = got;
    } catch (err) {
      // The server has another part of it, or none: begun again.
      if (err.status === 409) sent.at = 0;
      throw err;
    }
    onBytes(sent.at);
  }
}

/** The last of `lines`: what came of it; a failure throws. */
export function outcome(lines) {
  const last = lines.at(-1);
  if (last && last.line === 'brought') return last;
  throw new Error((last && last.error) || 'it stopped before the end');
}

const left = (l) => el('li', {}, `${[l.plugin, l.what].filter(Boolean).join(': ')} (${l.why})`);
const waits = (w) => el('li', {}, `${w.title}${w.things > 1 ? ` (${w.things} things)` : ''}: ${w.why}`);

function listed(summary, items, open = false) {
  return items.length ? el('details', { class: 'my-8', open }, [el('summary', {}, summary), el('ul', {}, items)]) : null;
}

/** Shows each line of what's being brought back as it comes. */
export const steps = (show) => (l) => { if (l.line === 'step') show(l.of > 1 ? `${l.step}: ${l.done} of ${l.of}` : l.step); };

/** What came of the `lines` of bringing something back, as nodes. */
export function broughtBack(lines) {
  const b = outcome(lines);
  return [el('p', {}, cameOfIt(b)), listed('What wasn\'t brought back', b.left_out.map(left), true)].filter(Boolean);
}

/** The card: what there is, Download my data, Bring it back, and what waits. */
export function myDataCard(card) {
  const [about, work, waiting] = [el('div', {}), el('div', { role: 'status' }), el('div', {})];
  const chosen = el('div', {});
  let parts = partsList([]);
  const take = el('button', { class: 'btn btn-primary', type: 'button', onclick: () => run(download) }, 'Download my data');
  const file = el('input', {
    type: 'file', accept: '.zip,application/zip', hidden: true, 'aria-label': 'The file of your data',
    onchange: (e) => {
      const [f] = e.target.files;
      e.target.value = '';
      const sent = { at: 0 };
      if (f) run((show) => bringBack(f, sent, show));
    },
  });
  const bring = el('button', { class: 'btn', type: 'button', hidden: true, onclick: () => file.click() }, 'Bring it back…');

  let known = { bytes: 0 };
  let busy = false;
  const load = () => {
    about.replaceChildren(el('p', { class: 'muted' }, 'Asking the plugins what they keep for you…'));
    return api.myData().then((d) => {
      known = d;
      bring.hidden = !d.may_bring;
      about.replaceChildren(...[
        el('p', { class: 'muted' }, inIt(d)),
        d.unasked.length ? el('div', { class: 'notice' }, [
          el('span', {}, `What these hold of you would be missing: ${d.unasked.map((f) => `${f.plugin} (${f.error})`).join(', ')}. `),
          el('button', { class: 'btn btn-xs', type: 'button', onclick: load }, 'Retry'),
        ]) : null,
        listed('What isn\'t in it', d.left_out.map(left)),
      ].filter(Boolean));
      parts = partsList(d.parts, parts.read());
      chosen.replaceChildren(...(d.parts.length ? [parts.node] : []));
      drawWaiting(d.waiting);
    }).catch((err) => about.replaceChildren(failed('Couldn\'t read what\'s kept for you', err, load)));
  };
  const drawWaiting = (all) => waiting.replaceChildren(...(all.length ? [
    listed(`Waiting for ${all.length === 1 ? 'a title' : `${all.length} titles`} to be here`, all.map(waits), true),
    el('button', { class: 'btn', type: 'button', onclick: () => run(lookAgain) }, 'Look again'),
  ] : []));

  // One thing at a time, its steps shown; a failure has its Retry.
  async function run(what) {
    if (busy) return;
    busy = true;
    const loading = viewerLoading('Starting…');
    work.replaceChildren(loading.node);
    take.disabled = bring.disabled = true;
    try {
      work.replaceChildren(...await what(loading.update));
    } catch (err) {
      work.replaceChildren(failed('It didn\'t finish', err, () => run(what)));
    } finally {
      busy = false;
      take.disabled = bring.disabled = false;
    }
  }
  const download = async (show) => {
    show('Gathering what\'s yours…');
    let got = 0;
    // About how large it is was said before: never full before it's done.
    await api.takeMyData(parts.read(), (n) => { got = n; show('Downloading…', n, Math.max(known.bytes, n + 1)); });
    return [el('p', {}, `Downloaded: ${bytes(got)}.`)];
  };
  const came = async (lines) => {
    const said = broughtBack(lines);
    await load();
    return said;
  };
  const bringBack = async (f, sent, show) => {
    const resent = sent.at === 0;
    show('Sending the file…', sent.at, f.size);
    await sendParts(f, sent, api.sendMyData, (n) => show('Sending the file…', n, f.size));
    show('Bringing it back…');
    const lines = await api.bringMyData(steps(show)).catch((err) => {
      // It was read already, its answer lost: sent again, once.
      if (err.status !== 404 || resent) throw err;
      sent.at = 0;
      return null;
    });
    return lines ? came(lines) : bringBack(f, sent, show);
  };
  const lookAgain = async (show) => came(await api.matchMyData(steps(show)));

  load();
  return card('Your data',
    el('p', { class: 'muted' }, 'All that\'s kept for you here, as one file: your settings, history, tags, requests and saves. It opens without palantarr, and can be brought back here or to another server.'),
    about, chosen,
    el('div', { class: 'flex gap-8 my-8' }, [take, bring, file]),
    isDemo() ? el('p', { class: 'muted text-sm' }, 'The demo has no server to keep anything on: this is what one would show.') : null,
    work, waiting);
}
