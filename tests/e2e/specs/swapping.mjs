// Swaps a plugin for another of another id on a page: the server and its
// titles are the stack's own, the browser told the usual one isn't installed
// and the other is.

/** Answers `url` as the server does, changed by `change`. */
const changed = (page, url, change) => page.route(url, async (route) => {
  const response = await route.fetch();
  await route.fulfill({ response, json: change(await response.json()) });
});

/** Swaps plugin `gone` on `page` for `other`: its `id` and `name`, what it
 *  `adds` to each list of contributions, and its UI's `modules`, source by
 *  file name. What's asked of the one that's gone since, by address. */
export async function swapPlugin(page, gone, { id, name, adds, modules }) {
  const asked = [];
  await changed(page, /\/api\/v1\/contributions$/, (c) => {
    const kept = Object.fromEntries(Object.entries(c).map(([list, all]) => [
      list,
      Array.isArray(all) ? all.filter((x) => x !== gone && x.plugin !== gone) : all,
    ]));
    const added = Object.entries(adds).map(([list, more]) => [list, [...(kept[list] || []), ...more]]);
    return { ...kept, ...Object.fromEntries(added) };
  });
  await changed(page, /\/api\/v1\/plugins$/, (all) => all.map((p) => (p.id === gone ? { ...p, id, name } : p)));
  for (const [file, body] of Object.entries(modules)) {
    await page.route(`**/api/v1/plugins/${id}/ui/${file}`, (route) => route.fulfill({ contentType: 'text/plain', body }));
  }
  await page.route((url) => new RegExp(`/api/v1/(plugins|fills)/${gone}/`).test(url.pathname), (route) => {
    asked.push(route.request().url());
    return route.fulfill({ status: 404, json: { error: `no plugin ${gone}` } });
  });
  return asked;
}
