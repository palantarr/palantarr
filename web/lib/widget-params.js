// A Home widget's parameters (`WidgetParam`) as the Home editor reads them.

/** Whether a widget can be placed on a Home made automatically: none of its
 *  parameters is required with nothing to go on. */
export function placeable(fill) {
  return !(fill.parameters || []).some((p) => p.required && p.default == null);
}

/** Choices (`ParamOption`) in their groups, in the order they came:
 *  `[[group or null, [options]], ...]`. */
export function grouped(options) {
  const groups = [];
  for (const o of options || []) {
    const group = o.group ?? null;
    const last = groups[groups.length - 1];
    if (last && last[0] === group) last[1].push(o);
    else groups.push([group, [o]]);
  }
  return groups;
}

/** The buttons widget's default: links to the first few screens in the
 *  user's sidebar (`views`, as contributions list them), whichever plugins
 *  they're from. */
export function defaultButtons(views, count = 3) {
  return (views || [])
    .filter((v) => v.section === 'main' && !v.unlisted && !v.plugins_page)
    .slice(0, count)
    .map((v) => ({
      label: v.label,
      url: `#view?plugin=${encodeURIComponent(v.plugin)}&id=${encodeURIComponent(v.id)}`,
      icon: '',
      tone: 'default',
    }));
}
