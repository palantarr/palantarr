// Before the stack is up: an open film put in the library's folder.
import { folder, save } from '../scenario/files.mjs';
import { published } from '../scenario/fixtures.mjs';
import { FILE } from './places.mjs';

await folder('/media');
await folder('/device');
await save(FILE, await published('sintel_trailer-480p.mp4'));
