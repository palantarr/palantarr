// A file of someone else's server, whose connection may go quiet without
// closing: given up on then, so that it's asked for again or said, not waited
// on for the minutes `fetch` would.

/** How long nothing may come before it's given up on. */
const QUIET_MS = 30_000;

/** What's at `url`: whether it's `ok`, its `status`, its
 *  `headers` and, if so, its `bytes`. */
export async function unstalled(url, init = {}, { quiet = QUIET_MS, fetch = globalThis.fetch } = {}) {
  const stop = new AbortController();
  let timer;
  const heard = () => {
    clearTimeout(timer);
    timer = setTimeout(() => stop.abort(new Error(`nothing came for ${quiet / 1000}s`)), quiet);
  };
  heard();
  try {
    const { ok, status, headers, body } = await fetch(url, { ...init, signal: stop.signal });
    if (!ok) {
      await body?.cancel();
      return { ok, status, headers };
    }
    const parts = [];
    for await (const part of body) {
      heard();
      parts.push(part);
    }
    return { ok, status, headers, bytes: Buffer.concat(parts) };
  } finally {
    clearTimeout(timer);
  }
}
