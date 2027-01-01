// The listing's pictures: the answers its tests recorded.
// Beside: demo-films-music
import { listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const found = Object.entries(answers).find(([request]) => request.includes('Buster%20Keaton'))[1];

listing('prowlarr-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
  answers: { ...answers, 'GET /api/v1/search': found },
}, async ({ search, widget }) => {
  await search('The General 1926', ['General'], 'prowlarr-integration-search');
  await widget('Indexers (Prowlarr)', [], 'prowlarr-integration-indexers-widget');
});
