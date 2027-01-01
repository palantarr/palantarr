// What plays, as the system shows it: the lock screen, a headset's keys, the
// media keys (the web's Media Session, which the Android app adds).

const BACK = -15;
const ON = 30;

/** Shows `media` as `about` (`{title, artist, artwork}`) and has the
 *  system's keys work it, by `acts`: `seek(seconds)`, and `previous` and
 *  `next` where there's a track there. Answers how to be done with it: `over(true)`
 *  when another track comes next, for the system to go on showing it. */
export function present(media, about, acts, session = navigator.mediaSession, Metadata = globalThis.MediaMetadata) {
  if (!session || !Metadata) return () => {};
  session.metadata = new Metadata({
    title: about.title || '', artist: about.artist || '', artwork: about.artwork ? [{ src: about.artwork }] : [],
  });
  const keys = {
    play: () => media.play(),
    pause: () => media.pause(),
    seekbackward: () => acts.seek(BACK),
    seekforward: () => acts.seek(ON),
    seekto: (to) => { media.currentTime = to.seekTime; },
    previoustrack: acts.previous || null,
    nexttrack: acts.next || null,
  };
  const on = (action, f) => {
    // One this browser doesn't know: it has no such key.
    try { session.setActionHandler(action, f); } catch { /* told: the rest still work */ }
  };
  for (const [action, f] of Object.entries(keys)) on(action, f);

  const tell = () => {
    session.playbackState = media.paused ? 'paused' : 'playing';
    const { duration, currentTime: position, playbackRate } = media;
    if (Number.isFinite(duration) && duration > 0) session.setPositionState({ duration, position: Math.min(position, duration), playbackRate });
  };
  const events = ['play', 'pause', 'seeked', 'ratechange', 'loadedmetadata'];
  for (const e of events) media.addEventListener(e, tell);
  return (goesOn = false) => {
    for (const e of events) media.removeEventListener(e, tell);
    if (goesOn) return;
    for (const action of Object.keys(keys)) on(action, null);
    session.metadata = null;
    session.playbackState = 'none';
  };
}
