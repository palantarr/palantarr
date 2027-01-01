// adb's server as Playwright reaches it: a port here, passed on. The way out
// of a container (Docker Desktop's) now and then refuses a connection, drops
// it, or leaves it open with nothing said, and Playwright waits on that one
// for good. So each is dialled again, its first request (which device, or
// which there are) repeated, until adb answers it.
import net from 'node:net';

/** How long adb has to answer a first request, which takes it milliseconds. */
const SILENT_MS = 1000;
const AGAIN_MS = 200;
const TRIES = 10;

export class Adb {
  /** To adb's server at `host`, `port`. */
  constructor(host, port) {
    this.to = { host, port };
    this.sockets = new Set();
  }

  /** Opens it: the port here. */
  async open() {
    this.listening = net.createServer((from) => {
      this.sockets.add(from);
      from.on('close', () => this.sockets.delete(from));
      from.on('error', () => from.destroy());
      this.pass(from);
    });
    await new Promise((resolve, reject) => {
      this.listening.once('error', reject);
      this.listening.listen(0, '127.0.0.1', resolve);
    });
    return this.listening.address().port;
  }

  pass(from) {
    /** What was asked, until it's answered. */
    const asked = [];
    let on;
    const ask = (part) => { asked.push(part); if (!on.connecting) on.write(part); };
    const dial = (tries) => {
      if (from.destroyed) return;
      on = net.connect(this.to);
      const silent = setTimeout(() => on.destroy(), SILENT_MS);
      let answered = false;
      on.on('connect', () => { for (const part of asked) on.write(part); });
      on.once('data', (part) => {
        answered = true;
        clearTimeout(silent);
        from.off('data', ask);
        from.write(part);
        from.pipe(on).pipe(from);
      });
      on.on('error', () => on.destroy());
      on.on('close', () => {
        clearTimeout(silent);
        if (answered || tries <= 1) from.end();
        else setTimeout(dial, AGAIN_MS, tries - 1);
      });
    };
    from.on('close', () => on.destroy());
    dial(TRIES);
    from.on('data', ask);
  }

  async close() {
    const closed = new Promise((resolve) => { this.listening.close(resolve); });
    for (const socket of this.sockets) socket.destroy();
    await closed;
  }
}
