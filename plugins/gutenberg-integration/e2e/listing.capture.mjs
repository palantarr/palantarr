// The listing's picture: the search its tests recorded, its covers drawn.
import { drawn, listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));

listing('gutenberg-integration', {
  settings: (upstream) => ({ apiUrl: upstream }),
  answers: { ...answers, like: [[/\.cover\./, drawn('Pride and Prejudice', 'Jane Austen')]] },
}, async ({ search }) => {
  await search('pride and prejudice', ['Pride and Prejudice'], 'gutenberg-integration-search');
});
