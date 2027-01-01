// At the end, over containers all made again: each title goes on from where
// whoever asked left it.
import { test, titleOf, watch } from './steps.mjs';

test('where each was left was kept', async ({ viewer }) => {
  await watch(viewer, 'movie', titleOf('sintel'), { from: 30, to: 35 });
  await watch(viewer, 'movie', titleOf('bunny'), { from: 60, to: 90 });
  await watch(viewer, 'series', titleOf('ranger'), { from: 700, to: 720 });
});
