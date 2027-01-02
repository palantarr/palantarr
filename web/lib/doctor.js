// The Doctor: the deployment's checks, and the sidebar's health light.

import { api, isDemo, webLink } from './api.js';
import { ago, el, failed, toast } from './dom.js';
import { placeOf } from './doctor-order.js';
import { placesOf } from './doctor-places.js';
import { openingRow } from './opening-row.js';
import { openPlugin, storeView } from './plugin-details.js';
import { appScope, can, drawFill, pageHead, pluginName, route } from '../app.js';

// ── Doctor ───────────────────────────────────────────────
// The last report, or the reason it couldn't be read.
let doctorReport = null;
let doctorFailure = null;
export async function refreshDoctor() {
  try {
    doctorReport = await api.doctor();
    doctorFailure = null;
  } catch (e) {
    doctorReport = null;
    doctorFailure = (e && e.message) || String(e);
  }
  updateDoctorIndicator();
}

function updateDoctorIndicator() {
  const dot = document.getElementById('doctor-dot');
  const label = document.getElementById('doctor-label');
  const link = document.getElementById('doctor-indicator');
  if (!dot || !label) return;
  const health = (doctorReport && doctorReport.health) || 'unknown';
  dot.className = 'doctor-dot ' + health;
  const labels = { green: 'Healthy', amber: 'Needs attention', red: 'Action required', unknown: doctorFailure ? "Couldn't check" : 'Checking…' };
  label.textContent = labels[health] || health;
  const failing = ((doctorReport && doctorReport.checks) || []).filter((c) => !c.ok);
  if (!link) return;
  if (doctorFailure) link.title = `The Doctor couldn't be read: ${doctorFailure}`;
  else link.title = failing.length ? 'Needs attention: ' + failing.map((c) => c.label).join(', ') : 'All checks passing';
}

// The page's frame at once; each check's row as it answers, then when
// they ran. The jobs beside them fill in on their own.
export function renderDoctor() {
  const wrap = el('div', {});
  wrap.appendChild(pageHead('Doctor', 'The server and every plugin it knows',
    el('button', { class: 'btn', onclick: () => route() }, '↻ Re-check')));
  const body = el('div', { class: 'page-body' });
  wrap.appendChild(body);
  // Plugins' panels on the Doctor page (the doctor.panel slot).
  const scope = appScope();
  body.append(...scope.fills('doctor.panel').map((f) => drawFill(f, scope)).filter(Boolean));
  const rows = el('div', { class: 'rows' });
  const status = el('p', { class: 'muted px-10 text-sm' }, 'Checking…');
  const jobs = el('div', {});
  body.append(rows, status, jobs);
  // Each row at its place (failures first, then by label), whenever it comes.
  const shown = [];
  const place = (c) => {
    const i = placeOf(shown, c);
    shown.splice(i, 0, c);
    rows.insertBefore(checkRow(c), rows.children[i] || null);
  };
  api.doctor({ fresh: true, onCheck: place }).then((report) => {
    doctorReport = report;
    doctorFailure = null;
    if (!report.checks.length) rows.replaceWith(el('div', { class: 'empty-state' }, 'No checks yet.'));
    status.textContent = report.checked_at ? 'Checked ' + ago(report.checked_at) : '';
  }, (err) => {
    doctorReport = null;
    doctorFailure = (err && err.message) || String(err);
    status.textContent = 'Not checked: ' + (err.message || err);
  }).finally(updateDoctorIndicator);
  showJobs(jobs);
  return wrap;
}

/** The jobs, in place of `at` when they answer; their failure there, with a
 *  Retry. */
function showJobs(at) {
  api.jobs().then((data) => at.replaceWith(jobsSection(data)), (e) => {
    const shown = failed("Couldn't load the jobs", e, () => showJobs(shown));
    at.replaceWith(shown);
  });
}

/** One check's row, with its fix for those who may run one; opened, its
 *  whole message and where it's resolved. */
function checkRow(c) {
  const link = webLink(c.link);
  return openingRow({
    tone: c.ok ? 'green' : c.severity === 'critical' ? 'red' : 'amber',
    title: c.label,
    text: c.message,
    more: !c.ok,
    aside: [
      link ? el('a', { class: 'row-meta', href: link, target: '_blank', rel: 'noopener noreferrer' }, 'Details ↗') : null,
      !c.ok && c.can_fix && !isDemo() && can('run_fixes') ? el('span', { class: 'row-meta' }, fixButton(c)) : null,
    ],
    actions: () => placesOf(c, { manages: can('manage_plugins'), demo: isDemo(), store: !!storeView(), name: pluginName }).map(placeButton),
  });
}

