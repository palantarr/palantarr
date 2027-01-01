// The static demo's specs: under a path of its site, as GitHub Pages serves it.
import { staticConfig } from '../static.config.mjs';

export default staticConfig({
  name: 'demo',
  testMatch: '*.spec.mjs',
  basePath: '/palantarr/',
  // Each test has a browser context of its own, and the site is only read.
  workers: 2,
  fullyParallel: true,
  projects: [
    { name: 'chromium', use: { browserName: 'chromium' } },
    // Tells a frame's size later than Chromium does.
    { name: 'webkit', use: { browserName: 'webkit' }, testMatch: ['whole.spec.mjs', 'frame-height.spec.mjs'], grep: /cut off: the title|by a ResizeObserver/ },
  ],
});
