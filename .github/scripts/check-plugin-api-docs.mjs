// Every route on the server's plugin port is in the plugin API's doc: each
// `.route(...)` in `plugin_router` (crates/server/src/api.rs), by its path
// after /api/v1 (the doc may shorten a row's later paths to that).
// Run from the repository root (CI does).
import { readFileSync } from 'node:fs';

const code = readFileSync('crates/server/src/api.rs', 'utf8').replace(/\r/g, '');
const start = code.indexOf('pub fn plugin_router(');
const body = code.slice(start, code.indexOf('\n}\n', start));
const doc = readFileSync('docs/developing/plugins/plugin-api-and-policies.md', 'utf8');

const missing = [...body.matchAll(/\.route\(\s*"([^"]+)"/g)]
  .map(([, path]) => path)
  .filter((path) => path !== '/healthz' && !path.startsWith('/api/v1/store/'))
  .filter((path) => !doc.includes(path.replace('/api/v1', '')));
for (const path of missing) console.error(`${path} is on the plugin port but not in plugin-api-and-policies.md`);
if (missing.length) process.exit(1);
console.log('ok   every plugin-port route is documented');
