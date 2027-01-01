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

/** Where a listed file is, from the page. */
export const fileUrl = (file) => `files/${encodeURIComponent(file)}`;

/** Each platform with its files, `here` (this device's) first, from a page of
 *  `server`'s got `over` `http:` or `https:`. One with none says so in
 *  `missing`, and has no steps. */
export function arranged(files, here, server = '', over = 'https:') {
  const all = Object.entries(PLATFORMS).map(([platform, { name, likely, steps }]) => {
    const own = files.filter((f) => f.platform === platform)
      .sort((a, b) => (b.arch === likely) - (a.arch === likely) || a.file.localeCompare(b.file));
    return {
      platform, name, here: platform === here, files: own,
      steps: own.length ? steps(server, over) : [],
      missing: own.length ? null : `There's no file for ${name} here. Ask whoever runs this server, or use it in your browser.`,
    };
  });
  if (here === 'ios') {
    all.push({ platform: 'ios', name: 'iPhone and iPad', here: true, files: [], steps: [], missing: "There's no app for iPhone or iPad. Use this server in your browser." });
  }
  return all.sort((a, b) => b.here - a.here);
}

/** A size in bytes as people say one. */
export function sizeOf(bytes) {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return bytes >= 1e6 ? `${Math.round(bytes / 1e6)} MB` : `${Math.ceil(bytes / 1e3)} kB`;
}
