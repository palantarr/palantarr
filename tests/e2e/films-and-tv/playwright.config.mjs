// The films and TV scenario (run.sh): the stack's pages, by the address the
// login has on the machine a stack runs on (localhost.mjs).
import { scenarioConfig } from '../scenario/config.mjs';
import { RESULTS } from './places.mjs';

export default scenarioConfig({ results: RESULTS, use: { baseURL: 'http://localhost:8080' } });
