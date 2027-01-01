// The app's dialogs and downloads, for a plugin's screen through the host
// API (lib/host.js): a framed screen's sandbox allows scripts only, so its
// own confirm(), prompt() and downloads do nothing. Drawn in the app's
// modal dialog (lib/modal.js), one at a time: a dialog asked while another
// is open answers that one as cancelled.

import { el } from './el.js';
import { openModal } from './modal.js';

/** How long a download's blob: URL outlives its click. */
const REVOKE_MS = 1500;

/** Asks `text` under `title`: with an input holding `value` when it's a
 *  string. Answers the input's text (or true) on OK; null (or false) on
 *  Cancel, Escape or a click outside, or when another is asked. */
function ask(title, text, value, yes = 'OK') {
  return new Promise((resolve) => {
    const input = typeof value === 'string'
      ? el('input', { class: 'field-input', type: 'text', value, 'aria-label': text, autofocus: '' })
      : null;
    let answer = input ? null : false;
    const ok = () => { answer = input ? input.value : true; close(); };
    if (input) input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); ok(); } });
    const box = el('div', { class: 'settings-modal w-460' }, [
      el('div', { class: 'settings-head' }, el('h2', { class: 'modal-title', text: title })),
      el('p', { class: 'm-0 pre-wrap', text }),
      input,
      el('div', { class: 'flex gap-8 justify-end' }, [
        el('button', { class: 'btn', type: 'button', text: 'Cancel', onclick: () => close() }),
        el('button', { class: 'btn btn-primary', type: 'button', text: yes, onclick: ok, ...(input ? {} : { autofocus: '' }) }),
      ]),
    ]);
    const close = openModal('host-dialog', box, () => resolve(answer));
  });
}

/** `text` asked under `title`, `yes` or Cancel: whether it was `yes`. */
export function confirmDialog(title, text, yes) {
  return ask(title, text, undefined, yes);
}

/** `text` asked under `title`, with an answer starting as `value`: the
 *  answer, or null when cancelled. */
export function promptDialog(title, text, value) {
  return ask(title, text, value);
}

/** `name`'s last part, without what a file system refuses or hides:
 *  `download` for nothing left. */
export function fileName(name) {
  const last = String(name ?? '').split(/[\\/]/).pop();
  const clean = last.replace(/[\u0000-\u001f\u007f<>:"|?*]/g, '_').replace(/^[.\s]+/, '').trim().slice(0, 120);
  return clean || 'download';
}

const TYPE = /^[\w.+-]+\/[\w.+-]+$/;

/** `data` (text or a Blob) saved as the file `name`, of `type` (a MIME
 *  type; the Blob's own, else `application/octet-stream`): true. */
export function saveFile(name, data, type) {
  downloadable(data);
  const kind = typeof type === 'string' && TYPE.test(type) ? type : (data instanceof Blob && data.type) || 'application/octet-stream';
  const href = URL.createObjectURL(new Blob([data], { type: kind }));
  const a = el('a', { href, download: fileName(name) });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(href), REVOKE_MS);
  return true;
}

/** `saveFile`, once the user says OK to it under `title`: whether it was
 *  saved. For a framed screen, whose code may ask with no click of the
 *  user's; the OK is the click a browser wants before a download. */
export async function askToSave(title, name, data, type) {
  downloadable(data);
  const size = data instanceof Blob ? data.size : new Blob([data]).size;
  if (!await confirmDialog(title, `Save ${fileName(name)} (${size.toLocaleString()} bytes)?`)) return false;
  return saveFile(name, data, type);
}

function downloadable(data) {
  if (typeof data !== 'string' && !(data instanceof Blob)) throw new Error('a download is text or a Blob');
}
