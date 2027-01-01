// The one ZIP reader palantarr's browser UIs share: dependency-free, inflating
// with the native DecompressionStream('deflate-raw'). An ES module as written;
// a classic script (a worker's) with its `export`s dropped (src/lib.rs), so
// nothing here may import, and each export starts its line.

const EOCD_SIG = 0x06054b50;
const CD_SIG = 0x02014b50;
const LOCAL_SIG = 0x04034b50;
/** The most an EOCD record and its comment take at an archive's end. */
const ZIP_TAIL_BYTES = 65557;
const zipNameDecoder = new TextDecoder('utf-8');

/** The End of Central Directory record, from the last bytes of an archive. */
function parseEocd(buf) {
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  for (let i = buf.byteLength - 22; i >= Math.max(0, buf.byteLength - ZIP_TAIL_BYTES); i--) {
    if (view.getUint32(i, true) === EOCD_SIG) {
      return {
        totalEntries: view.getUint16(i + 10, true),
        cdSize: view.getUint32(i + 12, true),
        cdOffset: view.getUint32(i + 16, true),
      };
    }
  }
  throw new Error('not a ZIP archive: no End of Central Directory');
}

/** The entries of Central Directory `buf`. */
function parseCentralDirectory(buf) {
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const entries = [];
  let pos = 0;
  while (pos + 46 <= buf.byteLength && view.getUint32(pos, true) === CD_SIG) {
    const method = view.getUint16(pos + 10, true);
    const compSize = view.getUint32(pos + 20, true);
    const uncompSize = view.getUint32(pos + 24, true);
    const nameLen = view.getUint16(pos + 28, true);
    const extraLen = view.getUint16(pos + 30, true);
    const commentLen = view.getUint16(pos + 32, true);
    const localOffset = view.getUint32(pos + 42, true);
    const name = zipNameDecoder.decode(buf.subarray(pos + 46, pos + 46 + nameLen));
    entries.push({ name, method, compSize, uncompSize, localOffset });
    pos += 46 + nameLen + extraLen + commentLen;
  }
  return entries;
}

/** The entries the EOCD says there are, or an error when the directory holds fewer. */
function readCentralDirectory(eocd, cd) {
  const entries = parseCentralDirectory(cd);
  if (entries.length !== eocd.totalEntries) {
    throw new Error(`bad ZIP central directory: ${entries.length} of ${eocd.totalEntries} entries`);
  }
  return entries;
}

/** Where an entry's data starts, from the 30 bytes of its local header: the
 *  local name and extra field can differ from the central directory's. */
function localDataStart(header, name) {
  const view = new DataView(header.buffer, header.byteOffset, header.byteLength);
  if (header.byteLength < 30 || view.getUint32(0, true) !== LOCAL_SIG) {
    throw new Error(`Invalid ZIP local header for ${name}`);
  }
  return 30 + view.getUint16(26, true) + view.getUint16(28, true);
}

/** An entry's bytes from its stored `payload`: as they are, or inflated. */
async function inflateEntry(payload, entry) {
  if (entry.method === 0) return payload;
  if (entry.method === 8) {
    const stream = new Blob([payload]).stream().pipeThrough(new DecompressionStream('deflate-raw'));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }
  throw new Error(`Unsupported ZIP compression method ${entry.method} for ${entry.name}`);
}

/** A ZIP archive held whole in `bytes`: `{ entries, readEntry(entry,
 *  onProgress), totalSize }`. A stored entry is a view into `bytes`. */
function openZip(bytes) {
  const eocd = parseEocd(bytes);
  const entries = readCentralDirectory(eocd, bytes.subarray(eocd.cdOffset, eocd.cdOffset + eocd.cdSize));
  const readEntry = async (entry, progress = () => {}) => {
    const start = entry.localOffset + localDataStart(bytes.subarray(entry.localOffset, entry.localOffset + 30), entry.name);
    progress(entry.compSize, entry.compSize);
    return inflateEntry(bytes.subarray(start, start + entry.compSize), entry);
  };
  return { entries, readEntry, totalSize: bytes.byteLength };
}

/** Opens a remote ZIP archive over HTTP Range requests, fetching only the
 *  End of Central Directory and the Central Directory: `{ entries,
 *  readEntry(entry, onProgress), totalSize }`. `readWithProgress` is the
 *  host's; `onProgress({ step, loaded, total })` hears the opening only, and
 *  each readEntry its own download. An upstream without Range support is
 *  downloaded whole, once. */
async function openRemoteZip(url, { onProgress = () => {}, readWithProgress }) {
  const emit = (step) => (loaded, total) => onProgress({ step, loaded, total });
  const fetchRange = async (start, end, progress) => {
    const r = await fetch(url, { headers: { Range: `bytes=${start}-${end}` } });
    if (r.status !== 206) throw new Error(`Range bytes=${start}-${end} failed: HTTP ${r.status}`);
    return readWithProgress(r, progress);
  };
  const downloadWhole = async () => {
    onProgress({ step: 'Downloading archive…', loaded: 0, total: 0 });
    const full = await fetch(url);
    if (!full.ok) {
      let detail = `HTTP ${full.status}`;
      try {
        const body = await full.json();
        if (body && body.error) detail = `${detail}: ${body.error}`;
      } catch { /* the error body is not JSON: the status says it */ }
      throw new Error(`Could not download archive (${detail})`);
    }
    return readWithProgress(full, emit('Downloading archive…'));
  };

  // One suffix Range request gives the total size and the EOCD tail.
  onProgress({ step: 'Reading archive index…', loaded: 0, total: 0 });
  const tailResp = await fetch(url, { headers: { Range: `bytes=-${ZIP_TAIL_BYTES}` } });
  const range = /bytes\s+(\d+)-(\d+)\/(\d+)/i.exec(tailResp.headers.get('content-range') || '');
  if (tailResp.status !== 206 || !range) {
    // No Range support (e.g. a dynamic EPUB endpoint): the whole archive.
    return openZip(tailResp.status === 200
      ? await readWithProgress(tailResp, emit('Downloading archive…'))
      : await downloadWhole());
  }
  const tailStart = Number(range[1]);
  const tail = await readWithProgress(tailResp, emit('Reading archive index…'));

  const eocd = parseEocd(tail);
  const cdInTail = eocd.cdOffset >= tailStart && eocd.cdOffset + eocd.cdSize <= tailStart + tail.byteLength;
  const cd = cdInTail
    ? tail.subarray(eocd.cdOffset - tailStart, eocd.cdOffset - tailStart + eocd.cdSize)
    : await fetchRange(eocd.cdOffset, eocd.cdOffset + eocd.cdSize - 1, emit('Reading archive table of contents…'));
  const entries = readCentralDirectory(eocd, cd);

  const readEntry = async (entry, progress = () => {}) => {
    const header = await fetchRange(entry.localOffset, entry.localOffset + 29, () => {});
    const start = entry.localOffset + localDataStart(header, entry.name);
    const payload = entry.compSize
      ? await fetchRange(start, start + entry.compSize - 1, progress)
      : new Uint8Array(0);
    return inflateEntry(payload, entry);
  };
  return { entries, readEntry, totalSize: Number(range[3]) };
}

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
