// At the end, over containers all made again: each title goes on from where
// whoever asked left it.
import { test, titleOf, watch } from './steps.mjs';

test('where each was left was kept', async ({ viewer }) => {
  await watch(viewer, 'movie', titleOf('general'), { from: 60, to: 70 });
  await watch(viewer, 'movie', titleOf('bunny'), { from: 40, to: 60 });
  await watch(viewer, 'series', titleOf('pioneer'), { from: 300, to: 320 });
});
