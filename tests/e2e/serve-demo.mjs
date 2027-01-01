// The static demo (`app.html?demo=1`) as GitHub Pages serves it, for the
// screenshots and the demo's specs: `web/` under BASE_PATH (default `/`),
// byte ranges answered, any site's page let read (but asked nothing first:
// a preflight is refused). `/assets/docs/*` is `docs/`, so the in-app
// Documentation viewer works straight from the working tree.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const webRoot = path.join(root, 'web');
const docsRoot = path.join(root, 'docs');
const registryShotsRoot = path.join(root, 'registry', 'screenshots');
const port = Number(process.env.PORT || 18080);
const base = process.env.BASE_PATH || '/';

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.webp': 'image/webp',
  '.md': 'text/markdown; charset=utf-8',
  '.mp3': 'audio/mpeg',
  '.webm': 'video/webm',
  '.epub': 'application/epub+zip',
};

function resolveFile(urlPath) {
  const asked = decodeURIComponent(urlPath.split('?')[0]);
  if (!asked.startsWith(base)) return null;
  const clean = `/${asked.slice(base.length)}`;
  if (clean.startsWith('/assets/docs/')) {
    const rel = clean.slice('/assets/docs/'.length);
    const full = path.resolve(docsRoot, rel);
    return full.startsWith(docsRoot) ? full : null;
  }
  if (clean.startsWith('/assets/registry/screenshots/')) {
    const rel = clean.slice('/assets/registry/screenshots/'.length);
    const full = path.resolve(registryShotsRoot, rel);
    return full.startsWith(registryShotsRoot) ? full : null;
  }
  const rel = clean === '/' ? 'index.html' : clean.replace(/^\/+/, '');
  const full = path.resolve(webRoot, rel);
  return full.startsWith(webRoot) ? full : null;
}

/** The bytes of `size` a Range header asks for, `[first, last]`; null, all. */
function rangeOf(header, size) {
  const [, from, to] = /^bytes=(\d*)-(\d*)$/.exec(header || '') || [];
  if (!from && !to) return null;
  if (!from) return [Math.max(0, size - Number(to)), size - 1];
  return [Number(from), Math.min(to ? Number(to) : size - 1, size - 1)];
}

const server = http.createServer((req, res) => {
  const plain = { 'Content-Type': 'text/plain; charset=utf-8' };
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, plain).end('Method not allowed');
    return;
  }
  const file = resolveFile(req.url || '/');
  if (!file || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
    res.writeHead(404, plain).end('Not found');
    return;
  }
  const { size } = fs.statSync(file);
  const range = rangeOf(req.headers.range, size);
  const [first, last] = range || [0, size - 1];
  res.writeHead(range ? 206 : 200, {
    'Content-Type': TYPES[path.extname(file).toLowerCase()] || 'application/octet-stream',
    'Content-Length': last - first + 1,
    'Accept-Ranges': 'bytes',
    'Access-Control-Allow-Origin': '*',
    'Cache-Control': 'no-cache',
    ...(range ? { 'Content-Range': `bytes ${first}-${last}/${size}` } : {}),
  });
  if (req.method === 'HEAD' || !size) res.end();
  else fs.createReadStream(file, { start: first, end: last }).pipe(res);
});

server.listen(port, '127.0.0.1', () => {
  console.log(`palantarr demo server listening on http://127.0.0.1:${port}${base}app.html?demo=1`);
});
