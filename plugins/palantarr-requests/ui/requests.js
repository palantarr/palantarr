// The requests plugin's screens. In-app, they use the
// app's look (its classes); everything goes through the host API,
// `this.palantarr`. The request view (palantarr-request-search) is
// request.js; what they share, asking.js.
//
//   palantarr-requests        the Requests view: requests, following, problem
//                             reports, removal requests, and admin rules/quotas
//   palantarr-my-requests     the user's own requests only (the portal's)
//   palantarr-request-button  an item's Request, Follow, Report, and Removal
//                             actions (item.action)
//   palantarr-request-row     compact Request button on a search row (item.row_action)
//   palantarr-follow-tag      following a tag a screen shows, in a mode (tag.action)

// The host API's element helper (palantarr.el), and what asking takes
// (asking.js), set as a screen connects.
let el;
let kit;
const connect = async (screen) => {
  el = screen.palantarr.el;
  kit = await screen.palantarr.module('asking.js');
};
const tag = (status, progress) => kit.tag(el, status, progress);

/** The most titles a followed tag lists of what it found. */
const TITLES_SHOWN = 5;

class Requests extends HTMLElement {
  constructor() {
    super();
    this.tab = 'requests';
  }

  /** Only the user's own requests: no tabs, nothing an approver sees. */
  get ownOnly() { return false; }

  async connectedCallback() {
    await connect(this);
    this.draw();
    if (this.isConnected) this.unfollow = kit.follow(() => this.refresh(), () => kit.moving(this.requests || []));
  }

  disconnectedCallback() {
    if (this.unfollow) this.unfollow();
    this.unfollow = null;
  }

  /** The requests as they stand now, in place: not while a decision is
   *  being made. */
  async refresh() {
    if (this.tab === 'requests' && !this.held) await this.draw({ quiet: true });
  }

  /** `out` in place of what's shown, the focus kept on the same button of
   *  the same row. */
  show(out) {
    const at = document.activeElement;
    const within = at && at !== this && this.contains(at) ? at : null;
    const rowOf = (b) => (b.closest('[data-key]') || { dataset: {} }).dataset.key;
    const was = within && { key: rowOf(within), text: within.textContent };
    this.replaceChildren(...out);
    if (!was) return;
    const same = [...this.querySelectorAll('button')].find((b) => rowOf(b) === was.key && b.textContent === was.text);
    if (same) same.focus();
  }

  /** What's shown, under `notices` of what a refresh couldn't read. */
  unrefreshed(notices) {
    if (this.behind) this.behind.remove();
    this.behind = el('div', {}, notices);
    this.prepend(this.behind);
  }

