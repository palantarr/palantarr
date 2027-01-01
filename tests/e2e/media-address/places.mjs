// Where each side of the scenario is, as the browser's container has it.
import { readFileSync } from 'node:fs';

/** The app's address, the media address, and a device's own page. */
export const SERVER = 'http://server.test:8080';
export const MEDIA = 'https://media.test:8443';
export const DEVICE = 'http://device.localhost:8080';

export const RESULTS = '../results/media-address';
/** The film, as its plugin lists it, and its file. */
export const FILM = 'Sintel Trailer';
export const FILE = '/media/library/videos/Sintel Trailer/Sintel Trailer.mp4';

/** What a browser is started with to trust the media address's certificate
 *  and no other, as a device with its authority installed does. */
export const trusting = () => [`--ignore-certificate-errors-spki-list=${readFileSync(new URL(`${RESULTS}/cert/spki`, import.meta.url), 'utf8').trim()}`];
/** `*.localhost` is the browser's own loopback, whatever the network says. */
export const RESOLVES = `--host-resolver-rules=MAP ${new URL(DEVICE).hostname} device`;
