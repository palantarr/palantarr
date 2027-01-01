// The listing's pictures: made-up videos downloading, as MeTube lists them.
import { listing } from '@palantarr/e2e/listing';

const video = (title, rest) => ({ id: title, title, url: `https://videos.example/${encodeURIComponent(title)}`, format: 'any', quality: 'best', ...rest });

listing('metube-integration', {
  settings: (upstream) => ({ url: upstream }),
  answers: {
    'GET /history': {
      queue: [video('How the canal locks work', { percent: 62 }), video('A walk through the old harbour', { percent: 8 })],
      pending: [],
      done: [video('Repairing a wooden boat', { status: 'finished' }), video('Bread, start to finish', { status: 'finished' }), video('Night sky over the moor', { status: 'finished' })],
    },
  },
}, async ({ view, widget }) => {
  await view(['metube-integration', 'metube', 'palantarr-metube'], ['How the canal locks work', 'Repairing a wooden boat'], 'metube-integration-view');
  await widget('MeTube', ['2 queued'], 'metube-integration-queue-widget');
});