  /** The view, read afresh; `quiet`, in place of what's shown once it's
   *  read, and only if it changed. */
  async draw({ quiet = false } = {}) {
    const host = this.palantarr;
    // The latest draw wins: one started before it (a tab clicked earlier,
    // answered later) draws nothing.
    const drawing = (this.drawing || 0) + 1;
    this.drawing = drawing;
    const stale = () => this.drawing !== drawing;
    if (!quiet) this.replaceChildren(el('div', { class: 'muted', text: 'Loading…' }));
    // What didn't load is said beside what did, never shown as empty.
    const retry = () => this.draw();
    const read = (path, pick) => host.call('GET', path).then(pick);
    const own = this.ownOnly;
    const none = (value) => [Promise.resolve(value), value];
    let mine;
    let beside;
    let approving = { values: { all: null, config: null }, notice: null };
    try {
      [mine, beside] = await Promise.all([
        host.call('GET', 'mine'),
        host.readAll({
          takers: [read('takers', (r) => r), {}],
          follows: own ? none({ follows: [], tags: [] }) : [read('follows', (r) => ({ follows: r.follows || [], tags: r.tags || [] })), { follows: [], tags: [] }],
          problems: own ? none([]) : [read('problems', (r) => r.problems || []), []],
          removals: own ? none([]) : [read('removals', (r) => r.removals || []), []],
          'media types': [host.mediaTypes(), []],
        }, retry),
      ]);
      // Only approvers fetch everyone's queue and portal config.
      if (mine.can_approve && !own) {
        approving = await host.readAll({ all: [read('all', (r) => r), null], config: [read('config', (r) => r), null] }, retry);
      }
    } catch (e) {
      if (stale()) return;
      if (quiet) this.unrefreshed([host.failed("Couldn't refresh requests", e, retry)]);
      else this.replaceChildren(host.failed("Couldn't load requests", e, retry));
      return;
    }
    if (stale() || (quiet && this.held)) return;
    const { takers, follows: { follows, tags: tagFollows }, problems, removals, 'media types': types } = beside.values;
    const { all, config: configState } = approving.values;
    const unloaded = [beside.notice, approving.notice].filter(Boolean);
    if (quiet && unloaded.length) { this.unrefreshed(unloaded); return; }
    const found = JSON.stringify([mine, beside.values, approving.values]);
    if (quiet && found === this.read && !this.behind) return;
    this.read = found;
    this.behind = null;
    this.requests = [...(mine.requests || []), ...((all && all.requests) || [])];
    const typeName = (id) => (types.find((t) => t.id === id) || {}).name || id;
    const thumb = ({ image, title, media_type: id }) => host.picture(image, {
      of: title, class: 'row-thumb', cover: true,
      instead: () => {
        const { icon } = types.find((t) => t.id === id) || {};
        return icon ? el('img', { class: 'type-icon', src: icon, alt: '' }) : null;
      },
    });
    const pluginName = (id) => (takers[id] || {}).name || id;
    // A decision is made once: its row's buttons wait for it.
    const hold = (button, held) => {
      this.held = held;
      for (const b of button.parentElement.querySelectorAll('button, select')) b.disabled = held;
    };
    const act = async (path, body, done, button) => {
      if (button) hold(button, true);
      try {
        await host.call('POST', path, { body });
        if (done) host.toast(done);
      } catch (e) {
        console.error(`${path}:`, e);
        host.toast(e.message, true);
      }
      this.held = false;
      kit.forget();
      await this.draw();
    };
    // Asks for a reason or note in the app's dialog (a frame has none of
    // its own), the row's buttons held meanwhile: `then` it, or not.
    const asked = async (button, question, then) => {
      hold(button, true);
      const answer = await host.prompt(question).catch((e) => { host.toast(e.message, true); return null; });
      if (answer === null) { hold(button, false); return; }
      await then(answer);
    };
    const row = (r, actions, { showOwner = false } = {}) => {
      const requester = r.owner_name || r.owner;
      const delegated = r.requested_by ? `by ${r.requested_by}` : null;
      const subParts = [
        showOwner && requester ? requester : null,
        delegated,
        typeName(r.media_type),
        r.variant ? r.variant : null,
        kit.partsText(r),
        pluginName(r.plugin),
        new Date(r.created_at).toLocaleDateString(),
      ].filter(Boolean);
      return el('div', { class: 'row', 'data-key': r.key }, [
        thumb(r),
        el('span', { class: 'row-title', text: r.title }),
        el('span', { class: 'row-sub', text: subParts.join(' · ') }),
        el('span', { class: 'row-meta' }, [
          r.message ? el('span', { class: 'muted text-xs', text: r.message }) : null,
          ...actions,
        ]),
      ]);
    };
    // Requests are shown as last known for a source that didn't say.
    const failed = this.palantarr.unanswered(
      [...(mine.failures || []), ...((all && all.failures) || [])].map((f) => ({ ...f, stale: true })),
      pluginName,
    );
    const head = (text, n) => el('div', { class: 'group-head' }, [el('span', { text }), n != null ? el('span', { text: String(n) }) : null]);

    const openProblems = problems.filter((p) => p.status === 'open').length;
    const waitingRemovals = removals.filter((r) => r.status === 'waiting').length;
    let following = follows.length + tagFollows.length;
    const tabs = [
      ['requests', 'Requests'],
      ['follows', `Following (${following})`],
      ['problems', `Problems${openProblems ? ` (${openProblems})` : ''}`],
      ['removals', `Removals${waitingRemovals ? ` (${waitingRemovals})` : ''}`],
      ...(mine.can_approve ? [['rules', 'Rules & Quotas']] : []),
    ];
    if (!tabs.some(([id]) => id === this.tab)) this.tab = 'requests';

    const tabButtons = {};
    const nav = own ? null : el('div', { class: 'flex gap-6 flex-wrap items-center mb-12' }, [
      ...tabs.map(([id, text]) => (tabButtons[id] = el('button', {
        type: 'button',
        class: this.tab === id ? 'btn btn-xs btn-primary' : 'btn btn-xs',
        text,
        onclick: () => { this.tab = id; this.draw(); },
      }))),
      el('button', {
        type: 'button',
        class: 'btn btn-xs btn-primary ml-auto',
        text: 'New request',
        onclick: () => host.navigate('#view?plugin=palantarr-requests&id=request'),
      }),
    ]);

    const out = [
      ...(nav ? [nav] : []),
      ...unloaded,
      ...(failed ? [failed] : []),
    ];
    const mineKeys = new Set((mine.requests || []).map((r) => r.key));
    const withdrawBtn = (r) => el('button', {
      class: 'icon-btn',
      title: 'Withdraw (forgets it here; the plugin keeps what it did)',
      'aria-label': `Withdraw ${r.title}`,
      text: '✕',
      onclick: (e) => act('withdraw', { key: r.key }, null, e.currentTarget),
    });

    if (this.tab === 'requests') {
      if (all) {
        const allRequests = all.requests || [];
        const waiting = allRequests.filter((r) => r.status === 'waiting');
        if (waiting.length) {
          out.push(head('Waiting for approval', waiting.length));
          out.push(el('div', { class: 'rows' }, waiting.map((r) => row(r, [
            el('button', { class: 'btn btn-xs btn-primary', text: 'Approve', onclick: (e) => act('approve', { key: r.key }, `Approved: ${r.title}`, e.currentTarget) }),
            el('button', { class: 'btn btn-xs', text: 'Decline', onclick: (e) => asked(e.currentTarget,
              `Decline ${r.title}? A reason for ${r.owner_name || r.owner} (optional):`,
              (reason) => act('decline', { key: r.key, reason }, `Declined: ${r.title}`)) }),
          ], { showOwner: true }))));
        }
        out.push(head('All requests', allRequests.length));
        if (!allRequests.length) {
          out.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'No requests' }), el('div', { text: 'Search for something and request it.' })]));
        } else {
          out.push(el('div', { class: 'rows' }, allRequests.map((r) => row(r, [
            tag(r.status, r.progress),
            mineKeys.has(r.key) ? withdrawBtn(r) : null,
          ].filter(Boolean), { showOwner: true }))));
        }
      } else {
        const requests = mine.requests || [];
        out.push(head('Yours', requests.length));
        if (!requests.length) {
          out.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'No requests' }), el('div', { text: 'Search for something and request it.' })]));
        } else {
          out.push(el('div', { class: 'rows' }, requests.map((r) => row(r, [
            tag(r.status, r.progress),
            withdrawBtn(r),
          ]))));
        }
      }
    } else if (this.tab === 'follows') {
      out.push(head('Following', follows.length));
      if (!follows.length && !tagFollows.length) {
        out.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'Not following anything' }), el('div', { text: 'Open an item and click Follow to be notified when it becomes available, or search the library for a tag (genre:horror) and follow it beside its chip.' })]));
      } else if (!follows.length) {
        out.push(el('div', { class: 'muted text-sm mb-12', text: 'No titles: open an item and click Follow.' }));
      } else {
        out.push(el('div', { class: 'rows' }, follows.map((f) => el('div', { class: 'row' }, [
          thumb(f),
          el('span', { class: 'row-title', text: f.title }),
          el('span', { class: 'row-sub', text: [typeName(f.media_type), pluginName(f.plugin), new Date(f.created_at).toLocaleDateString()].filter(Boolean).join(' · ') }),
          el('span', { class: 'row-meta' }, [
            el('button', { class: 'btn btn-xs', text: 'Unfollow', onclick: () => act('unfollow', { key: f.key }, `Unfollowed: ${f.title}`) }),
          ]),
        ]))));
      }
      if (follows.length || tagFollows.length) {
        out.push(...tagsFollowed(host, tagFollows, { typeName, retry, gone: () => {
          following -= 1;
          if (tabButtons.follows) tabButtons.follows.textContent = `Following (${following})`;
        } }));
      }
    } else if (this.tab === 'problems') {
      out.push(head('Problem reports', problems.length));
      if (!problems.length) {
        out.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'No problem reports' }), el('div', { text: 'Report broken files or wrong audio/subtitles from any item page.' })]));
      } else {
        out.push(el('div', { class: 'rows' }, problems.map((p) => el('div', { class: 'row' }, [
          el('span', { class: 'row-title', text: p.title + (p.part ? ` (${p.part})` : '') }),
          el('span', { class: 'row-sub', text: [p.kind, p.reporter_name || p.reporter, typeName(p.media_type), pluginName(p.plugin), p.message].filter(Boolean).join(' · ') }),
          el('span', { class: 'row-meta' }, [
            p.resolution ? el('span', { class: 'muted text-xs', text: p.resolution }) : null,
            tag(p.status),
            mine.can_approve && p.status === 'open' ? el('button', {
              class: 'btn btn-xs btn-primary',
              text: 'Resolve',
              onclick: (e) => asked(e.currentTarget, `Resolution note for ${p.title} (optional):`,
                (resolution) => act('problems/resolve', { key: p.key, status: 'resolved', resolution }, 'Problem resolved')),
            }) : null,
            mine.can_approve && p.status === 'open' ? el('button', {
              class: 'btn btn-xs',
              text: 'Dismiss',
              onclick: (e) => act('problems/resolve', { key: p.key, status: 'dismissed' }, 'Problem dismissed', e.currentTarget),
            }) : null,
          ].filter(Boolean)),
        ]))));
      }
    } else if (this.tab === 'removals') {
      out.push(head('Removal requests', removals.length));
      if (!removals.length) {
        out.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'No removal requests' }), el('div', { text: 'Request removal of an item from its detail panel.' })]));
      } else {
        out.push(el('div', { class: 'rows' }, removals.map((r) => el('div', { class: 'row' }, [
          el('span', { class: 'row-title', text: r.title }),
          el('span', { class: 'row-sub', text: [r.requester_name || r.requester, typeName(r.media_type), pluginName(r.plugin), r.reason].filter(Boolean).join(' · ') }),
          el('span', { class: 'row-meta' }, [
            r.message ? el('span', { class: 'muted text-xs', text: r.message }) : null,
            tag(r.status),
            mine.can_approve && r.status === 'waiting' ? el('button', {
              class: 'btn btn-xs btn-primary',
              text: 'Approve',
              onclick: (e) => act('removals/approve', { key: r.key }, `Removal approved: ${r.title}`, e.currentTarget),
            }) : null,
            mine.can_approve && r.status === 'waiting' ? el('button', {
              class: 'btn btn-xs',
              text: 'Decline',
              onclick: (e) => asked(e.currentTarget, `Decline removal of ${r.title}? Reason (optional):`,
                (reason) => act('removals/decline', { key: r.key, reason }, `Removal declined: ${r.title}`)),
            }) : null,
          ].filter(Boolean)),
        ]))));
      }
    } else if (this.tab === 'rules' && configState) {
      out.push(head('Auto-approve rules, quotas & routing', null));
      const textarea = el('textarea', {
        class: 'input code-input',
        rows: '16',
      });
      textarea.value = JSON.stringify(configState.config || { auto_approve_rules: [], quotas: [], routing_rules: [] }, null, 2);
      const hint = el('p', {
        class: 'muted m-0 mb-8 text-sm',
        text: 'Configure auto_approve_rules ({media_type, variant, group, allow, auto_approve}), quotas ({media_type, variant, group, limit, period_days, part_weight}), and routing_rules ({media_type, variant, user, group, field, value, target_plugin}).',
      });
      const saveBtn = el('button', {
        type: 'button',
        class: 'btn btn-primary mt-8',
        text: 'Save rules',
        onclick: async () => {
          let parsed;
          try {
            parsed = JSON.parse(textarea.value);
          } catch (e) {
            host.toast(`Invalid JSON: ${e.message}`, true);
            return;
          }
          await act('config', { version: configState.version, config: parsed }, 'Portal rules saved');
        },
      });
      out.push(hint, textarea, saveBtn);
    }

    this.show(out);
  }
}

