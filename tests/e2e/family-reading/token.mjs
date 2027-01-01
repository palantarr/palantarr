// Whoever's device it is signs in on it, as the app has them do: a code,
// approved in a browser (the login's device flow). Prints their token, and
// nothing else.
import { chromium } from '@playwright/test';
import { USERS } from '@palantarr/e2e';

import { SERVER } from './places.mjs';

const CLIENT = 'palantarr-cli';
const said = async (path, form) => (await fetch(`${SERVER}/dex/${path}`, { method: 'POST', body: new URLSearchParams(form) })).json();

const { device_code: code, user_code: shown } = await said('device/code', { client_id: CLIENT, scope: 'openid email profile' });

const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto(`${SERVER}/dex/device`);
await page.locator('input[name="user_code"]').fill(shown);
await page.locator('button[type="submit"]').click();
await page.locator('input[name="login"]').fill(USERS.user.email);
await page.locator('input[name="password"]').fill(USERS.user.password);
await page.locator('button[type="submit"]').click();
await page.waitForURL(/\/device\/callback/);
await browser.close();

const { id_token: token, error } = await said('token', { client_id: CLIENT, device_code: code, grant_type: 'urn:ietf:params:oauth:grant-type:device_code' });
if (!token) throw new Error(`no token: ${error}`);
process.stdout.write(token);
