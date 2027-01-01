// How a track is played: its file as it is, or as its media server converts
// it (an HLS stream), for a browser that can't play the file.

const PLAYLIST = 'application/vnd.apple.mpegurl';

/** Whether `asset` is a stream's playlist, not a file. */
export const isPlaylist = (asset) => asset.content_type === PLAYLIST;

/** What comes with the media (a trailer, another copy), and is no part of it. */
const beside = (asset) => !!asset.kind && !asset.part_id;

/** The files of `assets` to play, the media itself first, then what comes
 *  with it: one kept converted, in place of its file, is there without it. */
export function tracks(assets) {
  const plays = assets.filter((a) => (a.converts
    ? isPlaylist(a) && !assets.some((f) => f.id === a.converts)
    : /^(video|audio)\//i.test(a.content_type || '')));
  return [...plays.filter((a) => !beside(a)), ...plays.filter(beside)];
}

/** How many of `playable` (`tracks`) are the media itself, which plays
 *  through and has its place kept: all of them when nothing else is. */
export const lengthOf = (playable) => playable.filter((a) => !beside(a)).length || playable.length;

/** The ways to play `file`, of an item's `assets`: it, and it converted
 *  (null when its server doesn't). */
export const ways = (assets, file) => ({ file, converted: assets.find((a) => a.converts === file.id && isPlaylist(a)) || null });

/** What to do when playing fails with a media error's `code`: `convert` (a
 *  file this browser can't play), `again` from where it was (the address
 *  has gone, as it does unused: once, `retried`), or `say` it. */
export function onFailure({ code, converted, canConvert, played, retried }) {
  if (played > 0 && code !== 3) return retried ? 'say' : 'again';
  return !converted && canConvert && (code === 3 || code === 4) ? 'convert' : 'say';
}

/** Plays `asset`, granted at `url`, in `media`: a playlist with hls.js
 *  (from `load`), or the browser itself where hls.js can't. `failed` is
 *  told as a media error is (`{code, message}`) when hls.js gives up.
 *  Answers how to let go of it. */
export async function attach(media, asset, url, load, failed) {
  if (!isPlaylist(asset)) {
    media.src = url;
    return () => {};
  }
  const at = `${url}/index.m3u8`;
  const { default: Hls } = await load();
  if (Hls.isSupported()) {
    // The module build has no worker of its own to start.
    const hls = new Hls({ enableWorker: false });
    hls.on(Hls.Events.ERROR, (_, e) => {
      if (e.fatal) failed({ code: e.type === 'networkError' ? 2 : 3, message: e.details });
    });
    hls.loadSource(at);
    hls.attachMedia(media);
    return () => hls.destroy();
  }
  if (!media.canPlayType(PLAYLIST)) throw new Error("this browser can't play a converted stream");
  media.src = at;
  return () => {};
}
