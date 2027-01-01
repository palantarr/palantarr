// The media server, as whoever runs it has it: its own setup gone through,
// a library of each type, a key for palantarr; and what it has.

/** Where it is, to palantarr and to this browser alike. */
export const JELLYFIN = 'http://jellyfin:8096';
const WHO = { Name: 'admin', Password: 'password-of-the-scenario' };
const CLIENT = 'MediaBrowser Client="scenario", Device="browser", DeviceId="scenario", Version="1.0"';

const asked = async (method, path, { token, body } = {}) => {
  const res = await fetch(`${JELLYFIN}${path}`, {
    method,
    headers: { authorization: token ? `${CLIENT}, Token="${token}"` : CLIENT, ...(body ? { 'content-type': 'application/json' } : {}) },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`Jellyfin: ${method} ${path}: HTTP ${res.status} ${await res.text()}`);
  const text = await res.text();
  return text ? JSON.parse(text) : null;
};

/** Whether it answers, past its own start. */
export const ready = () => asked('GET', '/System/Info/Public').then(() => true, () => false);

/** The libraries under `library`, a folder a type: `films` and `series`. */
export const librariesIn = (library, { films, series }) => [
  { name: 'Films', kind: 'movies', dir: `${library}/${films}` },
  { name: 'Series', kind: 'tvshows', dir: `${library}/${series}` },
];

/** Sets it up with `libraries`: a key for palantarr. Its titles are known by
 *  their files and folders alone: nothing is looked up outside. It `watches`
 *  its folders for new files, or waits to be told. */
export async function setUp(libraries, { watches = false } = {}) {
  await asked('POST', '/Startup/Configuration', { body: { UICulture: 'en-US', MetadataCountryCode: 'US', PreferredMetadataLanguage: 'en' } });
  await asked('GET', '/Startup/FirstUser');
  await asked('POST', '/Startup/User', { body: WHO });
  await asked('POST', '/Startup/Complete');
  const { AccessToken: token } = await asked('POST', '/Users/AuthenticateByName', { body: { Username: WHO.Name, Pw: WHO.Password } });
  const offline = (Type) => ({ Type, MetadataFetchers: [], ImageFetchers: [] });
  const options = {
    EnableInternetProviders: false, EnableRealtimeMonitor: watches, TypeOptions: ['Movie', 'Series', 'Season', 'Episode'].map(offline),
  };
  for (const { name, kind, dir } of libraries) {
    const q = new URLSearchParams({ name, collectionType: kind, paths: dir, refreshLibrary: 'false' });
    await asked('POST', `/Library/VirtualFolders?${q}`, { token, body: { LibraryOptions: options } });
  }
  await asked('POST', '/Auth/Keys?app=palantarr', { token });
  const { Items: keys } = await asked('GET', '/Auth/Keys', { token });
  return keys[0].AccessToken;
}

/** Has it look through its libraries now. */
export const look = (key) => asked('POST', '/Library/Refresh', { token: key });

/** Every film and episode it has, by its file under `library`: the title it
 *  takes it for. One it has twice is there twice. */
export async function has(key, library) {
  const { Items: items } = await asked('GET', '/Items?Recursive=true&IncludeItemTypes=Movie,Episode,Video&Fields=Path', { token: key });
  return items.map((i) => `${i.Path.replace(`${library}/`, '')}: ${i.SeriesName || i.Name}`).sort();
}
