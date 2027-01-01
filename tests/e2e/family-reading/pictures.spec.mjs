// The listings' pictures (run.sh --pictures): the shelves, whose limits
// they're under, and where more is found.
import { searchToAsk } from '../scenario/people.mjs';
import { shoot, shootTitle, shootView, TAKEN_AT } from '../scenario/pictures.mjs';
import { expect, test } from './steps.mjs';
import { BOOKS, COMICS } from './titles.mjs';

test.use(TAKEN_AT);

test('the shelves, the age limits and the catalogue', async ({ admin }) => {
  await shootTitle(admin, 'comic', COMICS.exciting.title, 'palantarr-comics-comic');
  await shootTitle(admin, 'book', BOOKS.screw.title, 'komga-integration-book');
  await shootView(admin, 'age-restriction', 'limits', 'palantarr-age-limits', 'age-restriction-limits', async (view) => {
    await expect(view.locator('table')).toHaveCount(2);
  });
  const found = await searchToAsk(admin, 'Comics', COMICS.kites.series);
  await expect(found.locator('.rq-row', { hasText: COMICS.kites.series }).first()).toBeVisible();
  await shoot(admin, 'mangadex-integration-search');
});
