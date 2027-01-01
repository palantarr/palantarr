// The scenario of someone keeping the managers they have (run.sh): the
// stack's pages, by the address the login has on the machine a stack runs
// on (scenario/localhost.mjs).
import { scenarioConfig } from '../scenario/config.mjs';
import { RESULTS } from './places.mjs';

export default scenarioConfig({ results: RESULTS, use: { baseURL: 'http://localhost:8080' } });
