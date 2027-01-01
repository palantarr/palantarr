// The listing's picture: its Home widget, over the demo's shelf.
// Beside: demo-books
import { listing } from '@palantarr/e2e/listing';

listing('palantarr-opds', {}, async ({ widget }) => {
  await widget('OPDS catalog', [/[1-9]/], 'palantarr-opds-catalog-widget');
});
