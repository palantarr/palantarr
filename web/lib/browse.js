// A library split by the field its media type is browsed by (`browse_by`):
// what the sidebar lists under it, and the user's choice, for each library,
// of whether it does (their setting `sidebar_browse`, `{ <type>: false }`).

/** How many values are listed before all are asked for. */
export const LISTED = 10;

/** The field media type `t` is browsed by, or null: it names none it has. */
export const browseField = (t) => (t && t.browse_by && (t.fields || []).find((f) => f.id === t.browse_by)) || null;

/** Whether the user has `type`'s values listed: unless they turned it off. */
export const browseShown = (choices, type) => !choices || choices[type] !== false;

/** `choices` with `type`'s values listed or not: only what's off is kept. */
export function withBrowse(choices, type, shown) {
  const { [type]: _, ...rest } = choices && typeof choices === 'object' ? choices : {};
  return shown ? rest : { ...rest, [type]: false };
}

/** The links to list under media type `t` of view `v` for `browse`, the
 *  library summary's values of its field: one for each of the most common, or
 *  of all with `every`, by name, as the field's options label and draw it;
 *  then, after all of them, one to the library grouped by the field where the
 *  summary left some out. `[{ href, label, title, icon, total }]`; none,
 *  unless `browse` is of the field it's browsed by now. */
export function browseLinks(v, t, browse, every = false) {
  const field = browseField(t);
  if (!field || !browse || browse.field !== field.id) return [];
  const href = (more) => `#view?${new URLSearchParams({ plugin: v.plugin, id: v.id, type: t.id, ...more })}`;
  const options = new Map((field.options || []).map((o) => [String(o.value).toLowerCase(), o]));
  const links = (every ? browse.values : browse.values.slice(0, LISTED)).map(({ value, total }) => {
    const option = options.get(value.toLowerCase()) || {};
    const label = option.label || value;
    return { href: href({ [`filter.${field.id}`]: value }), label, title: `${t.name}: ${label}`, icon: option.icon || null, total };
  });
  links.sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true, sensitivity: 'base' }));
  if (every && browse.more) {
    links.push({ href: href({ group: field.id }), label: `${browse.more.toLocaleString()} more…`, title: `${t.name}, grouped by ${field.label}`, icon: null, total: null });
  }
  return links;
}

/** What the button after `browse`'s links says: to list every value, or with
 *  `every` listed, the most common alone. Null: they all are already. */
export function browseToggle(browse, every) {
  if (!browse || browse.values.length <= LISTED) return null;
  return every ? 'Show less' : `All ${(browse.values.length + browse.more).toLocaleString()}…`;
}
