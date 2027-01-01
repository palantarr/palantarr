// Runs first in every frame of the app: the web's Media Session and
// picture-in-picture, which Android's WebView has neither of, handed to the
// app (`palantarrMedia`, MediaControls.kt). A page uses them as it does in
// any browser.
(() => {
  const app = window.palantarrMedia;
  if (!app) return;
  const send = (what) => app.postMessage(JSON.stringify(what));
  const heard = [];
  app.onmessage = (e) => {
    const said = JSON.parse(e.data);
    for (const hear of heard) hear(said);
  };

  if (!('mediaSession' in navigator)) {
    const actions = new Map();
    let metadata = null;
    let state = 'none';
    let at = null;
    let drawn = null;
    let art;
    let due = false;
    const tell = () => {
      due = false;
      send({
        session: {
          state: metadata ? state : 'none',
          title: metadata ? metadata.title : undefined,
          artist: metadata ? metadata.artist : undefined,
          art,
          duration: at ? at.duration : undefined,
          position: at ? at.position : undefined,
          rate: at ? at.playbackRate : undefined,
          actions: [...actions.keys()],
        },
      });
    };
    // Once for all that's set together.
    const changed = () => {
      if (due) return;
      due = true;
      queueMicrotask(tell);
    };
    /** The picture, small, as text: its address is only this page's. */
    const draw = async (src) => {
      const picture = await createImageBitmap(await (await fetch(src)).blob());
      const scale = Math.min(1, 512 / Math.max(picture.width, picture.height));
      const canvas = document.createElement('canvas');
      canvas.width = Math.round(picture.width * scale);
      canvas.height = Math.round(picture.height * scale);
      canvas.getContext('2d').drawImage(picture, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL('image/jpeg', 0.85).split(',')[1];
    };
    window.MediaMetadata = class MediaMetadata {
      constructor({ title = '', artist = '', album = '', artwork = [] } = {}) {
        Object.assign(this, { title, artist, album, artwork });
      }
    };
    const session = {
      get metadata() { return metadata; },
      set metadata(next) {
        metadata = next;
        const src = next && next.artwork[0] ? next.artwork[0].src : null;
        if (src !== drawn) {
          drawn = src;
          art = undefined;
          if (src) {
            draw(src).then((text) => {
              if (drawn !== src) return;
              art = text;
              changed();
            }, (e) => console.warn('No picture for the lock screen', e));
          }
        }
        changed();
      },
      get playbackState() { return state; },
      set playbackState(next) { state = next; changed(); },
      setActionHandler(action, f) {
        if (f) actions.set(action, f);
        else actions.delete(action);
        changed();
      },
      setPositionState(next) { at = next && next.duration ? { position: 0, playbackRate: 1, ...next } : null; changed(); },
    };
    Object.defineProperty(navigator, 'mediaSession', { value: session, configurable: true });
    heard.push(({ action, ...details }) => {
      const f = action && actions.get(action);
      if (f) f({ action, ...details });
    });
    window.addEventListener('pagehide', () => { metadata = null; tell(); });
  }

  if (!document.pictureInPictureEnabled) {
    // The app's own window is what pops out: the film fills it first.
    let out = null;
    const said = (type) => out.dispatchEvent(new Event(type));
    Object.defineProperty(document, 'pictureInPictureEnabled', { value: true, configurable: true });
    Object.defineProperty(document, 'pictureInPictureElement', { get: () => out, configurable: true });
    HTMLVideoElement.prototype.requestPictureInPicture = async function requestPictureInPicture() {
      await this.requestFullscreen();
      out = this;
      send({ popOut: { width: this.videoWidth, height: this.videoHeight } });
      said('enterpictureinpicture');
    };
    heard.push(({ poppedOut }) => {
      if (poppedOut !== false || !out) return;
      said('leavepictureinpicture');
      out = null;
      if (document.fullscreenElement) document.exitFullscreen();
    });
  }
})();
