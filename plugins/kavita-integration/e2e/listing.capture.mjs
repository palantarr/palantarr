// The listing's pictures: the answers its tests recorded, over comics and
// manga with covers that may be shown.
import { listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const comics = works('comic').map((w) => ({ ...w, libraryId: 1, libraryName: 'Comics' }));
const series = [...comics, ...works('manga').map((w) => ({ ...w, libraryId: 2, libraryName: 'Manga' }))]
  .map((w, i) => ({ ...w, id: i + 1 }));
const ALL = 'POST /api/Series/all-v2 {}';
const [one] = answers[ALL].body;
const listed = series.map(({ id, title: name, libraryId, libraryName }) => ({
  ...one, id, name, originalName: name, sortName: name, localizedName: '', libraryId, libraryName, folderPath: `/data/${name}`, lowestFolderPath: `/data/${name}`,
}));

listing('kavita-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
  answers: {
    ...answers,
    [ALL]: listed,
    'POST /api/Series/all-v2': { headers: { Pagination: JSON.stringify({ totalItems: listed.length }) }, body: listed.slice(0, 1) },
    'POST /api/Series/recently-added-v2 {}': listed,
    like: [[/series-cover\?.*seriesId=(\d+)/i, ({ match }) => series[match[1] - 1].cover]],
  },
}, async ({ library, widget }) => {
  await library('comic', comics.map((c) => c.title), 'kavita-integration-library');
  await widget('Kavita library', [`${series.length}`], 'kavita-integration-library-widget');
});
