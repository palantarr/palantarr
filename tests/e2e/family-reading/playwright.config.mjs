// The family's reading scenario (run.sh): the server's pages, by the address
// the login has on the machine a stack runs on, and the device's.
import { scenarioConfig } from '../scenario/config.mjs';
import { DEVICE, RESULTS, SERVER } from './places.mjs';

export default scenarioConfig({
  results: RESULTS,
  // `*.localhost` is the browser's own loopback, whatever the network says.
  args: [`--host-resolver-rules=MAP ${new URL(DEVICE).hostname} device`],
  use: { baseURL: SERVER },
});
