// The listings' stack (run.sh): its page, on the machine it runs on.
import { scenarioConfig } from '../scenario/config.mjs';
import { TAKEN_AT } from '../screenshots/shooting.mjs';

export default scenarioConfig({ results: '../results/listings', use: { baseURL: 'http://localhost:8080', ...TAKEN_AT } });
