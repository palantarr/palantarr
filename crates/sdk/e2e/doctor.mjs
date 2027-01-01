// Whether the Doctor minds anything of the palantarr a page is of.

/** What the Doctor minds, each as a line; nothing while it's healthy. */
async function minded(page, path) {
  const res = await page.request.get(path);
  if (!res.ok()) return [`the Doctor answered ${res.status()}`];
  const lines = (await res.text()).trim().split('\n').map((line) => JSON.parse(line));
  const wrong = lines.filter((l) => l.id && !l.ok).map((l) => `${l.label}: ${l.message}`);
  const { health } = lines.find((l) => !l.id) || { health: 'unknown' };
  return health === 'green' || wrong.length ? wrong : [`its health is ${health}`];
}

/** Fails, with what it minds, unless the Doctor finds `page`'s palantarr
 *  healthy, asked `every` ms for as long as `within`: anew, as its checks'
 *  answers are kept a while. */
export async function healthy(page, { within = 0, every = 2000 } = {}) {
  const until = Date.now() + within;
  for (let path = '/api/v1/doctor'; ; path = '/api/v1/doctor?fresh=true') {
    const wrong = await minded(page, path);
    if (!wrong.length) return;
    if (Date.now() >= until) throw new Error(`the Doctor minds:\n  ${wrong.join('\n  ')}`);
    await new Promise((asked) => { setTimeout(asked, every); });
  }
}
