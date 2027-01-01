// CSP-safe pure-JS ZIP extractor worker for EmulatorJS (no eval / no Emscripten).
// Served as data/compression/extractzip.js after the shared zip.js as a
// classic script (src/lib.rs), whose `openZip` is in scope here.
// Speaks EmulatorJS's EJS_COMPRESSION worker protocol:
//   input:  ArrayBuffer | Uint8Array (ZIP bytes)
//   output: { t: 4, current, total }, { t: 2, file, data: Uint8Array }, { t: 1 }

/** Each file in ZIP `u8`, posted as it is unpacked; an error for anything
 *  that isn't a ZIP or uses a compression method other than store or deflate. */
async function extract(u8) {
  const archive = openZip(u8);
  const total = archive.entries.length;
  for (const [i, entry] of archive.entries.entries()) {
    if (entry.name.endsWith('/')) continue;
    const data = await archive.readEntry(entry);
    self.postMessage({ t: 4, current: i + 1, total });
    // A stored entry is a view into the archive: posted, it'd clone it whole.
    self.postMessage({ t: 2, file: entry.name, data: entry.method === 0 ? data.slice() : data });
  }
}

// EmulatorJS's protocol has no error message, and waits for done ({ t: 1 })
// forever: a failure is logged and done is still posted, so EmulatorJS
// reports the file it is missing instead of hanging.
self.onmessage = async (ev) => {
  const raw = ev.data;
  try {
    await extract(raw instanceof Uint8Array ? raw : new Uint8Array(raw));
  } catch (err) {
    console.error('[emulatorjs-integration] Could not unpack the archive:', (err && err.message) || err);
  }
  self.postMessage({ t: 1 });
};