function fixButton(c) {
  return el('button', { class: 'btn btn-xs', onclick: async (e) => {
    e.currentTarget.disabled = true;
    try {
      const r = await api.doctorFix(c.id);
      toast(r.message, !r.ok);
    } catch (err) { toast('Not fixed: ' + (err.message || err), true); }
    route();
  } }, c.id.startsWith('plugin:') ? 'Forget' : 'Fix');
}

/** A place a check is resolved (`placesOf`), as the button that goes there. */
function placeButton({ label, href, open }) {
  if (href) return el('a', { class: 'btn btn-xs', href }, label);
  return el('button', { class: 'btn btn-xs', type: 'button', onclick: async () => {
    if (!await openPlugin(open.plugin, { settings: open.at === 'settings', permissions: open.at === 'permissions' })) {
      toast(`${pluginName(open.plugin)} isn't running any more: check again.`, true);
    }
  } }, label);
}

/** What the run `r`'s message counts, a line each, read once opened. */
function runDetails(r) {
  const lines = el('div', { class: 'inspector-file-paths' });
  const read = () => {
    lines.replaceChildren(`Loading ${r.details} lines…`);
    api.jobRunDetails(r.id).then(
      ({ details }) => lines.replaceChildren(...details.map((line) => el('span', {}, line))),
      (e) => lines.replaceChildren(failed("Couldn't load the details", e, read)));
  };
  return el('details', { class: 'job-details', ontoggle: (e) => { if (e.target.open && !lines.firstChild) read(); } },
    [el('summary', {}, `Details (${r.details})`), lines]);
}

function runButton(j) {
  return el('button', { class: 'btn btn-xs', type: 'button', onclick: async (e) => {
    e.currentTarget.disabled = true;
    try {
      const r = await api.runJob(j.plugin, j.id);
      toast(`${j.label}: ${r.message || (r.ok ? 'done' : 'failed')}`, !r.ok);
    } catch (err) { toast('Run failed: ' + (err.message || err), true); }
    route();
  } }, 'Run now');
}

/** Scheduled jobs & recent run history, beside the Doctor. */
function jobsSection(jobsData) {
  const body = el('div', {});
  const jobs = (jobsData && Array.isArray(jobsData.jobs)) ? jobsData.jobs : [];
  const runs = (jobsData && Array.isArray(jobsData.runs)) ? jobsData.runs : [];
  if (jobs.length || runs.length) {
    body.appendChild(el('div', { class: 'group-head mt-20' }, [
      el('span', {}, 'Scheduled jobs'),
      el('span', {}, String(jobs.length)),
    ]));
    if (jobs.length) {
      const jobRows = el('div', { class: 'rows' });
      for (const j of jobs) {
        const sched = j.cron ? `cron: ${j.cron}` : `every ${j.interval_secs}s`;
        const last = j.last_run;
        const sub = [
          j.plugin_name || j.plugin,
          sched,
          last ? `${last.ok ? 'OK' : 'Failed'} ${ago(last.finished_at)} (${last.duration_ms}ms): ${last.message}` : 'Not run yet',
        ].join(' · ');
        jobRows.appendChild(openingRow({
          tone: last ? (last.ok ? 'green' : 'amber') : 'unknown',
          title: j.label,
          text: sub,
          more: !!last && !last.ok,
          aside: [!isDemo() && can('run_fixes') ? el('span', { class: 'row-meta' }, runButton(j)) : null],
        }));
        if (last && last.details && can('run_fixes')) jobRows.appendChild(runDetails(last));
      }
      body.appendChild(jobRows);
    }
    if (runs.length) {
      body.appendChild(el('div', { class: 'group-head mt-16' }, [
        el('span', {}, 'Recent job runs'),
        el('span', {}, String(runs.length)),
      ]));
      const runRows = el('div', { class: 'rows' });
      for (const r of runs.slice(0, 20)) {
        runRows.appendChild(openingRow({
          tone: r.ok ? 'green' : 'amber',
          title: `${pluginName(r.plugin)} · ${r.job_id}`,
          text: r.message,
          more: !r.ok,
          aside: [el('span', { class: 'row-meta muted text-xs' }, `${r.duration_ms}ms · ${ago(r.finished_at)}`)],
        }));
      }
      body.appendChild(runRows);
    }
  }
  return body;
}
