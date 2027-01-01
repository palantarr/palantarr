// A user's settings, read whole and changed a piece at a time.

/** `settings` with `patch` applied, as the server applies it: each key sent
 *  replaces that key's value whole, and a null removes it. A new object. */
export function mergeSettings(settings, patch) {
  const merged = { ...(settings || {}) };
  for (const [k, v] of Object.entries(patch || {})) {
    if (v == null) delete merged[k];
    else merged[k] = v;
  }
  return merged;
}

/** The patch that takes `before` to `after`: the keys whose values changed,
 *  and null for those removed. */
export function settingsPatch(before, after) {
  const patch = {};
  for (const k of Object.keys(before)) if (after[k] === undefined) patch[k] = null;
  for (const [k, v] of Object.entries(after)) {
    if (v !== undefined && JSON.stringify(v) !== JSON.stringify(before[k])) patch[k] = v;
  }
  return patch;
}

/** `{ get, update }` over `load` and `patch`. The settings are read once and
 *  kept (a read that fails is tried again next time); each `get` answers its
 *  own copy. `update(change)` lets `change` edit them in place and sends
 *  only what it changed to `patch`, so keys changed elsewhere meanwhile (a
 *  second tab, another device) are kept; updates run one after another, so
 *  changes made at once are all kept. It answers the settings `patch`
 *  answers, which are kept from then on. `forget()` drops what was read, for
 *  settings changed elsewhere (an import): they're read again next time. */
export function settingsStore({ load, patch }) {
  let last = Promise.resolve();
  let kept = null;
  const read = () => {
    if (!kept) {
      const reading = Promise.resolve().then(load).then((s) => s || {});
      reading.catch(() => { if (kept === reading) kept = null; }); // told: by who awaits `reading`
      kept = reading;
    }
    return kept;
  };
  const get = async () => structuredClone(await read());
  const update = (change) => {
    const run = last.then(async () => {
      const before = await get();
      const s = structuredClone(before);
      await change(s);
      const changed = settingsPatch(before, s);
      if (!Object.keys(changed).length) return s;
      const saved = (await patch(changed)) || mergeSettings(before, changed);
      kept = Promise.resolve(structuredClone(saved));
      return saved;
    });
    last = run.catch(() => {}); // told: by who awaits `run`; the next runs after it all the same
    return run;
  };
  const forget = () => {
    kept = null;
    last = last.then(() => { kept = null; });
  };
  return { get, update, forget };
}
