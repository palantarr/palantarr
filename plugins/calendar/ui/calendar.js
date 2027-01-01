// The calendar plugin's view, on EventCalendar (vendored; served in front of
// this file as one module, with its stylesheet as `EC_CSS`). Everything goes
// through the host API, `this.palantarr`: the merged calendar, media types,
// and the app's inspector for an entry.

/* global EventCalendar, EC_CSS */

const VIEWS = { month: 'dayGridMonth', list: 'listMonth' };
const MAX_PER_PLUGIN_DAY = 3;

// The app's look, in EventCalendar's terms: its tokens drive both themes.
const THEME = `
.palantarr-calendar .ec {
  --ec-bg-color: transparent; --ec-day-bg-color: transparent; --ec-popup-bg-color: var(--bg-surface);
  --ec-text-color: var(--fg-primary); --ec-border-color: var(--border);
  --ec-today-bg-color: var(--selected); --ec-highlight-color: var(--hover);
  --ec-button-bg-color: var(--bg-surface); --ec-button-border-color: var(--border); --ec-button-text-color: var(--fg-primary);
  --ec-button-active-bg-color: var(--selected); --ec-button-active-border-color: var(--accent-primary);
  --ec-button-active-text-color: var(--fg-primary);
  --ec-event-text-color: var(--fg-primary);
  font-size: 12px;
}
.palantarr-calendar .ec-toolbar { margin-bottom: 12px; }
.palantarr-calendar .ec-title { font-size: 15px; font-weight: 600; }
.palantarr-calendar .ec-day-grid .ec-day { height: 124px; }
.palantarr-calendar .ec-event {
  cursor: pointer; background: var(--bg-elevated) !important; color: var(--fg-primary) !important;
  border: 1px solid var(--border); box-shadow: none; padding: 1px 5px; line-height: 17px;
}
.palantarr-calendar .ec-event:hover { border-color: var(--accent-primary); background: var(--hover) !important; }
.palantarr-calendar .ec-event-body { overflow: hidden; }
.palantarr-calendar .cal-chip { display: flex; align-items: center; gap: 5px; min-width: 0; color: var(--fg-primary); }
.palantarr-calendar .cal-dot { width: 7px; height: 7px; border-radius: 50%; flex: 0 0 7px; }
.palantarr-calendar .cal-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.palantarr-calendar .ec-day-foot a { color: var(--accent-primary); font-weight: 500; font-size: 11px; }
.palantarr-calendar .ec-button { font-size: 12px; padding: 4px 10px; }
.palantarr-calendar .ec-button:disabled { color: var(--fg-muted); opacity: .6; }
.palantarr-calendar .cal-filters { margin-bottom: 10px; }
.palantarr-calendar .cal-cluster-panel {
  margin-top: 12px; padding: 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-surface);
}
.palantarr-calendar .cal-cluster-head {
  display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 8px; font-weight: 600;
}
`;

const keyOf = (e) => `${e.plugin}:${e.id}`;

function remembered(kept) {
  return VIEWS[kept && kept.get()] || VIEWS.month;
}
function remember(kept, view) {
  const name = Object.keys(VIEWS).find((k) => VIEWS[k] === view);
  if (kept && name) kept.set(name);
}

function opening(date) {
  if (!date) return undefined;
  if (!/T/.test(date)) return date;
  const at = new Date(date);
  return Number.isNaN(at.getTime()) ? undefined : at;
}

function entryDay(host, e) {
  if (e.all_day && typeof e.at === 'string' && /^\d{4}-\d{2}-\d{2}/.test(e.at)) return e.at.slice(0, 10);
  return host.localDay(new Date(e.at));
}

/** When `e` is drawn: an all-day entry on its own day in any time zone, as
 *  that day starts here (its `at` is midnight UTC). */
function shownAt(host, e) {
  return new Date(e.all_day ? `${entryDay(host, e)}T00:00:00` : e.at);
}

