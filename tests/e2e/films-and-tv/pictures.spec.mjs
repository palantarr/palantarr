// The listings' pictures (run.sh --pictures): palantarr's own managers and
// what they fetch from.
import { shootSettings, shootTitle, TAKEN_AT } from '../scenario/pictures.mjs';
import { test, titleOf } from './steps.mjs';

test.use(TAKEN_AT);

test('the managers, with what each fetched', async ({ admin }) => {
  await shootTitle(admin, 'movie', titleOf('sintel').title, 'palantarr-movies-film');
  await shootTitle(admin, 'series', titleOf('ranger').title, 'palantarr-tv-series');
});

test('what each is set to', async ({ admin }) => {
  await shootSettings(admin, 'Palantarr Quality', 'palantarr-quality-settings');
  await shootSettings(admin, 'Palantarr HTTP directory', 'palantarr-http-directory-settings');
  await shootSettings(admin, 'Palantarr HTTP download', 'palantarr-http-download-settings');
  await shootSettings(admin, 'Palantarr NFO', 'palantarr-nfo-settings');
});