// --- Following tags ---

/** A followed tag on the Following tab: its mode, changed here; when it was
 *  last checked, and why that failed; the titles found; and Unfollow. Each
 *  change waits with its step shown, and a failure is said with a Retry.
 *  `gone` once unfollowed. */
function tagFollowed(host, t, { typeName, retry, gone }) {
  const name = kit.tagText(t);
  let current = t.mode;
  const step = el('span', { class: 'muted text-xs' });
  const notice = el('div');
  const modes = el('select', {
    class: 'view-select',
    'aria-label': `How you follow ${name}`,
    value: t.mode,
    onchange: (e) => change(e.target.value),
  }, kit.MODES.map((m) => el('option', { value: m, text: kit.modeWords(m) })));
  const unfollow = el('button', { type: 'button', class: 'btn btn-xs', text: 'Unfollow', 'aria-label': `Unfollow ${name}`, onclick: () => stop() });
  const busy = (text) => {
    modes.disabled = !!text;
    unfollow.disabled = !!text;
    step.textContent = text || '';
    if (text) notice.replaceChildren();
  };
  const said = (failing, e, again) => {
    host.toast(`${failing}: ${e.message}`, true);
    notice.replaceChildren(host.failed(failing, e, again));
  };
  const change = async (mode) => {
    busy(`Changing to ${kit.modeWords(mode)}…`);
    try {
      const answer = await host.call('POST', 'tags/follow', { body: { prefix: t.prefix, value: t.value, mode } });
      current = (answer && answer.mode) || mode;
      kit.forget();
      host.toast(`${name}: ${kit.modeWords(current)}`);
    } catch (e) {
      busy(null);
      modes.value = current;
      said(`Couldn't change how you follow ${name}`, e, () => change(mode));
      return;
    }
    busy(null);
    modes.value = current;
  };
  const stop = async () => {
    busy('Unfollowing…');
    try {
      await host.call('POST', 'tags/unfollow', { body: { key: t.key } });
    } catch (e) {
      busy(null);
      said(`Couldn't unfollow ${name}`, e, stop);
      return;
    }
    kit.forget();
    host.toast(`Unfollowed ${name}`);
    group.remove();
    gone();
  };
  const types = (t.media_types || []).map(typeName).join(', ') || 'Every media type';
  const checked = t.checked_at ? `Checked ${new Date(t.checked_at).toLocaleString()}` : 'Not checked yet';
  const titles = t.titles || [];
  const group = el('div', { class: 'mb-12' }, [
    el('div', { class: 'row' }, [
      el('span', { class: 'row-title', text: name }),
      el('span', { class: 'row-sub', text: [types, t.created_at ? `since ${new Date(t.created_at).toLocaleDateString()}` : null, checked].filter(Boolean).join(' · ') }),
      el('span', { class: 'row-meta' }, [step, modes, unfollow]),
    ]),
    t.error ? host.failed(`The last check of ${name} failed`, new Error(t.error), retry) : null,
    notice,
    titles.length ? el('div', { class: 'rows' }, titles.slice(0, TITLES_SHOWN).map((x) => el('div', { class: 'row static tight' }, [
      host.picture(x.image, { of: x.title, class: 'row-thumb', cover: true }),
      el('span', { class: 'row-title text-sm', text: x.title }),
      el('span', { class: 'row-sub text-xs', text: [typeName(x.media_type), x.release_date].filter(Boolean).join(' · ') }),
      el('span', { class: 'row-meta' }, [x.refused
        ? el('span', { class: 'tag warn', text: 'Refused', title: x.refused })
        : x.requested ? tag('requested') : null]),
    ]))) : null,
    !titles.length && t.checked_at ? el('div', { class: 'muted text-xs', text: 'No titles found yet.' }) : null,
    titles.length > TITLES_SHOWN ? el('div', { class: 'muted text-xs', text: `and ${titles.length - TITLES_SHOWN} more` }) : null,
  ]);
  return group;
}

