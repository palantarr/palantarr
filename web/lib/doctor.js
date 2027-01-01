// The Doctor: the deployment's checks, and the sidebar's health light.

import { api, isDemo, webLink } from './api.js';
import { ago, el, failed, toast } from './dom.js';
import { placeOf } from './doctor-order.js';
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

/** One check's row, with its fix for those who may run one. */
function checkRow(c) {
  return el('div', { class: 'row static' }, [
    el('span', { class: 'doctor-dot ' + (c.ok ? 'green' : c.severity === 'critical' ? 'red' : 'amber') }),
    el('span', { class: 'row-title' }, c.label),
    el('span', { class: 'row-sub' }, c.message),
    webLink(c.link) ? el('a', { class: 'row-meta', href: webLink(c.link), target: '_blank', rel: 'noopener noreferrer' }, 'Details ↗') : null,
    !c.ok && c.can_fix && !isDemo() && can('run_fixes')
      ? el('span', { class: 'row-meta' }, el('button', { class: 'btn btn-xs', onclick: async (e) => {
        e.currentTarget.disabled = true;
        try {
          const r = await api.doctorFix(c.id);
          toast(r.message, !r.ok);
        } catch (err) { toast('Not fixed: ' + (err.message || err), true); }
        route();
      } }, c.id.startsWith('plugin:') ? 'Forget' : 'Fix'))
      : null,
  ]);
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
        jobRows.appendChild(el('div', { class: 'row static' }, [
          el('span', { class: 'doctor-dot ' + (last ? (last.ok ? 'green' : 'amber') : 'unknown') }),
          el('span', { class: 'row-title' }, j.label),
          el('span', { class: 'row-sub' }, sub),
          !isDemo() && can('run_fixes')
            ? el('span', { class: 'row-meta' }, el('button', {
              class: 'btn btn-xs',
              type: 'button',
              onclick: async (e) => {
                e.currentTarget.disabled = true;
                try {
                  const r = await api.runJob(j.plugin, j.id);
                  toast(`${j.label}: ${r.message || (r.ok ? 'done' : 'failed')}`, !r.ok);
                } catch (err) { toast('Run failed: ' + (err.message || err), true); }
                route();
              },
            }, 'Run now'))
            : null,
        ]));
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
        runRows.appendChild(el('div', { class: 'row static' }, [
          el('span', { class: 'doctor-dot ' + (r.ok ? 'green' : 'amber') }),
          el('span', { class: 'row-title' }, `${pluginName(r.plugin)} · ${r.job_id}`),
          el('span', { class: 'row-sub' }, r.message),
          el('span', { class: 'row-meta muted text-xs' }, `${r.duration_ms}ms · ${ago(r.finished_at)}`),
        ]));
      }
      body.appendChild(runRows);
    }
  }
  return body;
}
