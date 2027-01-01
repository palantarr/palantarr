// How much of a listing's picture is kept.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { grown, keptHeight } from '../../../crates/sdk/e2e/still.mjs';

/** A picture 100 wide and 400 high, drawn on at the points `at`. */
const picture = (...at) => {
  const data = new Uint8ClampedArray(100 * 400 * 4).fill(16);
  for (const [x, y] of at) data.fill(200, (y * 100 + x) * 4, (y * 100 + x) * 4 + 3);
  return { data, width: 100, height: 400 };
};

test("a page that's mostly empty is kept to where it ends, and a margin", () => {
  assert.equal(keptHeight(picture([50, 10], [90, 119]), 20), 152);
});

test('one filled past its middle is whole', () => {
  assert.equal(keptHeight(picture([50, 10], [50, 300]), 20), 400);
});

test("the sidebar doesn't count as filled", () => {
  assert.equal(keptHeight(picture([5, 390], [50, 99]), 20), 132);
});

/** Points down the picture from `top` to `bottom`. */
const drawn = (top, bottom) => Array.from({ length: bottom - top }, (_, n) => [50, top + n]);

test('one that runs on below ends between its rows, not within one', () => {
  // Each row a cover, and its title a little under it; the last is cut off.
  const rows = [...drawn(100, 200), ...drawn(206, 216), ...drawn(236, 336), ...drawn(342, 352), ...drawn(372, 400)];
  assert.equal(keptHeight(picture(...rows), 20), 372);
});

test('one that runs on with nothing between its rows is whole', () => {
  assert.equal(keptHeight(picture(...drawn(100, 400)), 20), 400);
});

/** A page with a plugin's frame, its height the next of `heights` each time
 *  it's looked at, around content 900 high. */
const framed = (...heights) => {
  const element = { evaluate: async () => (heights.length > 1 ? heights.shift() : heights[0]) };
  const main = {};
  return {
    left: heights,
    mainFrame: () => main,
    frames: () => [main, { frameElement: async () => element, evaluate: async () => 900 }],
    waitForTimeout: async () => {},
  };
};

test("a plugin's frame is waited for until it has its content's height", async () => {
  const page = framed('24px', '320px', '900px');
  await grown(page);
  assert.deepEqual(page.left, ['900px']);
});

test('one that never has it is no picture', async () => {
  await assert.rejects(grown(framed('320px')), /320px.*900px/);
});