function entryToEvent(host, e) {
  return {
    id: keyOf(e),
    title: e.subtitle ? `${e.title} · ${e.subtitle}` : e.title,
    start: shownAt(host, e),
    end: shownAt(host, e),
    allDay: !!e.all_day,
    extendedProps: { entry: e, mediaType: e.media_type },
  };
}

/** Collapses >3 entries from the same plugin + media type on the same day into
 *  one `<media type name> · N` cluster event in month view. */
function buildEvents(host, entries, typeNameOf, isMonth) {
  if (!isMonth) return entries.map((e) => entryToEvent(host, e));
  const buckets = new Map();
  for (const e of entries) {
    const k = `${entryDay(host, e)}|${e.plugin}|${e.media_type}`;
    if (!buckets.has(k)) buckets.set(k, []);
    buckets.get(k).push(e);
  }
  const out = [];
  for (const [k, list] of buckets) {
    if (list.length > MAX_PER_PLUGIN_DAY) {
      const first = list[0];
      const label = `${typeNameOf(first.media_type)} · ${list.length}`;
      out.push({
        id: `cluster:${k}`,
        title: label,
        start: shownAt(host, first),
        end: shownAt(host, first),
        allDay: !!first.all_day,
        extendedProps: { cluster: true, entries: list, mediaType: first.media_type, label },
      });
    } else {
      for (const e of list) out.push(entryToEvent(host, e));
    }
  }
  return out;
}

