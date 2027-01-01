// Random text for ids and nonces, wherever the app is served from: a
// browser offers `crypto.randomUUID` over https and on this machine only,
// and a household's server is often plain http by its name or address.

/** `bytes` random bytes, in hex; never all zero (W3C Trace Context forbids
 *  it of an id). */
export function randomHex(bytes) {
  const buf = crypto.getRandomValues(new Uint8Array(bytes));
  if (buf.every((b) => b === 0)) buf[bytes - 1] = 1;
  return Array.from(buf, (b) => b.toString(16).padStart(2, '0')).join('');
}
