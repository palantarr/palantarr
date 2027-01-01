// The age-restriction plugin's view: each group's limit, and users' own
// limits, which replace their group's. Admins only (manage_users).
//
// A limit: a maximum age (blank: none), whether unrated items are hidden,
// and media types hidden outright.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const STYLE = `
palantarr-age-limits table { width: 100%; border-collapse: collapse; margin-bottom: 22px; }
palantarr-age-limits th { text-align: left; font-size: 11px; text-transform: uppercase; color: var(--fg-muted); font-weight: 600; padding: 6px 8px; border-bottom: 1px solid var(--border); }
palantarr-age-limits td { padding: 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
palantarr-age-limits .age-types { display: flex; flex-wrap: wrap; gap: 4px 10px; font-size: 12px; }
palantarr-age-limits .age-types label { display: inline-flex; gap: 4px; align-items: center; }
palantarr-age-limits input[type=number] { width: 70px; }
palantarr-age-limits .muted { color: var(--fg-muted); font-size: 12px; }
`;

class AgeLimits extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    this.host = this.palantarr;
    await this.load();
  }

  async load() {
    try {
      this.data = await this.host.call('GET', 'limits');
    } catch (e) {
      this.replaceChildren(this.host.failed("Couldn't read the limits", e, () => this.load()));
      return;
    }
    this.render();
  }

  typeName(id) {
    return (this.data.media_types.find((t) => t.id === id) || { name: id }).name;
  }

  describe(limit) {
    if (!limit) return 'No limit';
    const parts = [limit.max_age == null ? 'Any age' : `Up to ${limit.max_age}`];
    if (limit.hide_unrated) parts.push('unrated hidden');
    if ((limit.hidden_types || []).length) parts.push('no ' + limit.hidden_types.map((t) => this.typeName(t)).join(', '));
    if ((limit.field_rules || []).length) parts.push(`${limit.field_rules.length} field rule${limit.field_rules.length === 1 ? '' : 's'}`);
    return parts.join(', ');
  }

  formatRules(rules) {
    return (rules || []).map((r) => `${r.field}:${r.mode}=${(r.values || []).join(', ')}`).join('\n');
  }

  /** The rules typed, one a line; throws at one that isn't a rule. */
  parseRules(text) {
    const out = [];
    for (const raw of String(text || '').split('\n')) {
      const line = raw.trim();
      if (!line) continue;
      const m = line.match(/^([^:=]+):(deny|allow)=(.+)$/i);
      const values = m ? m[3].split(',').map((v) => v.trim()).filter(Boolean) : [];
      // Said, not dropped: they'd think it was held.
      if (!values.length) throw new Error(`Not saved: “${line}” isn't a rule (field:deny=one, two or field:allow=one, two)`);
      out.push({ field: m[1].trim(), mode: m[2].toLowerCase(), values });
    }
    return out;
  }

  // A limit's controls, and a function reading them back.
  editor(limit) {
    const l = limit || {};
    const age = el('input', { class: 'field-input', type: 'number', min: '0', max: '99', placeholder: 'Any', value: l.max_age == null ? '' : String(l.max_age), 'aria-label': 'Maximum age' });
    const unrated = el('select', { class: 'view-select', 'aria-label': 'Unrated items' }, [
      el('option', { value: 'show', text: 'Unrated shown' }),
      el('option', { value: 'hide', text: 'Unrated hidden', ...(l.hide_unrated ? { selected: '' } : {}) }),
    ]);
    const boxes = this.data.media_types.map((t) => {
      const box = el('input', { type: 'checkbox', value: t.id, ...((l.hidden_types || []).includes(t.id) ? { checked: '' } : {}) });
      return [box, el('label', {}, [box, `Hide ${t.name}`])];
    });
    const rules = el('textarea', {
      class: 'field-input',
      rows: '2',
      placeholder: 'genres:deny=Horror, Thriller',
      title: 'One rule per line: field:deny=val1,val2 or field:allow=val1,val2',
      'aria-label': 'Field rules',
    });
    rules.value = this.formatRules(l.field_rules);
    const read = () => ({
      max_age: age.value === '' ? null : Math.max(0, Math.floor(Number(age.value))),
      hide_unrated: unrated.value === 'hide',
      hidden_types: boxes.filter(([b]) => b.checked).map(([b]) => b.value),
      field_rules: this.parseRules(rules.value),
    });
    return { cells: [age, unrated, el('div', { class: 'age-types' }, boxes.map(([, label]) => label)), rules], read };
  }

  /** Saves what `read` answers as `id`'s limit, against the version the
   *  last save left. */
  async save(scope, id, read) {
    try {
      const limit = read();
      const r = await this.host.call('POST', 'limits', { body: { scope, id, limit, version: this.data.version } });
      this.data.limits = r.limits;
      this.data.version = r.version;
      this.host.toast('Saved');
      this.render();
    } catch (e) {
      this.host.toast(String(e.message || e), true);
    }
  }

  render() {
    const { limits, groups, users } = this.data;
    const head = (first) => el('tr', {}, [first, 'Maximum age', 'Unrated', 'Media types', 'Field rules', ''].map((t) => el('th', { text: t })));

    const groupRows = groups.map((g) => {
      const ed = this.editor(limits.groups[g.id]);
      return el('tr', {}, [
        el('td', { text: g.label }),
        ...ed.cells.map((c) => el('td', {}, c)),
        el('td', {}, [
          el('button', { class: 'btn btn-primary', type: 'button', text: 'Save', onclick: () => this.save('group', g.id, ed.read) }),
          limits.groups[g.id] ? el('button', { class: 'btn ml-6', type: 'button', text: 'No limit', onclick: () => this.save('group', g.id, () => null) }) : null,
        ]),
      ]);
    });

    const userRows = users.map((u) => {
      const own = limits.users[u.id];
      const group = groups.find((g) => g.id === u.group);
      const who = el('td', {}, [el('div', { text: u.name || u.id }), el('div', { class: 'muted', text: `${u.id} · ${group ? group.label : u.group}` })]);
      if (!own) {
        return el('tr', {}, [
          who,
          el('td', { colspan: '4', class: 'muted', text: `Their group's: ${this.describe(limits.groups[u.group])}` }),
          el('td', {}, el('button', { class: 'btn', type: 'button', text: 'Own limit', onclick: () => this.save('user', u.id, () => limits.groups[u.group] || { max_age: null, hide_unrated: false, hidden_types: [], field_rules: [] }) })),
        ]);
      }
      const ed = this.editor(own);
      return el('tr', {}, [
        who,
        ...ed.cells.map((c) => el('td', {}, c)),
        el('td', {}, [
          el('button', { class: 'btn btn-primary', type: 'button', text: 'Save', onclick: () => this.save('user', u.id, ed.read) }),
          el('button', { class: 'btn ml-6', type: 'button', text: "Group's", onclick: () => this.save('user', u.id, () => null) }),
        ]),
      ]);
    });

    this.replaceChildren(
      el('style', { text: STYLE }),
      el('p', { class: 'muted', text: "Hidden items are left out of everything the user sees: the library, search, the calendar, Home, and the counts. A user's own limit replaces their group's. Items are rated by their plugins; one with no rating is unrated." }),
      el('h3', { text: 'Groups' }),
      el('table', {}, [el('thead', {}, head('Group')), el('tbody', {}, groupRows)]),
      el('h3', { text: 'Users' }),
      users.length ? el('table', {}, [el('thead', {}, head('User')), el('tbody', {}, userRows)]) : el('p', { class: 'muted', text: 'No one has signed in yet.' }),
    );
  }
}

customElements.define('palantarr-age-limits', AgeLimits);
