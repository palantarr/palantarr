// Where the scenario's files are, as the browser's container has them.
import { librariesIn } from '../scenario/jellyfin.mjs';

/** The media's folder: each manager's library, and the download client's
 *  downloads. */
export const MEDIA = '/media';
export const LIBRARY = `${MEDIA}/library`;
export const DOWNLOADS = `${MEDIA}/downloads`;
/** The media server's libraries: each manager's folder. */
export const LIBRARIES = librariesIn(LIBRARY, { films: 'movies', series: 'tv' });
/** The files the indexer's torrents are of. */
export const OFFERED = '/source/media';
/** Each program's own folder, by its name. */
export const PROGRAMS = '/programs';

/** The scenario's results, and what each step leaves the next. */
export const RESULTS = '../results/own-managers';
