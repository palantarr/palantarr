// Where the scenario's files are, as the browser's container has them.

/** The media's folder, its libraries and downloads in it. */
export const MEDIA = '/media';
export const LIBRARY = `${MEDIA}/library`;
export const DOWNLOADS = `${MEDIA}/downloads`;
/** The library folder of each type. */
export const COMICS = `${LIBRARY}/comics`;
export const BOOKS = `${LIBRARY}/books`;
/** What the source offers, and what it was asked for. */
export const OFFERED = '/source/media/comics';
export const SERVED = '/source/served.log';

/** The server's page, by the address its login has, and the app's page on
 *  the device that keeps a copy of it. */
export const SERVER = 'http://localhost:8080';
export const DEVICE = 'http://device.localhost:8080';

/** The scenario's results, and what each step leaves the next. */
export const RESULTS = '../results/family-reading';