/** The Following tab's Tags: each tag followed (`tagFollowed`), or how to
 *  follow one. */
function tagsFollowed(host, tags, { gone, ...opts }) {
  const count = el('span', { text: String(tags.length) });
  const none = () => el('div', { class: 'muted text-sm', text: 'No tags: search the library for one (genre:horror) and follow it beside its chip.' });
  const list = el('div');
  list.replaceChildren(...tags.map((t) => tagFollowed(host, t, {
    ...opts,
    gone: () => {
      gone();
      count.textContent = String(list.children.length);
      if (!list.children.length) list.replaceChildren(none());
    },
  })));
  return [el('div', { class: 'group-head' }, [el('span', { text: 'Tags' }), count]), tags.length ? list : none()];
}

/** The palantarr-follow-tag element: Follow, then one of the modes; once
 *  following, its mode, changeable, and Unfollow. */
class FollowTag extends HTMLElement {
  async connectedCallback() {
    this.classList.add('inline-flex', 'flex-wrap', 'gap-6', 'items-center');
    // On a chip or a link: a click here isn't a click on it.
    this.addEventListener('click', (e) => e.stopPropagation());
    await connect(this);
    this.load();
  }

  /** Whether the tag is followed, from the user's follows. */
  async load() {
    const host = this.palantarr;
    const { prefix, value } = host.context || {};
    if (!prefix || !value) { this.replaceChildren(); return; }
    this.tagged = { prefix: String(prefix), value: String(value) };
    this.setAttribute('role', 'group');
    this.setAttribute('aria-label', `Follow ${kit.tagText(this.tagged)}`);
    this.replaceChildren(el('span', { class: 'muted text-xs', text: 'Checking your follows…' }));
    const { values, notice } = await host.readAll({ 'your follows': [kit.knownFor(host).tags, null] }, () => { kit.forget(); this.load(); });
    if (notice) { this.replaceChildren(notice); return; }
    this.followed = kit.tagFollowed(values['your follows'], this.tagged) || null;
    this.picking = false;
    this.draw();
  }

