// The listing's pictures: the answers its tests recorded, over films with
// posters that may be shown.
import { listing, recorded, works } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const films = works('movie');

/** Those films, as the first one recorded is said. */
const [film] = Object.entries(answers).find(([request]) => request.includes('IncludeItemTypes=Movie&Limit='))[1].body.Items;
const Items = films.map(({ n, title, year, genres }) => ({ ...film, Id: `${n}`, Name: title, ProductionYear: year, Genres: genres, Overview: '', ProviderIds: {}, Studios: [] }));

listing('emby-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded', userId: 'recorded-user' }),
  answers: {
    ...answers,
    like: [
      [/^\/Users\/recorded-user\/Items\?/, () => ({ Items, TotalRecordCount: Items.length })],
      [/\/Items\/(\d+)\/Images\/Primary/, ({ match }) => films[match[1] - 1]?.cover],
    ],
  },
}, async ({ library, widget }) => {
  await library('movie', films.map((f) => f.title), 'emby-integration-library');
  await widget('Recently added (Emby)', [films[0].title], 'emby-integration-recent-widget');
});
