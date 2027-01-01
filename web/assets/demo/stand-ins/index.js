// The demo's plugins, stood in for: what each would answer its own screens
// after a visitor changed something, over the fixtures (web/lib/demo.js).
// `'<method> <path>': ({ …named parts, query, body }, { read, change }) => answer`.

import { routes as books } from './demo-books.js';
import { routes as games } from './demo-games.js';
import { routes as emulator } from './emulatorjs-integration.js';
import { routes as requests } from './palantarr-requests.js';

export const routes = { ...books, ...games, ...emulator, ...requests };