class CalendarView extends HTMLElement {
  connectedCallback() {
    const host = this.palantarr;
    host.injectStyle('calendar', EC_CSS + THEME);
    const { el } = host;
    const params = host.params || {};
    this.classList.add('palantarr-calendar');
    const notices = el('div');
    const filters = el('div', { class: 'cal-filters' });
    const status = el('div', { class: 'muted text-xs mb-6', hidden: '' }, 'Loading calendar…');
    const box = el('div');
    const clusterHost = el('div');
    this.replaceChildren(notices, filters, status, box, clusterHost);

    let opened = false;
    const open = params.open || null;
    const keptView = host.storage ? host.storage('view') : null;
    const keptType = host.storage ? host.storage('media_type') : null;
    let activeType = (keptType && keptType.get()) || '';
    let currentView = remembered(keptView);
    let cachedRange = null;
    let cachedCal = null;
    let wanted = null;

    // The plugins' names and the media types: asked once, and again after
    // they fail.
    let lookups = null;
    const lookup = () => (lookups ||= Promise.all([host.pluginNames(), host.mediaTypes()]));
    let typeNames = new Map();

    const typeNameOf = (id) => typeNames.get(id) || id;

    const closeCluster = () => clusterHost.replaceChildren();

    const showCluster = (label, entries) => {
      clusterHost.replaceChildren(el('div', { class: 'cal-cluster-panel', role: 'region', 'aria-label': label }, [
        el('div', { class: 'cal-cluster-head' }, [
          el('span', { text: label }),
          el('button', { type: 'button', class: 'btn btn-xs', text: 'Close', onclick: closeCluster }),
        ]),
        el('div', { class: 'rows' }, entries.map((e) => el('div', { class: 'row' }, [
          el('span', { class: 'cal-dot', style: `background:${host.typeColour(e.media_type)}` }),
          el('button', { type: 'button', class: 'row-title row-open', text: e.title, onclick: () => host.showEntry(e) }),
          e.subtitle ? el('span', { class: 'row-sub', text: e.subtitle }) : null,
          e.label ? el('span', { class: 'tag', text: e.label }) : null,
        ]))),
      ]));
    };

    const drawFilters = (entries) => {
      const present = [...new Set(entries.map((e) => e.media_type).filter(Boolean))];
      if (!present.length && !activeType) {
        filters.replaceChildren();
        return;
      }
      const ids = activeType && !present.includes(activeType) ? [...present, activeType] : present;
      ids.sort((a, b) => typeNameOf(a).localeCompare(typeNameOf(b)));
      const pick = (next) => {
        activeType = next;
        if (keptType) keptType.set(next || null);
        closeCluster();
        if (this.calendar) this.calendar.refetchEvents();
      };
      const pill = (id, label, dot) => el('button', {
        type: 'button',
        class: 'chip' + (activeType === id ? ' active' : ''),
        onclick: () => pick(id),
      }, [dot ? el('span', { class: 'cal-dot', style: `background:${host.typeColour(id)}` }) : null, label]);
      filters.replaceChildren(el('div', { class: 'chips' }, [
        pill('', 'All', false),
        ...ids.map((id) => pill(id, typeNameOf(id), true)),
      ]));
    };

    // The range asked for last is the one shown: EventCalendar draws
    // whichever answer comes last, so an older one gives the newest's.
    let asked = null;
    const newest = async (events) => {
      const got = await events;
      return events === asked ? got : newest(asked);
    };

    const load = async (info) => {
      const start = host.localDay(info.start);
      const end = host.localDay(info.end);
      const rangeKey = `${start}:${end}`;
      wanted = rangeKey;
      let cal = cachedRange === rangeKey ? cachedCal : null;
      let names;
      let types;
      try {
        if (!cal) {
          status.hidden = false;
          [cal, [names, types]] = await Promise.all([host.calendar(start, end), lookup()]);
          if (wanted !== rangeKey) return [];
          cachedRange = rangeKey;
          cachedCal = cal;
        } else {
          [names, types] = await lookup();
          if (wanted !== rangeKey) return [];
        }
      } catch (e) {
        lookups = null;
        if (wanted !== rangeKey) return [];
        status.hidden = true;
        notices.replaceChildren(host.failed("Couldn't load the calendar", e, () => { cachedRange = null; this.calendar && this.calendar.refetchEvents(); }));
        return [];
      }
      status.hidden = true;
      typeNames = new Map((types || []).map((t) => [t.id, t.name]));
      notices.replaceChildren(...[host.unanswered(cal.failures, (id) => names[id] || id)].filter(Boolean));
      const entries = cal.entries || [];
      drawFilters(entries);
      if (open && !opened) {
        const e = entries.find((x) => keyOf(x) === open);
        if (e) { opened = true; host.showEntry(e); }
      }
      const filtered = activeType ? entries.filter((e) => e.media_type === activeType) : entries;
      return buildEvents(host, filtered, typeNameOf, currentView === VIEWS.month);
    };

    this.calendar = EventCalendar.create(box, {
      view: currentView,
      date: opening(params.date),
      height: 'auto',
      firstDay: 1,
      headerToolbar: { start: 'prev,next today', center: 'title', end: 'dayGridMonth,listMonth' },
      buttonText: { today: 'Today', dayGridMonth: 'Month', listMonth: 'List' },
      dayMaxEvents: true,
      moreLinkContent: ({ num }) => ({ domNodes: [el('span', { class: 'ec-more-link', text: `+${num} more` })] }),
      eventContent: ({ event }) => {
        const mt = event.extendedProps && event.extendedProps.mediaType;
        return {
          domNodes: [el('span', { class: 'cal-chip' }, [
            el('span', { class: 'cal-dot', style: `background:${host.typeColour(mt || '')}` }),
            el('span', { class: 'cal-title', text: event.title }),
          ])],
        };
      },
      eventSources: [{
        events: (info) => {
          asked = load(info);
          return newest(asked);
        },
      }],
      eventClick: ({ event }) => {
        const p = event.extendedProps || {};
        if (p.cluster) showCluster(p.label, p.entries || []);
        else if (p.entry) host.showEntry(p.entry);
      },
      viewDidMount: (info) => {
        const nextType = info && (info.type || (info.view && info.view.type));
        if (nextType) {
          currentView = nextType;
          remember(keptView, nextType);
        }
        closeCluster();
      },
    });
  }

  disconnectedCallback() {
    if (this.calendar) EventCalendar.destroy(this.calendar);
    this.calendar = null;
  }
}

customElements.define('palantarr-calendar', CalendarView);
