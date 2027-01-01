// A game's start in the emulator, with games made up here (games.mjs): each
// shape a game comes in runs, and each way a start goes wrong is said, with a
// Retry that plays it once it's put right.
import { test, expect, needsPlugin, running } from '@palantarr/e2e';

import { GAME_FILE, approveCores, launch } from './emulator.selectors.mjs';
import { blankBin, blankChd, blankSaturnBin, blankDisk, blankGameBoy, cueOf, zipOf } from './games.mjs';

const APP = '**/api/v1/plugins/emulatorjs-integration/app/';

test.beforeEach(async ({ page }) => {
  await needsPlugin(page, 'emulatorjs-integration');
  await approveCores(page);
});

// --- Starts that work ---

const SHAPES = [
  { name: 'one file', files: { 'Blank.gb': blankGameBoy() } },
  { name: 'a zip', files: { 'Blank.zip': zipOf('Blank.gb', blankGameBoy()) } },
  { name: 'a .cue with its .bin', platform: 'ps1', files: { 'Made up.cue': cueOf('Made up.bin'), 'Made up.bin': blankBin('ONE') } },
  { name: 'a .chd', platform: 'ps1', files: { 'Made up.chd': blankChd('ONE') } },
  {
    name: 'an .m3u of two discs',
    platform: 'ps1',
    files: { 'Made up.m3u': Buffer.from('One.chd\nTwo.chd\n'), 'One.chd': blankChd('ONE'), 'Two.chd': blankChd('TWO') },
    discs: ['One.chd', 'Two.chd'],
  },
  { name: 'two discs with no list of them', platform: 'ps1', files: { 'One.chd': blankChd('ONE'), 'Two.chd': blankChd('TWO') }, discs: ['Two.chd'] },
  {
    name: 'two discs of a console whose core goes on without one',
    platform: 'saturn',
    files: { 'One.cue': cueOf('One.bin', 1), 'One.bin': blankSaturnBin('ONE'), 'Two.cue': cueOf('Two.bin', 1), 'Two.bin': blankSaturnBin('TWO') },
    discs: ['Two.cue'],
  },
  { name: 'two disks', platform: 'c64', files: { 'One.d64': blankDisk(), 'Two.d64': blankDisk() }, discs: ['Two.d64'] },
];

for (const { name, ...game } of SHAPES) {
  test(`a game kept as ${name} runs${game.discs ? ', and its second can be chosen' : ''}`, async ({ page }) => {
    test.slow();
    const { frame, canvas, said, disks, disk } = await launch(page, game);
    await running(frame);
    await expect(said).toHaveCount(0);
    if (!game.discs) return;
    await canvas.hover();
    await disks.click();
    await expect(disk('One')).toHaveClass(/ejs_option_row_selected/);
    await disk('Two').click();
    await expect(disk('Two')).toHaveClass(/ejs_option_row_selected/);
    await expect(disk('One')).not.toHaveClass(/ejs_option_row_selected/);
  });
}

// --- Starts that go wrong ---

/** The game's file answered by `answer(route)`, until it's put right. */
const fileIs = (answer) => ({
  fault: (page) => page.route(GAME_FILE, answer),
  mend: (page) => page.unroute(GAME_FILE, answer),
});
const status = (code) => fileIs((route) => route.fulfill({ status: code, headers: { 'access-control-allow-origin': '*' }, body: '' }));
const holding = (body) => fileIs((route) => route.fulfill({ headers: { 'access-control-allow-origin': '*' }, body }));

/** `chd` as the program making it leaves it, stopped before its end: without
 *  where its map is. */
const unfinished = (chd) => chd.fill(0, 40, 48);

/** The plugin's own answer at `path`, changed by `change`, until it's put right. */
function appSays(path, change) {
  const answer = async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: change(await response.json()) });
  };
  return { fault: (page) => page.route(APP + path, answer), mend: (page) => page.unroute(APP + path, answer) };
}

/** `broken` (a function, as text) in place of the core's own program, until
 *  it's put right. The first set is the program; the next, the viewer's. */
