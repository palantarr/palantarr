// palantarr in a real browser, against a deployed stack (run.sh runs it in
// the pinned Playwright image), on the kit's config (@palantarr/e2e/config).
// The stack-wide specs are here (specs/); a plugin's own screens' specs are
// in its folder (plugins/<name>/e2e/), so they move with it.
import { existsSync, readdirSync } from 'node:fs';

import { stackConfig } from '@palantarr/e2e/config';

// Each plugin with browser specs (its e2e/ folder) is a project of its own.
const plugins = readdirSync('../../plugins').filter((name) => existsSync(`../../plugins/${name}/e2e`));

export default stackConfig({
  projects: [
    { name: 'stack', testDir: 'specs' },
    ...plugins.map((name) => ({ name, testDir: `../../plugins/${name}/e2e` })),
  ],
});
