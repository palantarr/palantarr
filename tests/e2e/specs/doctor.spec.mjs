// The Doctor: the server's and every plugin's health checks, each as it answers, and the scheduled jobs beside them.
// Opened by the health light at the sidebar's foot (#doctor).
import { test, expect } from '@palantarr/e2e';
import { DOCTOR_API, DOCTOR_CHECKING, DOCTOR_ROW, HEADING, HEALTH_LABEL, TOAST, rewrite } from './shell.selectors.mjs';

/** Fast deterministic NDJSON Doctor stream so tests don't wait on slow LAN upstreams. */
async function mockDoctor(page, checks = [
  { id: 'storage', label: 'Storage', ok: true, severity: 'ok', message: 'SQLite healthy', can_fix: false },
  { id: 'probe:warn', label: 'Probe check', ok: false, severity: 'warning', message: 'Needs fix', can_fix: true },
]) {
  let calls = 0;
  await page.route(DOCTOR_API, (route) => {
    calls += 1;
    const body = [
      ...checks.map((c) => JSON.stringify(c)),
      JSON.stringify({ health: checks.some((c) => !c.ok) ? 'amber' : 'green', checked_at: new Date().toISOString() }),
    ].join('\n') + '\n';
    return route.fulfill({ contentType: 'application/x-ndjson', body });
  });
  return () => calls;
}