  /** As it stands: Follow or its mode, or the modes to pick from; `busy`
   *  the step in flight; `failure`, what failed. */
  draw({ busy = null, failure = null } = {}) {
    const button = (text, onclick, attrs = {}) => el('button', { type: 'button', class: 'btn btn-xs', text, onclick, ...attrs });
    if (busy) { this.replaceChildren(button(busy, null, { disabled: true })); return; }
    const current = this.followed && this.followed.mode;
    const open = () => { this.picking = true; this.draw(); };
    const parts = !this.picking
      ? [current ? button(`Following: ${kit.modeWords(current)}`, open, { 'aria-haspopup': 'true' }) : button('Follow', open, { 'aria-haspopup': 'true' })]
      : [
        ...kit.MODES.map((m) => button(kit.modeWords(m), () => (m === current ? this.close() : this.follow(m)), {
          class: m === current ? 'btn btn-xs btn-primary' : 'btn btn-xs',
          'aria-pressed': m === current ? 'true' : 'false',
        })),
        current ? button('Unfollow', () => this.unfollow()) : null,
        button('Cancel', () => this.close()),
      ];
    this.replaceChildren(...[...parts, failure].filter(Boolean));
  }

  close() {
    this.picking = false;
    this.draw();
  }

  follow(mode) {
    const words = kit.modeWords(mode);
    return this.act(this.followed ? `Changing to ${words}…` : 'Following…',
      () => this.palantarr.call('POST', 'tags/follow', { body: { ...this.tagged, mode } }),
      (answer) => { this.followed = { ...answer, mode: (answer && answer.mode) || mode }; return `Following ${kit.tagText(this.tagged)}: ${words}`; },
      `Couldn't follow ${kit.tagText(this.tagged)}`,
      () => this.follow(mode));
  }

