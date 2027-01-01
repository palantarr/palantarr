// The media address's scenario (run.sh): the app on one origin, its media on
// another.
import { scenarioConfig } from '../scenario/config.mjs';
import { RESOLVES, RESULTS, SERVER } from './places.mjs';

export default scenarioConfig({ results: RESULTS, args: [RESOLVES], use: { baseURL: SERVER } });
