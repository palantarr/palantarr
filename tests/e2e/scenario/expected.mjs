// What there's to be, kept from one step of a scenario to the next (each a
// run of its own): `titles` by their names, and whatever else it needs.
import { readFile, writeFile } from 'node:fs/promises';

/** What's kept in the folder `results`. */
export function expectedIn(results) {
  const file = `${results}/expected.json`;
  const expected = async () => JSON.parse(await readFile(file, 'utf8'));
  const nowExpected = (all) => writeFile(file, `${JSON.stringify(all, null, 2)}\n`);
  /** `names` are among the titles there from now on. */
  const nowExpecting = async (...names) => {
    const all = await expected();
    await nowExpected({ ...all, titles: [...all.titles, ...names] });
  };
  return { expected, nowExpected, nowExpecting };
}
