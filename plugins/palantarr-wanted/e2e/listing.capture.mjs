// The listing's picture: made-up comics asked for, wanted until a release
// has them.
import { expect } from '@playwright/test';
import { MADE_UP, listing } from '@palantarr/e2e/listing';

listing('palantarr-wanted', {
  settings: () => ({ mediaTypes: [{ id: 'comic', label: 'Comics' }] }),
  needs: ['indexer.search', 'download.submit', 'download.import', 'release.score', 'catalogue.lookup', 'requested'],
}, async ({ page, plugin, request, library }) => {
  // It keeps comics, once it has its settings.
  await expect.poll(async () => {
    const plugins = await (await page.request.get('/api/v1/plugins')).json();
    return plugins.find(({ id }) => id === plugin).media_types.map(({ id }) => id);
  }, { timeout: 120_000 }).toEqual(['comic']);
  for (const { id, title } of MADE_UP.comics) await request('palantarr-wanted', 'comic', id, title);
  await library('comic', MADE_UP.comics.map(({ title }) => title), 'palantarr-wanted-library');
});