  unfollow() {
    return this.act('Unfollowing…',
      () => this.palantarr.call('POST', 'tags/unfollow', { body: { key: this.followed.key } }),
      () => { this.followed = null; return `Unfollowed ${kit.tagText(this.tagged)}`; },
      `Couldn't unfollow ${kit.tagText(this.tagged)}`,
      () => this.unfollow());
  }

  /** `send`, its `step` shown meanwhile; then `done` with its answer (what
   *  to toast), or what `failing` failed, said, with a Retry (`retry`). */
  async act(step, send, done, failing, retry) {
    const host = this.palantarr;
    this.draw({ busy: step });
    let said;
    try {
      said = done(await send());
    } catch (e) {
      host.toast(`${failing}: ${e.message}`, true);
      this.picking = false;
      this.draw({ failure: host.failed(failing, e, retry) });
      return;
    }
    kit.forget();
    host.toast(said);
    this.close();
  }
}

class MyRequests extends Requests {
  get ownOnly() { return true; }
}

class RequestButton extends HTMLElement {
  get small() { return false; }

  async connectedCallback() {
    this.classList.add('inline-flex', 'flex-wrap', 'gap-6', 'items-center');
    // On a search row: a click here isn't a click on the row.
    this.addEventListener('click', (e) => e.stopPropagation());
    await connect(this);
    this.draw();
    if (this.isConnected) this.unfollow = kit.follow(async () => { if (this.refresh) await this.refresh(); }, () => !!this.underway && this.underway());
  }

