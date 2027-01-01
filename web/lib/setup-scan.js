// Reading a QR code with the camera, in the page: the camera is asked for
// only here, its picture never leaves the page, and what's read is only
// text. The reader (vendor/jsqr) is loaded the first time it's needed.

/** How often a picture is looked at, in milliseconds. */
const EVERY = 150;
/** The widest a picture is looked at: a code held up to a phone needs no more. */
const WIDEST = 640;

/** Whether this device's page can ask for a camera at all. */
export const canScan = () => !!globalThis.navigator?.mediaDevices?.getUserMedia;

/** Why the camera can't be used, and what to do, from what it threw. */
export function cameraProblem(err) {
  switch (err && err.name) {
    case 'NotAllowedError':
      return "The camera isn't allowed. You can allow it for this app in the device's settings, or type the address instead.";
    case 'NotFoundError':
    case 'OverconstrainedError':
      return 'This device has no camera to scan with. Type the address instead.';
    case 'NotReadableError':
      return 'Another app is using the camera. Close it and try again, or type the address instead.';
    default:
      return `The camera didn't start (${(err && err.message) || err}). Type the address instead.`;
  }
}

async function reader() {
  // A classic script: it leaves itself on the window.
  await import('../vendor/jsqr/jsQR.js');
  return globalThis.jsQR;
}

/** Shows the camera in `video` and calls `found(text)` with each code read,
 *  until it says true or `stop` (what this answers) is called. Throws what
 *  the camera threw. */
export async function scan(video, found) {
  // The reader first: the camera is never on with nothing to read it.
  const jsQR = await reader();
  const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' }, audio: false });
  let timer = null;
  const stop = () => {
    clearTimeout(timer);
    timer = null;
    stream.getTracks().forEach((t) => t.stop());
  };
  video.srcObject = stream;
  await video.play();
  const canvas = document.createElement('canvas');
  const look = () => {
    // Left the page: the camera goes off with it.
    if (!video.isConnected) return stop();
    const scale = Math.min(1, WIDEST / (video.videoWidth || WIDEST));
    canvas.width = Math.round(video.videoWidth * scale);
    canvas.height = Math.round(video.videoHeight * scale);
    if (canvas.width && canvas.height) {
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const code = jsQR(data, canvas.width, canvas.height, { inversionAttempts: 'dontInvert' });
      if (code && code.data && found(code.data)) return stop();
    }
    timer = setTimeout(look, EVERY);
    return undefined;
  };
  look();
  return stop;
}
