// The listing's pictures: storage being linked in Your settings, and the
// plugin's own settings. rclone itself is fetched, as is approved for every
// capture: until it's there the Doctor minds, and nothing can be linked.
import { listing } from '@palantarr/e2e/listing';
import { openYourSettings } from '@palantarr/e2e';

listing('rclone-integration', {}, async ({ page, home, shoot, settings }) => {
  await home();
  await openYourSettings(page);
  const own = page.locator('.card', { has: page.getByRole('heading', { name: 'Copies in your own storage' }) });
  await own.getByRole('button', { name: 'Link storage…' }).click();
  await own.getByRole('combobox', { name: /^Where/ }).selectOption({ label: 'SFTP' });
  await own.getByRole('heading').first().evaluate((heading) => heading.scrollIntoView());
  await shoot('rclone-integration-link');
  await settings('rclone', 'rclone-integration-settings');
});
