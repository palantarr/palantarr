// The Windows app, started and closed for the journeys, which run in a
// container and can't: run on the machine itself by run.sh, with the app's
// executable. One app at a time, its data and its WebView's in a folder of
// their own, gone at the end: never those of an app installed here. Listens
// on loopback, and answers only who has E2E_WINDOWS_TOKEN.
import { execFile, spawn } from 'node:child_process';
import { createWriteStream } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import http from 'node:http';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';

const [exe] = process.argv.slice(2);
const TOKEN = process.env.E2E_WINDOWS_TOKEN;
if (!exe || !TOKEN) throw new Error('windows-host.mjs <the app>, with E2E_WINDOWS_TOKEN');
/** How long a window that was asked to close has to be gone. */
const CLOSES_MS = 15_000;

const run = promisify(execFile);
const home = await mkdtemp(path.join(tmpdir(), 'palantarr-window-'));
const LOG = path.join(home, 'app.log');
let app = null;
let ended = null;

const freePort = () => new Promise((resolve, reject) => {
  const held = net.createServer().once('error', reject);
  held.listen(0, '127.0.0.1', () => { const { port } = held.address(); held.close(() => resolve(port)); });
});

/** Ends it and what it started, asked by nobody. */
async function kill() {
  if (!app) return;
  await run('taskkill', ['/PID', String(app.pid), '/T', '/F']).catch(() => {});
  await ended;
}

const did = {
  /** As just installed: no data, and nothing logged. */
  async reset() {
    await kill();
    // The WebView's own processes let go of its files a moment after it.
    await rm(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    await mkdir(home, { recursive: true });
  },
  /** Starts it: the port its WebView is driven by. */
  async start() {
    if (app) throw new Error('it is running');
    const port = await freePort();
    // What of this machine's own palantarr settings it would take isn't passed on.
    const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(PALANTARR|E2E|WEBVIEW2)_/i.test(name)));
    const log = createWriteStream(LOG, { flags: 'a' });
    app = spawn(exe, [], {
      env: {
        ...env,
        PALANTARR_DATA_DIR: path.join(home, 'data'),
        WEBVIEW2_USER_DATA_FOLDER: path.join(home, 'webview'),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
        // Nothing fetched: what's tested is the app.
        PALANTARR_DEFAULT_PLUGINS: '',
        RUST_LOG: 'info',
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    app.stdout.pipe(log, { end: false });
    app.stderr.pipe(log, { end: false });
    ended = new Promise((resolve) => {
      app.once('error', (e) => { log.end(`it didn't start: ${e.message}\n`); app = null; resolve(); });
      app.once('exit', (code) => { log.end(`it ended: ${code}\n`); app = null; resolve(); });
    });
    return { port };
  },
  /** Its window as the machine has it. */
  async window() {
    if (!app) return { running: false };
    const said = await run('powershell', ['-NoProfile', '-Command', `$p = Get-Process -Id ${app.pid}; @{ title = $p.MainWindowTitle; responding = $p.Responding } | ConvertTo-Json -Compress`]);
    return { running: true, ...JSON.parse(said.stdout) };
  },
  /** Closes its window, as its user would, and waits until it's gone. */
  async close() {
    if (!app) throw new Error('it had ended by itself');
    await run('taskkill', ['/PID', String(app.pid)]);
    let late;
    const gone = await Promise.race([ended.then(() => true), new Promise((resolve) => { late = setTimeout(resolve, CLOSES_MS, false); })]);
    clearTimeout(late);
    if (gone) return;
    await kill();
    throw new Error(`still running ${CLOSES_MS / 1000} s after its window was closed`);
  },
  async log() {
    return { log: await readFile(LOG, 'utf8').catch(() => '') };
  },
};

const server = http.createServer(async (req, res) => {
  const say = (status, said) => res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(said));
  const asked = req.url.slice(1);
  if (req.method !== 'POST' || req.headers.authorization !== `Bearer ${TOKEN}` || !Object.hasOwn(did, asked)) return say(404, { error: 'no such thing' });
  try {
    return say(200, (await did[asked]()) ?? {});
  } catch (e) {
    return say(500, { error: e.message });
  }
});
server.listen(0, '127.0.0.1', () => console.log(server.address().port));

// run.sh closes this end as it ends, however it does.
process.stdin.resume().once('end', async () => {
  await kill();
  await rm(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  process.exit();
});
