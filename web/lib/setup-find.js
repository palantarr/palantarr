// Finding the server someone means by what they typed, pasted or scanned:
// an address as people write one, or an invite (web/invite/), which is an
// ordinary link on the server. https is always tried first; http only on a
// private network, or once the user has said yes to it.

import { probeServer } from './device.js';

/** The paths an address may have copied with it that name a profile. */
const PROFILE = /(?:^|\/)(?:invite|f)\/([a-z0-9][a-z0-9-]{0,47})(?=$|[/?#])/i;

/** Host names only a private network has. */
const PRIVATE_NAMES = /(^|\.)(localhost|local|lan|home|internal|home\.arpa)$/i;

/** Nothing spoke https there: what http may still answer. */
const NO_HTTPS = new Set(['nothing', 'no-tls', 'timeout']);

/** Whether `host` (as in a URL) is on a private network, or this device. */
export function isPrivate(host) {
  const v6 = host.replace(/^\[|\]$/g, '').toLowerCase();
  if (v6.includes(':')) return v6 === '::1' || /^f[cd]|^fe[89ab]/.test(v6);
  const v4 = host.match(/^(\d+)\.(\d+)\.\d+\.\d+$/);
  if (!v4) return !host.includes('.') || PRIVATE_NAMES.test(host);
  const [a, b] = [Number(v4[1]), Number(v4[2])];
  return a === 10 || a === 127 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 169 && b === 254);
}

/** What was typed, pasted or scanned, as `{ host, plain, profile }`: the
 *  host (and port), whether it asked for http, and the profile an invite
 *  names, or null. Null when there's no address in it. */
export function readAddress(text) {
  const said = String(text || '').trim();
  // Out of a sentence, a link is up to the next space, unless its path goes
  // on after it; an address alone may have been pasted with spaces in it.
  const link = said.match(/https?:\/\/\s*\S+(\s+\/\S+)*/i);
  const raw = (link ? link[0] : said).replace(/\s+/g, '').replace(/^[<("']+|[>)"',.]+$/g, '');
  const scheme = raw.match(/^([a-z][a-z0-9+.-]*):\/\//i);
  if (!raw || (scheme && !/^https?$/i.test(scheme[1]))) return null;
  let url;
  try { url = new URL(scheme ? raw : `https://${raw}`); } catch { return null; }
  if (!url.hostname || url.username || url.password) return null;
  // Words, with nothing of an address in them.
  if (!link && /\S\s+\S/.test(said) && !/[.:]/.test(url.host)) return null;
  const profile = (url.pathname + url.hash.replace('#', '/')).match(PROFILE);
  return { host: url.host, name: url.hostname, plain: url.protocol === 'http:', profile: profile ? profile[1].toLowerCase() : null };
}

/** The server at `text`: `{ server, profile, sure, plain }` (`sure` false
 *  when it wants a login before it says what it is; `plain` over http), or
 *  what went wrong, `{ problem, host }`, a key of PROBLEMS. `plain`: the
 *  user said yes to http. `trust`: what they said of its certificates.
 *  `probe(url, trust)` says what answers there, and with `certificate`, the
 *  one `shown`. */
export async function findServer(text, { plain = false, trust = {}, probe = probeServer, online = () => navigator.onLine !== false } = {}) {
  const at = readAddress(text);
  if (!at) return { problem: 'not-an-address', host: '' };
  const found = (server, answer, overHttp) => ({ server, profile: at.profile, sure: answer === 'palantarr', plain: overHttp });
  const isOne = (answer) => answer === 'palantarr' || answer === 'login';
  const { answer: secure, shown = null } = await probe(`https://${at.host}`, trust);
  if (isOne(secure)) return found(`https://${at.host}`, secure, false);
  // The user's answer, for http too: asking again would only ask them twice.
  if (secure === 'not-allowed') return { problem: secure, host: at.host };
  // One whose certificate was trusted isn't asked in the open instead.
  if (secure === 'certificate' && Object.keys(trust).length) return { problem: secure, host: at.host, shown };
  let problem = secure;
  if (plain || isPrivate(at.name)) {
    const { answer: open } = await probe(`http://${at.host}`, {});
    // A certificate refused is the user's to pass over, not ours.
    if (isOne(open) && secure === 'certificate' && !plain) return { problem: secure, host: at.host, shown, open: true };
    if (isOne(open)) return found(`http://${at.host}`, open, true);
    // What https said tells more, unless it said nothing.
    if (NO_HTTPS.has(secure)) problem = open;
  } else if (NO_HTTPS.has(secure) && online()) problem = at.plain || secure === 'no-tls' ? 'plain' : 'maybe-plain';
  if (!online()) problem = 'offline';
  return { problem: PROBLEMS[problem] ? problem : 'nothing', host: at.host, ...(problem === 'certificate' ? { shown } : {}) };
}

/** What each problem is, in plain words, and what to do about it. */
export const PROBLEMS = {
  'not-an-address': {
    title: "That isn't an address",
    what: () => "It should look like palantarr.example.com, or 192.168.1.20:8080 on your home network.",
    todo: 'Ask whoever runs the server for its address, or for an invite link.',
  },
  offline: {
    title: "This device isn't connected",
    what: () => 'It has no network just now, so nothing can be reached.',
    todo: 'Turn on Wi-Fi or mobile data, then try again.',
  },
  'unknown-name': {
    title: 'No such address',
    what: (host) => `There's nothing called ${host}.`,
    todo: 'Check the spelling. If it only works at home, connect to your home network first.',
  },
  'not-allowed': {
    title: "This device won't let the app look there",
    what: (host) => `${host} is on your home network, and the app isn't allowed to reach it.`,
    todo: "In this device's settings, open the app's permissions and allow the local network (or nearby devices). Then try again.",
  },
  nothing: {
    title: 'Nothing answered',
    what: (host) => `${host} didn't answer.`,
    todo: "Check the address, with any number after a colon. The server may be off, or only reachable from its own network.",
  },
  timeout: {
    title: 'No answer in time',
    what: (host) => `${host} took too long to answer.`,
    todo: 'Try again in a moment. If it only works at home, connect to your home network first.',
  },
  other: {
    title: 'Something else is there',
    what: (host) => `${host} answers, but it isn't a palantarr server.`,
    todo: 'Check the address with whoever runs the server. It may need a number after a colon, like :8080.',
  },
  certificate: {
    title: "Its certificate isn't right",
    what: (host) => `${host} can't prove it's really itself, so this device won't talk to it.`,
    todo: "Check this device's date and time. If they're right, whoever runs the server has to fix its certificate, or signed it themselves.",
  },
  plain: {
    title: 'The connection would be open',
    what: (host) => `${host} doesn't offer an encrypted connection. Anyone on the way could read what you send, a password too.`,
    todo: 'Go on only if whoever runs the server told you to.',
    asks: true,
  },
  'maybe-plain': {
    title: 'Nothing answered',
    what: (host) => `${host} didn't answer an encrypted connection.`,
    todo: 'Check the address. If whoever runs the server says it has no encryption, you can go on without: anyone on the way could then read what you send, a password too.',
    asks: true,
  },
  'no-tls': {
    title: 'Something else is there',
    what: (host) => `${host} answers, but not as a palantarr server does.`,
    todo: 'Check the address with whoever runs the server.',
  },
};

/** The link inviting someone to the frontend `slug` of the server at `origin`. */
export const inviteLink = (origin, slug) => `${origin}/invite/${encodeURIComponent(slug)}`;

/** Why a link to `origin` won't work for someone else, or null. */
export function onlyHere(origin) {
  const { hostname, protocol } = new URL(origin);
  if (/^(localhost|.*\.localhost|127\..*|\[::1\])$/.test(hostname)) {
    return "This address only works on this machine. Open the app at the address others use, and invite from there.";
  }
  if (isPrivate(hostname)) return 'This address only works on your own network: set the device up there.';
  return protocol === 'http:' ? "This address isn't encrypted (no https): the app asks before it connects to one." : null;
}
