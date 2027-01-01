// A core is fetched by the server, once an admin approved them, the first time a game needs it: asked for here, and waited for.

const EVERY_MS = 500;
const pause = () => new Promise((resolve) => { setTimeout(resolve, EVERY_MS); });

/** Has the file `rel` (`cores/…`) there to read; `onProgress(got, size)`, in
 *  bytes, as it's fetched. Rejects with why it can't be. */
export async function ready(host, rel, onProgress = () => {}, wait = pause) {
  const at = `core/${rel}`;
  let state = await host.call('GET', at);
  // One that failed before is tried again.
  if (!state.held) state = await host.call('POST', at);
  while (!state.held) {
    if (!state.fetching) throw new Error(state.failed || `the server stopped fetching ${rel}`);
    onProgress(state.got, state.size);
    await wait();
    state = await host.call('GET', at);
  }
}

/** Whether `event`, an error or a rejection on the page, is a core's end:
 *  Emscripten's abort, after which it runs no more. Told by its text, all
 *  that's said of one in a worker. */
export const aborted = ({ message, reason }) => /\bRuntimeError: Aborted\(/.test(message || String(reason));
