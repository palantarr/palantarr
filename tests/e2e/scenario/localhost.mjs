// The browser's container's own localhost:8080 is the stack's, as it is on
// the machine a stack runs on: each connection passed on as it is.
import { connect, createServer } from 'node:net';

createServer((from) => {
  const to = connect(8080, 'auth-proxy');
  from.pipe(to).pipe(from);
  // One side gone, so is the other: a stack being made again.
  from.on('error', () => to.destroy());
  to.on('error', () => from.destroy());
}).listen(8080, '::');