  disconnectedCallback() {
    if (this.unfollow) this.unfollow();
    this.unfollow = null;
  }

  async draw() {
    this.refresh = null;
    const host = this.palantarr;
    const shown = host.context || {};
    if (!shown.plugin || !shown.item_id) { this.replaceChildren(); return; }
    const k = kit.knownFor(host);
    const { values, notice } = await host.readAll({
      'what may be requested': [k.takers, {}],
      'your requests': [k.mine, {}],
      follows: [k.follows, []],
      'media types': [host.mediaTypes(), []],
    }, () => { kit.forget(); this.draw(); });
    const { 'what may be requested': takers, 'your requests': mineResp, follows, 'media types': types } = values;
    let mine = kit.ofTitle(host, (mineResp && mineResp.requests) || [], shown);
    const canApprove = Boolean(mineResp && mineResp.can_approve);
    // What's done to a title several plugins have is done to the copy whose
    // plugin takes requests; the one shown may be another's.
    const item = kit.copyTaken(takers, shown);
    const canRequest = kit.takes(takers, item);
    const inParts = !this.small && kit.takesParts(takers, item);

    if (this.small && !canRequest) { this.replaceChildren(...[notice].filter(Boolean)); return; }

    const mt = (types || []).find((t) => t.id === item.media_type);
    const variants = (mt && Array.isArray(mt.variants) ? mt.variants : []);
    let chosenVariant = !this.small && variants.length > 1 ? variants[0].id : null;
    let onBehalfOf = '';
    const parts = [notice].filter(Boolean);

    if (canRequest || inParts) {
      const actionSlot = el('span', { class: 'inline-flex flex-wrap gap-6 items-center' });
      const pickerSlot = el('div', { class: 'basis-full' });
      const behind = el('div');
      let asking = false;
      let picking = false;
      const kept = (r) => { if (!onBehalfOf.trim()) mine.push(r); renderAction(); };
      const pick = () => {
        picking = true;
        pickerSlot.replaceChildren(kit.partsPicker(host, item, {
          mine: onBehalfOf.trim() ? [] : mine, variant: chosenVariant, onBehalfOf, done: kept, close: renderAction,
        }));
      };
      // Where it stands and what may be asked for; the parts put away.
      const renderAction = () => {
        picking = false;
        pickerSlot.replaceChildren();
        const theirs = onBehalfOf.trim() ? [] : mine;
        const asked = kit.asked(theirs, chosenVariant);
        if (asked) { actionSlot.replaceChildren(tag(asked.status, asked.progress)); return; }
        const button = canRequest && el('button', {
          class: this.small ? 'btn btn-xs' : 'btn btn-primary',
          type: 'button',
          text: 'Request',
          onclick: async () => {
            asking = true;
            button.disabled = true;
            const r = await kit.ask(host, item, { variant: chosenVariant, onBehalfOf });
            asking = false;
            if (r) kept(r);
            else button.disabled = false;
          },
        });
        actionSlot.replaceChildren(...[
          ...(inParts ? kit.partTags(el, theirs, chosenVariant) : []),
          button,
          inParts && el('button', { type: 'button', class: 'btn', text: 'Choose parts', onclick: pick }),
        ].filter(Boolean));
      };
      this.underway = () => kit.moving(mine);
      this.refresh = async () => {
        const busy = () => asking || picking || !!onBehalfOf.trim();
        if (busy()) return;
        kit.refreshed();
        try {
          const now = kit.ofTitle(host, (await kit.knownFor(host).mine).requests || [], shown);
          behind.replaceChildren();
          if (busy() || JSON.stringify(now) === JSON.stringify(mine)) return;
          mine = now;
          renderAction();
        } catch (e) {
          behind.replaceChildren(host.failed("Couldn't refresh your requests", e, () => { kit.forget(); return this.refresh(); }));
        }
      };
      if (!this.small && variants.length > 1) {
        parts.push(el('select', {
          class: 'view-select',
          'aria-label': 'Variant',
          onchange: (e) => { chosenVariant = e.target.value || null; renderAction(); },
        }, variants.map((v) => el('option', { value: v.id, text: v.label || v.id }))));
      }
      if (!this.small && canApprove) {
        parts.push(el('input', {
          class: 'input w-150',
          type: 'text',
          placeholder: 'For user (optional)',
          'aria-label': 'Request on behalf of user',
          oninput: (e) => { onBehalfOf = e.target.value; renderAction(); },
        }));
      }
      renderAction();
      parts.push(actionSlot, behind, pickerSlot);
    }

    if (!this.small) {
      let following = kit.ofTitle(host, follows, shown);
      const followBtn = el('button', {
        type: 'button',
        class: 'btn',
        text: following.length ? 'Following' : 'Follow',
        onclick: async () => {
          followBtn.disabled = true;
          try {
            if (following.length) {
              for (const f of following) await host.call('POST', 'unfollow', { body: { key: f.key } });
              following = [];
              host.toast(`Unfollowed ${item.title || item.item_id}`);
            } else {
              following = [await host.call('POST', 'follow', {
                body: {
                  plugin: item.plugin,
                  media_type: item.media_type,
                  item_id: item.item_id,
                  title: item.title || item.item_id,
                  external_ids: item.external_ids || {},
                  image: item.image || null,
                },
              })];
              host.toast(`Following ${item.title || item.item_id}`);
            }
            kit.forget();
            followBtn.textContent = following.length ? 'Following' : 'Follow';
          } catch (e) {
            host.toast(e.message, true);
          } finally {
            followBtn.disabled = false;
          }
        },
      });
      parts.push(followBtn);

      const reportBtn = el('button', {
        type: 'button',
        class: 'btn',
        text: 'Report problem',
        onclick: async () => {
          reportBtn.disabled = true;
          const message = await host.prompt(`Describe the problem with ${item.title || item.item_id}:`).catch((e) => { host.toast(e.message, true); return null; });
          if (!message || !message.trim()) { reportBtn.disabled = false; return; }
          try {
            await host.call('POST', 'problems', {
              body: {
                plugin: item.plugin,
                media_type: item.media_type,
                item_id: item.item_id,
                title: item.title || item.item_id,
                kind: 'issue',
                message: message.trim(),
              },
            });
            host.toast('Problem reported');
          } catch (e) {
            host.toast(e.message, true);
          } finally {
            reportBtn.disabled = false;
          }
        },
      });
      parts.push(reportBtn);

      // Only what they asked for, by the copy they asked it of.
      const theirs = mine[0] || item;
      if (canApprove || mine.length) {
        const removeBtn = el('button', {
          type: 'button',
          class: 'btn',
          text: 'Request removal',
          onclick: async () => {
            removeBtn.disabled = true;
            const reason = await host.prompt(`Request removal of ${item.title || item.item_id}? Reason (optional):`).catch((e) => { host.toast(e.message, true); return null; });
            if (reason === null) { removeBtn.disabled = false; return; }
            try {
              await host.call('POST', 'removals', {
                body: {
                  plugin: theirs.plugin,
                  media_type: item.media_type,
                  item_id: theirs.item_id,
                  title: item.title || item.item_id,
                  reason: reason.trim() || null,
                },
              });
              host.toast('Removal requested');
            } catch (e) {
              host.toast(e.message, true);
            } finally {
              removeBtn.disabled = false;
            }
          },
        });
        parts.push(removeBtn);
      }
    }

    this.replaceChildren(...parts);
  }
}

class RequestRow extends RequestButton {
  get small() { return true; }
}

customElements.define('palantarr-requests', Requests);
customElements.define('palantarr-my-requests', MyRequests);
customElements.define('palantarr-request-button', RequestButton);
customElements.define('palantarr-request-row', RequestRow);
customElements.define('palantarr-follow-tag', FollowTag);
