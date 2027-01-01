// The second device's scenario (run.sh): both sides' pages.
import { scenarioConfig } from '../scenario/config.mjs';
import { DEVICE, RESULTS } from './sides.mjs';

// `*.localhost` is the browser's own loopback, whatever the network says.
export default scenarioConfig({ results: RESULTS, args: [`--host-resolver-rules=MAP ${new URL(DEVICE).hostname} device`] });
