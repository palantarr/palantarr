// What the page offering this server's app files shows, and in which order:
// the listing read, the device told, each platform's few steps.

/** A file of the folder's, and nothing else: no path, no hidden file. */
const FILE = /^[A-Za-z0-9][A-Za-z0-9._-]*\.(apk|AppImage|exe|msi|dmg)$/;

/** The platforms, in the order they're shown, and which of a platform's
 *  files most of its devices take. */
const PLATFORMS = {
  android: {
    name: 'Android',
    likely: 'arm64',
    steps: (server, over) => [
      ...(over === 'http:'
        ? [
          "Download the file. Chrome asks twice whether to go on: this page isn't encrypted (it's at http, not https), so someone on the network could have changed the file, and any app file might do harm. On a network you trust, choose Keep, then Download anyway.",
          'Open it. Android asks once to allow installing from here: allow it.',
        ]
        : ['Download the file and open it. Android asks once to allow installing from here: allow it.']),
      `Open palantarr and choose Connect to a server. Its address is ${server}, or paste your invite's link.`,
    ],
  },
  linux: {
    name: 'Linux and Steam Deck',
    likely: 'x86_64',
    steps: (server) => [
      'On a Steam Deck, switch to desktop mode first. Download the file to a folder of yours, such as Applications.',
      'Right-click it, choose Properties, then Permissions, and allow it to run as a program. Open it.',
      `Choose Connect to a server. Its address is ${server}, or paste your invite's link.`,
      "For the Steam Deck's Game Mode: in Steam, choose Games, then Add a Non-Steam Game, and pick the file.",
    ],
  },
  windows: {
    name: 'Windows',
    likely: 'x86_64',
    steps: (server) => [
      "Download the file and open it. Windows may say it doesn't know who made it: go on only if you trust whoever runs this server.",
      `Open palantarr and choose Connect to a server. Its address is ${server}, or paste your invite's link.`,
    ],
  },
  macos: {
    name: 'Mac',
    likely: 'arm64',
    steps: (server) => [
      'Download the file, open it, and drag palantarr to Applications.',
      "The first time, macOS may say it can't check who made it: allow it in System Settings, under Privacy & Security, only if you trust whoever runs this server.",
      `Open palantarr and choose Connect to a server. Its address is ${server}, or paste your invite's link.`,
    ],
  },
};

/** Which platform a browser (its `navigator`) is on: one of the above, `ios`,
 *  or null when it can't be told. */
export function platformOf({ userAgent = '', maxTouchPoints = 0 }) {
  if (/Android/.test(userAgent)) return 'android';
  // An iPad says it's a Mac, which has no touch screen.
  if (/iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && maxTouchPoints > 1)) return 'ios';
  if (/Windows/.test(userAgent)) return 'windows';
  if (/Macintosh/.test(userAgent)) return 'macos';
  return /Linux/.test(userAgent) ? 'linux' : null;
}

/** The files a listing names: only those that can be in its folder, for a
 *  platform there is. One the server couldn't make is an error. */
export function listed(listing) {
  if (listing?.failed) throw new Error("the server couldn't check its files; whoever runs it can see why in the web app's log");
  if (!Array.isArray(listing?.files)) throw new Error("the server's listing of its files can't be read");
  return listing.files.filter((f) => {
    const ok = FILE.test(f?.file) && Object.hasOwn(PLATFORMS, f.platform) && /^[0-9a-f]{64}$/.test(f.sha256) && f.size > 0;
    if (!ok) console.warn('Passed over in the listing of app files:', f);
    return ok;
  });
}

/** How each app the server fetches stands, by platform (`clients.json`):
 *  its `file` here, as a listed one with its `url`, and while this version's
 *  isn't, `said`: what's being done about it. */
export function fetched(answer) {
  if (!Array.isArray(answer?.clients)) throw new Error("the server's account of the apps it fetches can't be read");
  return Object.fromEntries(answer.clients.filter((c) => Object.hasOwn(PLATFORMS, c.client)).map((c) => [c.client, {
    file: c.kept ? { ...c.kept, platform: c.client, url: `clients/${c.client}` } : null,
    going: c.now === 'starting' || c.now === 'fetching',
    said: standing(c),
  }]));
}

/** The same where the server couldn't be asked: that none is known of isn't
 *  that there's none. */
export const unasked = () => Object.fromEntries(Object.keys(PLATFORMS).map((p) => [p, {
  file: null, going: false, said: 'Whether this server has it is not known: it could not be asked.',
}]));

function standing({ now, got, of, why, kept }) {
  const old = kept ? ` Version ${kept.version} is here meanwhile.` : '';
  switch (now) {
    case 'ready': return null;
    case 'starting': return `This server is about to fetch it.${old}`;
    case 'fetching': return `This server is fetching it: ${sizeOf(got)} of ${sizeOf(of)}.${old}`;
    case 'failed': return `This server couldn't fetch it: ${why}. It tries again by itself, or from its Doctor.${old}`;
    case 'unreleased': return `This server runs a build of its own, not a release, so there's none to fetch.${old}`;
    default: throw new Error(`the server says ${now} of an app it fetches`);
  }
}

/** Where a listed file is, from the page. */
export const fileUrl = (f) => f.url ?? `files/${encodeURIComponent(f.file)}`;

/** Each platform with its files, `here` (this device's) first, from a page of
 *  `server`'s got `over` `http:` or `https:`. One with none here has the one
 *  the server fetched (`fetched`), or what's `said` of it; else `missing`
 *  says there's none, and to whoever runs the server how it has one. */
export function arranged(files, here, server = '', over = 'https:', theirs = {}) {
  const all = Object.entries(PLATFORMS).map(([platform, { name, likely, steps }]) => {
    const put = files.filter((f) => f.platform === platform)
      .sort((a, b) => (b.arch === likely) - (a.arch === likely) || a.file.localeCompare(b.file));
    const { file, said } = theirs[platform] ?? {};
    const own = put.length || !file ? put : [file];
    return {
      platform, name, here: platform === here, files: own, said: put.length ? null : said ?? null,
      steps: own.length ? steps(server, over) : [],
      missing: own.length || said ? null : {
        text: `There's no file for ${name} here. Use this server in your browser.`,
        admin: `If you run it: PALANTARR_CLIENT_${platform.toUpperCase()}_ENABLED=true (clients.${platform} in the Helm chart) has it fetched and offered here.`,
      },
    };
  });
  if (here === 'ios') {
    all.push({ platform: 'ios', name: 'iPhone and iPad', here: true, files: [], steps: [], said: null, missing: { text: "There's no app for iPhone or iPad. Use this server in your browser.", admin: null } });
  }
  return all.sort((a, b) => b.here - a.here);
}

/** A size in bytes as people say one. */
export function sizeOf(bytes) {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return bytes >= 1e6 ? `${Math.round(bytes / 1e6)} MB` : `${Math.ceil(bytes / 1e3)} kB`;
}
