// Whether a plugin is on, in its details: one that's off says why, and an
// admin turns it on there, or, for one offering a service, in Settings.

import { el } from './el.js';
import { notSaved } from './failures.js';

/** The switch of `p` (a plugin as the server lists it): null for one that's
 *  on and has none of its own. `turn(on)` keeps it, or is null for someone
 *  who may not; `settings()` opens Settings, where its services' are. */
export function switchPanel(p, { turn, settings, toast }) {
  const own = typeof p.switch === 'boolean';
  if (!p.off && !(own && turn)) return null;
  const change = async () => {
    try {
      await turn(!p.switch);
      toast(`${p.name}: ${p.switch ? 'off' : 'on'}`);
    } catch (e) {
      console.error(`${p.name}: whether it's on wasn't saved`, e);
      toast(notSaved(e), true);
    }
  };
  const press = !turn ? null : own
    ? { text: p.switch ? 'Turn off' : 'Turn on', onclick: change }
    : { text: 'Open Settings', onclick: settings };
  return el('div', { class: 'plugin-setting' }, [
    el('div', { class: p.off ? 'notice' : 'muted text-xs', role: 'status' }, p.off || 'On: what it adds is in the app.'),
    press ? el('button', { type: 'button', class: 'btn btn-xs mt-8' + (own && p.off ? ' btn-primary' : ''), id: `switch-${p.id}`, onclick: press.onclick }, press.text) : null,
  ]);
}