test.describe('Doctor', () => {
  test.describe('use', () => {
    test('Clicking the health light opens the Doctor, headed Doctor, with a row per check: a dot, its label and its message', async ({ page }) => {
      await mockDoctor(page);
      await page.goto('/app.html#home');
      await page.locator(HEALTH_LABEL).click();
      await expect(page.locator(HEADING).first()).toHaveText('Doctor');
      const row = page.locator(DOCTOR_ROW).first();
      await expect(row).toBeVisible();
      await expect(row.locator('.doctor-dot')).toBeVisible();
      await expect(row.locator('.row-title')).not.toBeEmpty();
    });
    test('Once every check has answered, the line under them says when they were checked', async ({ page }) => {
      await mockDoctor(page);
      await page.goto('/app.html#doctor');
      await expect(page.locator('main .rows').first().locator('.row')).toHaveCount(2);
      await expect(page.getByText(DOCTOR_CHECKING)).toHaveCount(0);
      await expect(page.locator('main')).toContainText(/Checked /);
    });
    test('↻ Re-check runs every check again, freshly asked of the plugins, and the page is drawn anew', async ({ page }) => {
      const calls = await mockDoctor(page);
      await page.goto('/app.html#doctor');
      await expect(page.locator('main .rows').first().locator('.row')).toHaveCount(2);
      await expect(page.getByText(DOCTOR_CHECKING)).toHaveCount(0);
      const before = calls();
      await page.getByRole('button', { name: '↻ Re-check' }).click();
      await expect.poll(() => calls()).toBeGreaterThan(before);
      await expect(page.locator('main .rows').first().locator('.row')).toHaveCount(2);
    });
    test('Fix says how it went and checks again; one that fails says why and leaves the check failing', async ({ page }) => {
      const calls = await mockDoctor(page);
      const answers = [{ status: 500, json: { error: 'no such folder' } }, { json: { ok: true, message: 'Made the folder' } }];
      await page.route(/\/api\/v1\/doctor\/fix\//, (route) => route.fulfill(answers.shift()));
      await page.goto('/app.html#doctor');
      const fix = page.locator(DOCTOR_ROW, { hasText: 'Probe check' }).getByRole('button', { name: 'Fix' });
      await fix.click();
      await expect(page.locator(TOAST)).toContainText('Not fixed: no such folder');
      const before = calls();
      await fix.click();
      await expect(page.locator(TOAST)).toHaveText('Made the folder');
      await expect.poll(calls).toBeGreaterThan(before);
    });
    test('A failing check opens to where it\'s resolved: a button opens that plugin at its settings', async ({ page }) => {
      const { plugin } = await page.request.get('/api/v1/plugins').then((r) => r.json()).then((all) => ({ plugin: all.find((p) => (p.settings || []).length) }));
      await mockDoctor(page, [{ id: `plugin-config:${plugin.id}`, label: 'Acme settings', ok: false, severity: 'warning', message: 'Set its address', can_fix: false, resolves: [{ at: 'settings', plugin: plugin.id }] }]);
      await page.goto('/app.html#doctor');
      const row = page.locator(DOCTOR_ROW, { hasText: 'Acme settings' });
      await row.getByRole('button', { name: 'Acme settings', exact: true }).click();
      await row.getByRole('button', { name: `${plugin.name} settings` }).click();
      await expect(page.locator('#inspector h2').first()).toHaveText(plugin.name);
      await expect(page.locator('#inspector .plugin-settings').first()).toBeVisible();
    });
    test('A job run now says how it went, and its run joins the history; one that fails shows amber', async ({ page }) => {
      await mockDoctor(page);
      const runs = [];
      const job = { plugin: 'e2e-shelf', plugin_name: 'Shelf', id: 'tidy', label: 'Tidy the shelf', interval_secs: 60 };
      await page.route(/\/api\/v1\/jobs(\/|$)/, (route) => {
        if (route.request().method() === 'GET') return route.fulfill({ json: { jobs: [{ ...job, last_run: runs[0] }], runs } });
        runs.unshift({ plugin: job.plugin, job_id: job.id, ok: !runs.length, message: runs.length ? 'the shelf fell' : 'tidied', duration_ms: 5, finished_at: new Date().toISOString() });
        return route.fulfill({ json: runs[0] });
      });
      await page.goto('/app.html#doctor');
      const row = page.locator(DOCTOR_ROW, { hasText: 'Tidy the shelf' });
      await row.getByRole('button', { name: 'Run now' }).click();
      await expect(page.locator(TOAST)).toHaveText('Tidy the shelf: tidied');
      await expect(row.locator('.doctor-dot')).toHaveClass(/green/);
      await expect(page.locator(DOCTOR_ROW, { hasText: '· tidy' })).toHaveCount(1);
      await row.getByRole('button', { name: 'Run now' }).click();
      await expect(page.locator(TOAST)).toContainText('Tidy the shelf: the shelf fell');
      await expect(row.locator('.doctor-dot')).toHaveClass(/amber/);
    });
    test('A stopped plugin\'s check offers Forget, which forgets that plugin and checks again', async ({ page }) => {
      const checks = [{ id: 'plugin:e2e-shelf', label: 'Shelf', ok: false, severity: 'warning', message: 'Not heard from', can_fix: true }];
      await mockDoctor(page, checks);
      const forgotten = [];
      await page.route(/\/api\/v1\/doctor\/fix\//, (route) => {
        forgotten.push(decodeURIComponent(route.request().url().split('/fix/')[1]));
        checks.splice(0, 1, { id: 'storage', label: 'Storage', ok: true, severity: 'ok', message: 'SQLite healthy', can_fix: false });
        return route.fulfill({ json: { ok: true, message: 'Forgot Shelf' } });
      });
      await page.goto('/app.html#doctor');
      await page.locator(DOCTOR_ROW, { hasText: 'Shelf' }).getByRole('button', { name: 'Forget' }).click();
      await expect(page.locator(TOAST)).toHaveText('Forgot Shelf');
      await expect(page.locator(DOCTOR_ROW, { hasText: 'Not heard from' })).toHaveCount(0);
      expect(forgotten).toEqual(['plugin:e2e-shelf']);
    });
  });

  test.describe('edges', () => {
    test('A doctor.panel fill of an unknown kind is left out, and the checks still show', async ({ page }) => {
      const odd = { plugin: 'probe', id: 'odd', slot: 'doctor.panel', label: 'Odd panel', order: 0, content: { kind: 'sparkline' } };
      await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, fills: [...(c.fills || []), odd] }));
      await page.goto('/app.html#doctor');
      await expect(page.locator(HEADING).first()).toHaveText('Doctor');
      await expect(page.locator('main .rows .row').first()).toBeVisible();
      await expect(page.getByText(/^Couldn't load /)).toHaveCount(0);
    });
    test('Checks that can\'t be read say so and why, with none from an earlier look left on the page', async ({ page }) => {
      await mockDoctor(page);
      await page.goto('/app.html#doctor');
      await expect(page.locator(DOCTOR_ROW, { hasText: 'Probe check' })).toBeVisible();
      await page.route(DOCTOR_API, (route) => route.fulfill({ status: 500, json: { error: 'the store is down' } }));
      await page.getByRole('button', { name: '↻ Re-check' }).click();
      await expect(page.locator('main')).toContainText('Not checked: the store is down');
      await expect(page.locator(DOCTOR_ROW, { hasText: 'Probe check' })).toHaveCount(0);
    });
  });

  test.describe('who sees what', () => {
    test('An ordinary user reads all a check says, with no button to where it\'s resolved', async ({ as }) => {
      const page = await as('user');
      await mockDoctor(page, [{ id: 'needs:acme', label: 'Acme needs', ok: false, severity: 'warning', message: 'Nothing offers it', can_fix: false, resolves: [{ at: 'store', capability: 'thing.lookup' }, { at: 'settings', plugin: 'acme' }] }]);
      await page.goto('/app.html#doctor');
      const row = page.locator(DOCTOR_ROW, { hasText: 'Acme needs' });
      await row.getByRole('button', { name: 'Acme needs' }).click();
      await expect(row.locator('.row-sub')).toHaveText('Nothing offers it');
      await expect(row.locator('.row-actions')).toBeHidden();
    });
    test('An ordinary user has no Fix, Forget or Run now buttons', async ({ as }) => {
      const page = await as('user');
      await mockDoctor(page);
      await page.goto('/app.html#doctor');
      await expect(page.locator('main .rows').first().locator('.row')).toHaveCount(2);
      await expect(page.getByText(DOCTOR_CHECKING)).toHaveCount(0);
      await expect(page.locator('main').getByRole('button', { name: /^(Fix|Forget|Run now)$/ })).toHaveCount(0);
    });
    test('An ordinary user calling a fix or a job run directly is refused (403)', async ({ as }) => {
      const page = await as('user');
      const fixRes = await page.request.post('/api/v1/doctor/fix/probe');
      expect(fixRes.status()).toBe(403);
      const jobRes = await page.request.post('/api/v1/jobs/probe/probe/run');
      expect(jobRes.status()).toBe(403);
    });
  });
});