const coreIs = (broken) => ({
  fault: (page) => page.addInitScript(`{
    let is;
    window.coreIsBroken = true;
    Object.defineProperty(window, 'EJS_Runtime', { get: () => is, set: (to) => { is = window.coreIsBroken && !is ? ${broken} : to; } });
  }`),
  mend: (page, frame) => frame.locator('body').evaluate(() => { window.coreIsBroken = false; }),
});

const FAULTS = [
  {
    name: "the emulator's cores aren't approved",
    says: /Could not launch emulator: an admin hasn't approved them/,
    ...appSays('core/**', () => ({ held: false, fetching: false, failed: "an admin hasn't approved them" })),
  },
  { name: "its file isn't there", says: /The game didn't start \(Network Error\): the server answered HTTP 404/, ...status(404) },
  { name: 'its file is refused', says: /The game didn't start \(Network Error\): the server answered HTTP 403/, ...status(403) },
  { name: 'its request is blocked before it goes', says: /the server couldn't be reached for the game's file/, ...fileIs((route) => route.abort('blockedbyclient')) },
  { name: 'its file never arrives', says: /Download Game Data: no progress for \d+ s/, ...fileIs(() => {}) },
  { name: 'its file is cut short', says: /its core didn't take Blank\.gb.*: it gave no reason: the file may be incomplete/, ...holding(blankGameBoy().subarray(0, 200)) },
  { name: 'its disc is cut short', says: /its core didn't take Made up\.chd.*invalid CD image/, platform: 'ps1', files: { 'Made up.chd': blankChd('ONE') }, ...holding(blankChd('ONE').subarray(0, 300)) },
  {
    name: 'its disc was never finished',
    says: /This game can't be opened: Made up\.chd: it isn't finished/,
    platform: 'ps1',
    files: { 'Made up.chd': blankChd('ONE') },
    ...holding(unfinished(blankChd('ONE'))),
  },
  {
    name: "its sheet's disc isn't there",
    says: /Made up\.cue names Gone\.bin, which isn't among this game's files/,
    platform: 'ps1',
    files: { 'Made up.cue': cueOf('Made up.bin'), 'Made up.bin': blankBin('ONE') },
    ...holding(cueOf('Gone.bin')),
  },
  { name: 'its file is of another kind', says: /its core didn't take Blank\.gb.*: it gave no reason/, ...holding(Buffer.from('not a game')) },
  {
    name: 'none of its files is one the emulator opens',
    says: /This game can't be opened: none of its files is one EmulatorJS opens \(Blank\.gb\)/,
    ...appSays('game', () => null),
  },
  {
    name: "the console's own firmware isn't there",
    says: /This game can't be opened: it needs the console's own firmware/,
    ...appSays('game', (picked) => ({ ...picked, firmware: { files: [], missing: "it needs the console's own firmware" } })),
  },
  { name: 'its core throws', says: /The game didn't start \(.+\): made up to throw/, ...coreIs("() => { throw new Error('made up to throw'); }") },
  { name: 'its core fails as it loads', says: /The game didn't start \(.+\): made up to fail/, ...coreIs("() => Promise.reject(new Error('made up to fail'))") },
  { name: 'its core never answers', says: /no progress for \d+ s/, ...coreIs('() => new Promise(() => {})') },
];

for (const { name, says, fault, mend, ...game } of FAULTS) {
  test(`a game isn't left loading when ${name}: it says so, and Retry plays it once that's put right`, async ({ page }) => {
    test.slow();
    const logged = [];
    page.on('console', (m) => { if (['error', 'warning'].includes(m.type())) logged.push(m.text()); });
    const { frame, canvas, said, retry } = await launch(page, { ...game, fault });
    await expect(said).toContainText(says, { timeout: 30_000 });
    await expect(frame.locator('[data-running]')).toHaveCount(0);
    if (/didn't start|can't/.test(await said.innerText())) await expect(canvas).toBeHidden();
    expect(logged.join('\n'), 'the console has it too').toMatch(/\[emulatorjs-integration\]|The game didn't start/);

    await mend(page, frame);
    // The browser drops a press on a frame that has only just appeared.
    await expect(async () => {
      await retry.click();
      await expect(said).toHaveCount(0, { timeout: 1000 });
    }).toPass();
    await running(frame);
    await expect(said).toHaveCount(0);
  });
}
