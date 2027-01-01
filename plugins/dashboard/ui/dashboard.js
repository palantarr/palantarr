// The Services view (`palantarr-dashboard`): grouped service tiles from
// manual admin config + brokered `dashboard.tiles` providers, with
// search/filter, status pills, inline stat chips, what didn't answer, and an
// inline admin editor drawer.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

// What the board names when the server couldn't ask for tiles at all.
const BROKER = 'palantarr';

const STYLE = `
palantarr-dashboard .db-root { display: flex; flex-direction: column; gap: 18px; max-width: 1280px; margin: 0 auto; }
palantarr-dashboard .db-search { min-width: 220px; flex: 1; max-width: 360px; }
palantarr-dashboard .db-title { margin: 0; font-size: 20px; color: var(--text); }
palantarr-dashboard .db-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 12px; }
palantarr-dashboard .db-group { margin: 0; font-size: 13px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.05em; color: var(--muted); }
palantarr-dashboard .db-empty { padding: 24px; text-align: center; border: 1px dashed var(--border); border-radius: 10px; display: flex; flex-direction: column; align-items: center; gap: 10px; }
palantarr-dashboard .db-tile { display: flex; flex-direction: column; gap: 8px; padding: 12px 14px; border-radius: 10px; background: var(--surface); border: 1px solid var(--border); text-decoration: none; color: var(--text); transition: border-color 0.15s ease; }
palantarr-dashboard .db-icon { width: 20px; height: 20px; border-radius: 4px; object-fit: contain; flex-shrink: 0; }
palantarr-dashboard .db-letter { width: 20px; height: 20px; border-radius: 5px; background: var(--bg-canvas); border: 1px solid var(--border); display: inline-flex; align-items: center; justify-content: center; font-size: 11px; font-weight: 600; color: var(--accent-primary); flex-shrink: 0; }
palantarr-dashboard .db-name { font-weight: 600; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
palantarr-dashboard .db-badge { display: inline-flex; align-items: center; gap: 5px; font-size: 11px; padding: 2px 7px; border-radius: 999px; border: 1px solid var(--border); }
palantarr-dashboard .db-dot { width: 6px; height: 6px; border-radius: 50%; }
palantarr-dashboard .db-desc { font-size: 12px; line-height: 1.4; overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; }
palantarr-dashboard .db-stat { font-size: 11px; padding: 2px 6px; border-radius: 6px; background: var(--bg-canvas); border: 1px solid var(--border); color: var(--muted); }
palantarr-dashboard .db-footer { display: flex; align-items: center; justify-content: space-between; gap: 6px; margin-top: auto; font-size: 11px; color: var(--muted); }
palantarr-dashboard .db-preview { padding: 1px 6px; border-radius: 4px; border: 1px solid var(--accent-primary); color: var(--accent-primary); }
palantarr-dashboard .db-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 10px; border-radius: 6px; background: var(--bg-canvas); border: 1px solid var(--border); font-size: 12px; }
palantarr-dashboard .db-drawer { padding: 14px; border-radius: 10px; background: var(--surface); border: 1px solid var(--border); display: flex; flex-direction: column; gap: 14px; }
palantarr-dashboard .db-fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 8px; }
palantarr-dashboard .db-section { border-top: 1px solid var(--border); padding-top: 12px; display: flex; flex-direction: column; gap: 8px; }
`;

function statusMeta(status) {
  switch (status) {
    case 'up':
      return { label: 'Up', color: 'var(--ok, #22c55e)' };
    case 'degraded':
      return { label: 'Degraded', color: 'var(--warn, #f59e0b)' };
    case 'down':
      return { label: 'Down', color: 'var(--danger, #ef4444)' };
    default:
      return null;
  }
}

/** A tile's icon as the screen may show it: inline `data:image/`, or one of
 *  a plugin's images on the app (the board hands out an icon on the web as
 *  one of its own: a framed screen asks the host for it, `host.image`).
 *  Anything else is no icon. */
function iconSrc(icon) {
  if (typeof icon !== 'string') return null;
  return /^data:image\//i.test(icon) || /^\/api\/v1\/plugins\/[^/?#]+\/images\/[^?#]+$/.test(icon) ? icon : null;
}

function safeHref(url) {
  if (typeof url !== 'string') return null;
  const trimmed = url.trim();
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return null;
}

