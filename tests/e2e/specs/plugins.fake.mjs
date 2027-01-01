// A plugin's details, their backend stood in for: what's saved, approved or
// trusted there is answered here and never reaches the stack's own plugins.
import { expect, refused } from '@palantarr/e2e';
import { INSPECTOR, rewrite } from './shell.selectors.mjs';

/** One setting as the settings view carries it. */
export const aSetting = (fields) => ({ kind: 'text', source: 'stored', stored: true, env: `PALANTARR_PROBE_${fields.id.toUpperCase()}`, label: fields.id, ...fields });

/** The Plugins page with the stack's first plugin in `with`'s place: its
 *  `settings` (saved ones answered as stored), whether `secrets` can be
 *  kept, its `trust` and `grants`. `refuse` names what's refused, with why
 *  (`trust`, `grant`, `settings`). Its details open; `{ panel, sent }`, what was sent in
 *  order, each `[what, body]`. */
export async function openPlugin(page, { settings = [], secrets = true, trust = null, grants = [], refuse = {} } = {}) {
  const sent = [];
  let kept = settings;
  let id;
  const answer = (route, json) => route.fulfill(json.why ? { status: json.status, json: { error: json.why } } : { json });
  await rewrite(page, /\/api\/v1\/contributions$/, (c) => ({ ...c, views: (c.views || []).filter((v) => !v.plugins_page) }));
  await rewrite(page, /\/api\/v1\/plugins$/, ([first, ...rest]) => {
    id = first.id;
    return [{ ...first, name: 'Probe', settings: settings.map(({ id: s, label, kind }) => ({ id: s, label, kind })), trust }, ...rest];
  });
  await page.route(/\/api\/v1\/plugins\/[^/]+\/settings$/, (route) => {
    if (route.request().method() === 'PUT') {
      const { values } = route.request().postDataJSON();
      sent.push(['settings', values]);
      if (refuse.settings) return answer(route, refused(refuse.settings, 422));
      kept = kept.map((x) => (x.id in values
        ? { ...x, stored: values[x.id] !== null, source: values[x.id] === null ? 'missing' : 'stored', value: x.kind === 'secret' ? undefined : values[x.id] }
        : x));
    }
    return answer(route, { settings: kept, secrets });
  });
  await page.route(/\/api\/v1\/plugins\/[^/]+\/trust$/, (route) => {
    const body = route.request().postDataJSON();
    sent.push(['trust', body]);
    return answer(route, refuse.trust ? refused(refuse.trust) : { ...trust, ui_mode: body.ui_mode, effective_in_app: body.ui_mode === 'in_app' });
  });
  await page.route(/\/api\/v1\/broker\/grants(\/|$)/, (route) => {
    const read = route.request().method() === 'GET';
    if (read) return answer(route, { grants: grants.map((g) => ({ consumer: id, consumer_name: 'Probe', effective_allowed: g.approved === true, ...g })) });
    const { approved } = route.request().postDataJSON();
    const capability = decodeURIComponent(new URL(route.request().url()).pathname.split('/').at(-1));
    sent.push(['grant', { capability, approved }]);
    if (refuse.grant) return answer(route, refused(refuse.grant));
    grants.find((g) => g.capability === capability).approved = approved;
    return answer(route, {});
  });
  await page.goto('/app.html#plugins');
  await page.locator('main a.link', { hasText: 'Probe' }).first().click();
  const panel = page.locator(INSPECTOR);
  await expect(panel).toContainText('Probe');
  return { panel, sent };
}
