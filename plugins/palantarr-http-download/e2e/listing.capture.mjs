// The listing's picture: its settings.
import { listing } from '@palantarr/e2e/listing';

listing('palantarr-http-download', {}, async ({ settings }) => {
  await settings('Palantarr HTTP download', 'palantarr-http-download-settings');
});