class PalantarrDashboard extends HTMLElement {
  constructor() {
    super();
    this._query = '';
    this._statusFilter = 'all';
    this._editing = false;
    this._data = null;
    // Plugin names by id, for what the board names by id.
    this._names = {};
    // The editor's first box gets focus once drawn (Add a service).
    this._focusName = false;
    this._nameInput = null;
    // What the editor last said of a save or delete ({ tile, group }),
    // shown once in the editor drawn after it.
    this._said = null;
  }

  connectedCallback() {
    el = this.palantarr.el;
    this.load();
  }

  async load() {
    const host = this.palantarr;
    if (!this._data) {
      this.replaceChildren(el('div', { class: 'muted', text: 'Loading services…' }));
    }
    try {
      const [board, names] = await Promise.all([host.call('GET', 'board'), this.names()]);
      this._data = board;
      this._names = names;
      this.render();
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load services", e, () => this.load()));
    }
  }

  /** The plugins' names by id; none (ids stand in) when they can't be read. */
  async names() {
    try {
      return await this.palantarr.pluginNames();
    } catch (e) {
      console.error("Couldn't read the plugins' names:", e);
      return {};
    }
  }

  name(id) {
    return this._names[id] || id;
  }

  /** What didn't answer, and who isn't set up yet (the shared notice); the
   *  server failing to ask for tiles at all, with a Retry. */
  failureNotices(data) {
    const failures = data.failures || [];
    const broker = failures.filter((f) => f.plugin === BROKER);
    return [
      ...broker.map((f) => el('div', { class: 'notice' }, [
        `Couldn't ask for tiles: ${f.error} `,
        el('button', { type: 'button', class: 'btn btn-xs', text: 'Retry', onclick: () => this.load() }),
      ])),
      this.palantarr.unanswered(failures.filter((f) => f.plugin !== BROKER), (id) => this.name(id)),
    ].filter(Boolean);
  }

  /** No tiles at all: an admin's way to add one, and which plugins add
   *  them (or a way to find one); anyone else is told who adds them. */
  emptyBoard(data) {
    if (!data.is_admin) {
      return el('div', { class: 'muted db-empty', text: 'No services yet: an admin adds them.' });
    }
    const sources = data.sources || [];
    const from = sources.length
      ? el('div', { class: 'muted text-sm', text: `Plugins that add tiles: ${sources.map((s) => this.name(s.plugin)).join(', ')}.` })
      : el('div', { class: 'muted text-sm' }, [
          'No plugin that adds tiles is installed. ',
          el('button', { type: 'button', class: 'btn btn-xs', text: 'Find one', onclick: () => this.palantarr.navigate('#plugins') }),
        ]);
    return el('div', { class: 'db-empty' }, [
      el('div', { text: 'No services yet.' }),
      el('button', {
        type: 'button',
        class: 'btn btn-primary btn-xs',
        text: 'Add a service',
        onclick: () => {
          this._editing = true;
          this._focusName = true;
          this.render();
        },
      }),
      from,
    ]);
  }

