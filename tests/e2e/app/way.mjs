// The way from the device to the server: a port here, passed on to the
// stack's. The journeys close it to take the server away, as stopping the
// server does (nothing answers, open connections cut), and open it again.
import net from 'node:net';

/** The port the device, the browser here and the specs all know the server
 *  by: the login overlay's Dex names itself by it. */
export const PORT = 8080;
/** The server, as typed into the app. */
export const SERVER = `localhost:${PORT}`;
export const ORIGIN = `http://${SERVER}`;

/** `[host, port]` of `at`. */
const parts = (at) => [at.slice(0, at.lastIndexOf(':')), Number(at.slice(at.lastIndexOf(':') + 1))];

export class Way {
  /** To the stack at `to` (`host:port`), listening on `host`. */
  constructor(to, host) {
    [this.to, this.port] = parts(to);
    this.host = host;
    this.sockets = new Set();
    this.listening = null;
    /** What's asked for that waits, and the answers held for it. */
    this.holds = null;
    this.held = [];
  }

  /** Holds the answer to a request with `text` in it, as a slow network
   *  would, until `release()`: `held` has one once it's asked. */
  hold(text) {
    this.holds = text;
  }

  release() {
    this.holds = null;
    for (const [on, from] of this.held.splice(0)) on.pipe(from);
  }

  async open() {
    if (this.listening) return;
    const listening = net.createServer((from) => {
      const on = net.connect(this.port, this.to);
      from.on('data', (part) => {
        if (!this.holds || !part.includes(this.holds)) return;
        on.unpipe(from);
        this.held.push([on, from]);
      });
      for (const [one, other] of [[from, on], [on, from]]) {
        this.sockets.add(one);
        one.pipe(other);
        // An end gone, the other goes too: what the client sees is the server's to say.
        one.on('error', () => other.destroy());
        one.on('close', () => { this.sockets.delete(one); other.destroy(); });
      }
    });
    await new Promise((resolve, reject) => {
      listening.once('error', reject);
      listening.listen(PORT, this.host, resolve);
    });
    this.listening = listening;
  }

  async close() {
    if (!this.listening) return;
    const closed = new Promise((resolve) => { this.listening.close(resolve); });
    this.listening = null;
    for (const socket of this.sockets) socket.destroy();
    await closed;
  }
}
