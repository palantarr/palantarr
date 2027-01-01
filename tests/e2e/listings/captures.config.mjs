// The plugins' own captures (run.sh): each plugin's listing.capture.mjs, by
// its path.
import listings from './playwright.config.mjs';

export default { ...listings, testDir: '../../../plugins', testMatch: '**/listing.capture.mjs' };