  render() {
    const data = this._data || { title: null, groups: [], failures: [], sources: [], is_admin: false };
    const q = this._query.trim().toLowerCase();
    const sf = this._statusFilter;

    const root = el('div', { class: 'db-root' });

    // Header + controls bar
    const searchIn = el('input', {
      type: 'search',
      class: 'field-input db-search',
      placeholder: 'Filter services, groups, descriptions…',
      value: this._query,
      oninput: (ev) => {
        this._query = ev.target.value;
        this.render();
      },
    });

    const filterBtn = (key, label) =>
      el('button', {
        type: 'button',
        class: `btn btn-xs${sf === key ? ' btn-primary' : ''}`,
        text: label,
        onclick: () => {
          this._statusFilter = key;
          this.render();
        },
      });

    const rightControls = [
      filterBtn('all', 'All'),
      filterBtn('up', 'Up'),
      filterBtn('issues', 'Issues'),
      el('button', {
        type: 'button',
        class: 'btn btn-xs',
        text: 'Refresh',
        onclick: () => this.load(),
      }),
    ];

    if (data.is_admin) {
      rightControls.push(
        el('button', {
          type: 'button',
          class: `btn btn-xs${this._editing ? ' btn-primary' : ''}`,
          text: this._editing ? 'Close editor' : 'Edit tiles',
          onclick: () => {
            this._editing = !this._editing;
            this.render();
          },
        })
      );
    }

    root.append(
      el('div', { class: 'flex items-center justify-between gap-12 flex-wrap' }, [
        el('div', {}, [
          data.title ? el('h2', { class: 'db-title', text: data.title }) : null,
          el('div', {
            class: 'muted text-sm mt-2',
            text: `${data.total_tiles || 0} service${data.total_tiles === 1 ? '' : 's'} across ${(data.groups || []).length} group${(data.groups || []).length === 1 ? '' : 's'}`,
          }),
        ]),
        el('div', { class: 'flex items-center gap-8 flex-wrap flex-1 justify-end' }, [
          searchIn,
          ...rightControls,
        ]),
      ])
    );

    // Partial provider failures (Principle 3: never fail the page)
    root.append(...this.failureNotices(data));

    // Inline admin editor drawer
    if (data.is_admin && this._editing) {
      root.append(this.renderAdminDrawer(data));
    }

    // Grouped tile grid
    let renderedCount = 0;
    for (const group of data.groups || []) {
      const tiles = (group.tiles || []).filter((t) => {
        if (sf === 'up' && t.status !== 'up') return false;
        if (sf === 'issues' && t.status !== 'degraded' && t.status !== 'down') return false;
        if (!q) return true;
        const hay = `${group.name} ${t.name} ${t.description || ''} ${t.source || ''} ${t.url || ''}`.toLowerCase();
        return hay.includes(q);
      });
      if (tiles.length === 0) continue;
      renderedCount += tiles.length;

      const grid = el(
        'div',
        { class: 'db-grid' },
        tiles.map((t) => this.renderTile(t))
      );

      root.append(
        el('section', { class: 'flex flex-col gap-8' }, [
          el('div', { class: 'flex items-baseline gap-8' }, [
            el('h3', { class: 'db-group', text: group.name }),
            group.description
              ? el('span', { class: 'muted text-sm', text: group.description })
              : null,
          ]),
          grid,
        ])
      );
    }

    if (renderedCount === 0) {
      root.append(
        (data.total_tiles || 0) === 0
          ? this.emptyBoard(data)
          : el('div', { class: 'muted db-empty', text: 'No services match your current filter.' })
      );
    }

    this.replaceChildren(el('style', { text: STYLE }), root);
    if (this._focusName && this._nameInput) this._nameInput.focus();
    this._focusName = false;
  }

  renderTile(tile) {
    const href = safeHref(tile.url);
    const st = statusMeta(tile.status);
    const tag = href ? 'a' : 'div';
    const attrs = { class: 'db-tile' };
    if (href) {
      attrs.href = href;
      attrs.target = '_blank';
      attrs.rel = 'noopener noreferrer';
    }

    const headerLeft = el('div', { class: 'flex items-center gap-8 min-w-0' }, [
      this.renderIcon(tile),
      el('span', { class: 'db-name', text: tile.name }),
    ]);

    const badges = el('div', { class: 'flex items-center gap-6 shrink-0' });
    if (st) {
      badges.append(
        el('span', {
          title: tile.status_text || st.label,
          class: 'db-badge',
          style: `color:${st.color}`,
        }, [
          el('span', { class: 'db-dot', style: `background:${st.color}` }),
          el('span', { text: st.label }),
        ])
      );
    }

    const body = [
      el('div', { class: 'flex items-center justify-between gap-8' }, [headerLeft, badges]),
    ];

    if (tile.description) {
      body.push(
        el('div', {
          class: 'muted db-desc',
          text: tile.description,
        })
      );
    }

    if (Array.isArray(tile.stats) && tile.stats.length > 0) {
      body.push(
        el(
          'div',
          { class: 'flex flex-wrap gap-6' },
          tile.stats.slice(0, 4).map((s) =>
            el('span', {
              class: 'db-stat',
              text: `${s.label}: ${s.value}`,
            })
          )
        )
      );
    }

    const footer = el('div', { class: 'db-footer' });
    footer.append(el('span', { text: tile.source || 'service' }));

    if (tile.admin_preview) {
      footer.append(
        el('span', {
          class: 'db-preview',
          text: `Admin preview (${(tile.allowed_groups || []).join(', ')})`,
        })
      );
    } else if (Array.isArray(tile.allowed_groups) && tile.allowed_groups.length > 0 && this._data && this._data.is_admin) {
      footer.append(el('span', { text: `Groups: ${tile.allowed_groups.join(', ')}` }));
    }
    body.push(footer);

    return el(tag, attrs, body);
  }

