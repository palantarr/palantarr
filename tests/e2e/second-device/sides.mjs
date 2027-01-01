// The two sides of the scenario: where each one's page and folders are.
export { files, folder, save, sha256 } from '../scenario/files.mjs';

/** The server's page, by its name on the home network, and the device's. */
export const SERVER = 'http://server.test:8080';
export const DEVICE = 'http://device.localhost:8080';

/** The scenario's results, and what each step leaves the next. */
export const RESULTS = '../results/second-device';

/** The server's games, where its library is unless set, as it and the
 *  browser's container have them. */
export const LIBRARY = { there: '/media/library/games', here: '/server/media/library/games' };
/** The device's folders, the same. */
export const GAMES = { there: '/home/player/Games', here: '/device/Games' };
export const SAVES = { there: '/home/player/Saves', here: '/device/Saves' };
