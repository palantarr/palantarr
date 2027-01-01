// The app's setup as a person goes through it (web/lib/setup.js), and an
// invite's page: what the browser specs, the Android journeys and the
// guides' pictures (tests/e2e/app) all do, by the words on the screen.
import { expect } from '@playwright/test';

/** The step shown. */
export const SETUP = '.setup';
/** What went wrong, said in the step. */
export const PROBLEM = '.setup-problem';
/** The code to approve, while signing in. */
export const CODE = '.setup-code';
/** An address, shown to be compared. */
export const ADDRESS = '.setup-address';
/** The address's box. */
export const ADDRESS_LABEL = "The server's address or an invite link";
/** A frontend's name at its head: the profile an invite opens. */
export const PROFILE_BRAND = '.portal-brand';

/** The step shown is `title`. */
export const atStep = (page, title) => expect(page.locator(`${SETUP} h1`)).toHaveText(title);

/** Presses the answer starting with `label` (under it is what it means). */
export const answer = (page, label) => page.locator(SETUP).getByRole('button', { name: new RegExp(`^${label}`) }).click();

/** From the first screen, looks for the server at `address`: as typed, or
 *  an invite pasted. */
export async function lookFor(page, address) {
  await answer(page, 'Connect to a server');
  await atStep(page, "What's the server's address?");
  await page.getByLabel(ADDRESS_LABEL).fill(address);
  await answer(page, 'Next');
}

/** Agrees to the server found, at `host`; an invite's names its `profile`. */
export async function agreeTo(page, host, profile = null) {
  await atStep(page, 'Is this your server?');
  await expect(page.locator(ADDRESS)).toContainText(host);
  if (profile) await expect(page.locator(SETUP)).toContainText(`The invite opens “${profile}”.`);
  await answer(page, 'Yes, connect');
}

/** Says whether to keep a copy here, and waits until it's all set. */
export async function chooseCopy(page, copy) {
  await atStep(page, 'Keep a copy on this device?');
  await answer(page, copy ? 'Yes, keep a copy' : 'No, always use the server');
  await atStep(page, 'All set');
}