  /** The tile's icon, or its initial: in its place when the icon fails. */
  renderIcon(tile) {
    const initial = () => el('span', { class: 'db-letter', text: (tile.name || '?').slice(0, 1).toUpperCase() });
    return this.palantarr.picture(iconSrc(tile.icon), { of: tile.name, class: 'db-icon', instead: initial });
  }

  renderAdminDrawer(data) {
    const host = this.palantarr;
    const said = this._said || {};
    this._said = null;
    const tileStatus = el('span', { class: 'muted text-sm', text: said.tile || '' });
    let editingTileId = '';

    const nameIn = el('input', { class: 'field-input', placeholder: 'Service name (e.g. Media server)' });
    this._nameInput = nameIn;
    const groupIn = el('input', { class: 'field-input', placeholder: 'Group (e.g. Media)', value: 'Services' });
    const urlIn = el('input', { class: 'field-input', type: 'url', placeholder: 'https://service.example' });
    const descIn = el('input', { class: 'field-input', placeholder: 'Short description (optional)' });
    const iconIn = el('input', { class: 'field-input', placeholder: 'Icon URL (optional)' });
    const orderIn = el('input', { class: 'field-input', type: 'number', placeholder: 'Sort order (optional)' });
    const groupsIn = el('input', { class: 'field-input', placeholder: 'Allowed groups (comma-separated, blank = all)' });
    const pingBox = el('input', { type: 'checkbox' });

    const clearTileForm = () => {
      editingTileId = '';
      nameIn.value = '';
      groupIn.value = 'Services';
      urlIn.value = '';
      descIn.value = '';
      iconIn.value = '';
      orderIn.value = '';
      groupsIn.value = '';
      pingBox.checked = false;
      addBtn.textContent = 'Save tile';
    };

    const addBtn = el('button', {
      type: 'button',
      class: 'btn btn-primary btn-xs',
      text: 'Save tile',
      onclick: async () => {
        tileStatus.textContent = 'Saving…';
        try {
          const parsedOrder = orderIn.value.trim() === '' ? null : Number(orderIn.value);
          await host.call('POST', 'tiles', {
            body: {
              id: editingTileId,
              name: nameIn.value,
              group: groupIn.value || 'Services',
              url: urlIn.value || null,
              description: descIn.value || null,
              icon: iconIn.value || null,
              order: Number.isFinite(parsedOrder) ? parsedOrder : null,
              allowed_groups: groupsIn.value
                .split(',')
                .map((s) => s.trim())
                .filter(Boolean),
              ping: !!pingBox.checked,
            },
          });
          clearTileForm();
          this._said = { tile: 'Saved.' };
          await this.load();
        } catch (e) {
          tileStatus.textContent = `Save failed: ${e.message}`;
        }
      },
    });

    const manualList = el(
      'div',
      { class: 'flex flex-col gap-6 mt-4' },
      (data.manual_tiles || []).map((t) =>
        el('div', { class: 'db-row' }, [
          el('span', { text: `${t.group} / ${t.name}${t.url ? ` (${t.url})` : ''}` }),
          el('div', { class: 'flex gap-6' }, [
            el('button', {
              type: 'button',
              class: 'btn btn-xs',
              text: 'Edit',
              onclick: () => {
                editingTileId = t.id || '';
                nameIn.value = t.name || '';
                groupIn.value = t.group || 'Services';
                urlIn.value = t.url || '';
                descIn.value = t.description || '';
                iconIn.value = t.icon || '';
                orderIn.value = t.order != null ? String(t.order) : '';
                groupsIn.value = Array.isArray(t.allowed_groups) ? t.allowed_groups.join(', ') : '';
                pingBox.checked = !!t.ping;
                addBtn.textContent = 'Update tile';
                tileStatus.textContent = `Editing "${t.name}"`;
              },
            }),
            el('button', {
              type: 'button',
              class: 'btn btn-xs',
              text: 'Delete',
              onclick: async () => {
                tileStatus.textContent = 'Deleting…';
                try {
                  await host.call('POST', 'tiles/delete', { body: { id: t.id } });
                  this._said = { tile: 'Deleted.' };
                  await this.load();
                } catch (e) {
                  tileStatus.textContent = `Delete failed: ${e.message}`;
                }
              },
            }),
          ]),
        ])
      )
    );

    // Custom groups CRUD section
    const grpStatus = el('span', { class: 'muted text-sm', text: said.group || '' });
    let editingGroupId = '';
    const grpNameIn = el('input', { class: 'field-input', placeholder: 'Group name (e.g. Media)' });
    const grpOrderIn = el('input', { class: 'field-input', type: 'number', placeholder: 'Order (e.g. 1)', value: '10' });
    const grpDescIn = el('input', { class: 'field-input', placeholder: 'Group description (optional)' });

    const saveGrpBtn = el('button', {
      type: 'button',
      class: 'btn btn-primary btn-xs',
      text: 'Save group',
      onclick: async () => {
        grpStatus.textContent = 'Saving…';
        try {
          await host.call('POST', 'groups', {
            body: {
              id: editingGroupId,
              name: grpNameIn.value,
              order: Number(grpOrderIn.value) || 0,
              description: grpDescIn.value.trim() || null,
            },
          });
          editingGroupId = '';
          grpNameIn.value = '';
          grpOrderIn.value = '10';
          grpDescIn.value = '';
          saveGrpBtn.textContent = 'Save group';
          this._said = { group: 'Group saved.' };
          await this.load();
        } catch (e) {
          grpStatus.textContent = `Save failed: ${e.message}`;
        }
      },
    });

    const groupsList = el(
      'div',
      { class: 'flex flex-col gap-6 mt-4' },
      (data.manual_groups || []).map((g) =>
        el('div', { class: 'db-row' }, [
          el('span', { text: `#${g.order} ${g.name}${g.description ? ` — ${g.description}` : ''}` }),
          el('div', { class: 'flex gap-6' }, [
            el('button', {
              type: 'button',
              class: 'btn btn-xs',
              text: 'Edit',
              onclick: () => {
                editingGroupId = g.id || '';
                grpNameIn.value = g.name || '';
                grpOrderIn.value = String(g.order ?? 0);
                grpDescIn.value = g.description || '';
                saveGrpBtn.textContent = 'Update group';
                grpStatus.textContent = `Editing "${g.name}"`;
              },
            }),
            el('button', {
              type: 'button',
              class: 'btn btn-xs',
              text: 'Delete',
              onclick: async () => {
                grpStatus.textContent = 'Deleting…';
                try {
                  await host.call('POST', 'groups/delete', { body: { id: g.id } });
                  this._said = { group: 'Group deleted.' };
                  await this.load();
                } catch (e) {
                  grpStatus.textContent = `Delete failed: ${e.message}`;
                }
              },
            }),
          ]),
        ])
      )
    );

    return el('div', { class: 'db-drawer' }, [
      el('div', { class: 'flex flex-col gap-8' }, [
        el('div', { class: 'text-strong text-lg', text: 'Manage manual tiles' }),
        el('div', { class: 'db-fields' }, [
          nameIn,
          groupIn,
          urlIn,
          descIn,
          iconIn,
          orderIn,
          groupsIn,
        ]),
        el('div', { class: 'flex items-center gap-10 flex-wrap' }, [
          el('label', { class: 'inline-flex items-center gap-6 text-sm' }, [
            pingBox,
            el('span', { text: 'Live HTTP status ping' }),
          ]),
          addBtn,
          el('button', { type: 'button', class: 'btn btn-xs', text: 'Clear', onclick: clearTileForm }),
          tileStatus,
        ]),
        manualList,
      ]),
      el('div', { class: 'db-section' }, [
        el('div', { class: 'text-strong text-lg', text: 'Manage tile groups' }),
        el('div', { class: 'db-fields' }, [
          grpNameIn,
          grpOrderIn,
          grpDescIn,
        ]),
        el('div', { class: 'flex items-center gap-10 flex-wrap' }, [saveGrpBtn, grpStatus]),
        groupsList,
      ]),
    ]);
  }
}

if (!customElements.get('palantarr-dashboard')) {
  customElements.define('palantarr-dashboard', PalantarrDashboard);
}
