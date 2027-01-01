// Where the scenario's files are, as the browser's container has them.
import { librariesIn } from '../scenario/jellyfin.mjs';

/** The media's folder, its libraries and downloads in it. */
export const MEDIA = '/media';
export const LIBRARY = `${MEDIA}/library`;
export const DOWNLOADS = `${MEDIA}/downloads`;
/** The media server's libraries: each manager's folder. */
export const LIBRARIES = librariesIn(LIBRARY, { films: 'movies', series: 'tv' });
/** What the source offers, a folder a type, and what it was asked for. */
export const OFFERED = '/source/media';
export const SERVED = '/source/served.log';

/** The scenario's results, and what each step leaves the next. */
export const RESULTS = '../results/films-and-tv';
