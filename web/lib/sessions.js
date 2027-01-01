// Session viewers (`ViewerOpen::Session`) in the shell: what the player
// (lib/session-player.js), in its sandboxed frame, may ask. It has no login,
// so the shell starts, keeps alive and ends its session, and gives it only
// the address of the stream.

import { api, apiOrigin, isDemo } from './api.js';

/** What the player may call, beside the host API. */
export const SESSION_CALLS = ['startSession', 'keepSession', 'endSession'];

/** The player's element, and the file it's in. */
export const PLAYER = { module: 'session-player.js', element: 'palantarr-session-player' };

/** The app's address by WebSocket: all a session's frame may reach. */
export function streamOrigin() {
  return apiOrigin().replace(/^http/, 'ws');
}

/** Where the demo's recordings of sessions are, for the player to show in a
 *  session's place; null with a server, which has sessions. */
export const recordingOrigin = () => (isDemo() ? apiOrigin() : null);

/** `host`, for `viewer` opening `item` (`{ plugin, media_type, item_id }`):
 *  with a session of its own, one at a time, ended too as the page is
 *  left. */
export function sessionHost(host, viewer, item, page = window) {
  let running = null;
  const leave = () => {
    api.endSession(viewer.plugin, viewer.id, running, { leaving: true }).catch((e) => console.error('The session could not be ended:', e));
  };
  return {
    ...host,
    startSession: async (size, place) => {
      const got = await api.startSession(viewer.plugin, viewer.id, item, size, place);
      if (got.state !== 'started') return got;
      running = got.id;
      page.addEventListener('pagehide', leave);
      return { ...got, url: new URL(got.url, streamOrigin()).href };
    },
    keepSession: (id) => api.keepSession(viewer.plugin, viewer.id, id),
    endSession: async (id) => {
      if (id === running) page.removeEventListener('pagehide', leave);
      await api.endSession(viewer.plugin, viewer.id, id);
    },
  };
}
