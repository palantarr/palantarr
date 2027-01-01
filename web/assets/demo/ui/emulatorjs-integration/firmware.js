// A console's own firmware, the user's: read from their System folder, through the plugin's app, for the core.

/** `files` (names) of `system`'s, as EmulatorJS takes a core's files: each
 *  by where the core looks for it, its bytes. EmulatorJS fetches one by
 *  address too, but writes that empty. `onProgress(name, got, size)`. */
export async function readFirmware(host, base64ToBytes, system, files, onProgress = () => {}) {
  const all = {};
  for (const name of files) {
    let bytes = null;
    let got = 0;
    do {
      const { data, size } = await host.call('GET', `firmware/${system}/${name}`, { query: { from: got } });
      bytes ||= new Uint8Array(size);
      const part = base64ToBytes(data);
      if (size !== bytes.length || (!part.length && got < size)) throw new Error(`${name} changed while it was read`);
      bytes.set(part, got);
      got += part.length;
      onProgress(name, got, size);
    } while (got < bytes.length);
    all[`/${name}`] = bytes;
  }
  return all;
}
