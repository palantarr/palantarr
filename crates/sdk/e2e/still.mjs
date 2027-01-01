// A picture of the page for a plugin's listing: whole, or what matters of one
// that's mostly empty or runs on below, without the sidebar. It never ends
// within a row.

/** How much of a picture's height is kept, of its `width` x `height` RGBA
 *  `data` right of `left`. What's shown ends in its top half: that, and a
 *  margin. It runs on below: to where its last whole row ends, which is the
 *  tallest gap in its lower half (one within a row is shorter), if there is
 *  one. Otherwise all of it. Run in a page too, so it names nothing outside. */
export function keptHeight({ data, width, height }, left) {
  // The page's own colour: its content is set in from its edge.
  const blank = ((height - 1) * width + left + 2) * 4;
  const drawn = (at) => [0, 1, 2].some((c) => Math.abs(data[at + c] - data[blank + c]) > 6);
  const empty = (y) => {
    for (let x = left; x < width; x += 1) if (drawn((y * width + x) * 4)) return false;
    return true;
  };
  let end = height;
  while (end > 0 && empty(end - 1)) end -= 1;
  if (end <= height / 2) return Math.min(height, end + 32);
  if (end < height) return height;
  let tallest = 0;
  let kept = height;
  for (let y = height - 1, gap = 0; y >= height / 2; y -= 1) {
    gap = empty(y) ? gap + 1 : 0;
    if (gap > tallest) [tallest, kept] = [gap, y + gap];
  }
  return kept;
}

/** The tallest the shell makes a plugin's frame (web/lib/frame.js). */
const TALLEST = 4000;

/** Waits until each plugin's frame on `page` has the height of what's in it:
 *  it's told as that changes, and until then its last row is cut off. */
export async function grown(page) {
  for (const frame of page.frames().filter((f) => f !== page.mainFrame())) {
    let has;
    let needs;
    for (let tries = 0; ; tries += 1) {
      try {
        has = await (await frame.frameElement()).evaluate((el) => (el.matches('.plugin-frame') ? el.style.height : null));
        needs = `${Math.min(TALLEST, await frame.evaluate(() => Math.ceil(document.body.getBoundingClientRect().height)))}px`;
      } catch (e) {
        if (frame.isDetached?.()) break;
        throw e;
      }
      if (has === null || has === needs) break;
      if (tries === 100) throw new Error(`a plugin's frame stays ${has} high around what's ${needs}`);
      await page.waitForTimeout(100);
    }
  }
}

/** What `keptHeight` says of the PNG `png`, read in a blank page of `page`'s. */
async function heightOf(page, png, left) {
  const blank = await page.context().newPage();
  try {
    return await blank.evaluate(`(async () => {
      const image = await createImageBitmap(await (await fetch('data:image/png;base64,${png.toString('base64')}')).blob());
      const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height }).getContext('2d');
      canvas.drawImage(image, 0, 0);
      return (${keptHeight})(canvas.getImageData(0, 0, image.width, image.height), ${left});
    })()`);
  } finally {
    await blank.close();
  }
}

/** Writes `page`'s picture to `path`. */
export async function still(page, path) {
  await grown(page);
  const { width, height } = page.viewportSize();
  const main = page.locator('main');
  const x = Math.ceil((await main.boundingBox()).x);
  // Something open over the page (a reader, a player) is shown whole.
  const covered = await main.evaluate((el, at) => !el.contains(document.elementFromPoint(...at)), [x + 2, height - 2]);
  const kept = covered ? height : await heightOf(page, await page.screenshot(), x);
  await page.screenshot({ path, ...(kept < height && { clip: { x, y: 0, width: width - x, height: kept } }) });
}
