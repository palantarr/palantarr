// Captures the docs' screenshots against the static demo (app.html?demo=1).
import { staticConfig } from '../static.config.mjs';

export default staticConfig({ name: 'screenshots', testMatch: 'capture.mjs' });
