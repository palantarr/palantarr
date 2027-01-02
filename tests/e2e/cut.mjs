// What's cut off on a page: a button, link or field its container doesn't
// show whole, or a list's words nothing opens to tell, in the app or in a
// plugin's frame.
//
//   cutOff(page)     each, by name, as of now: [] when all are whole
//   cutAtSizes(page) those still cut once it has settled at a desktop's, a
//                    small window's and a phone's size, each with the size
//
// A real scroll area shows what's in it by scrolling, so only a control too
// big for it is cut; text shortened on purpose (an ellipsis) isn't, but in a
// row that only says something (`.row.static`) and doesn't open (`.row-open`).

/** A line of controls: a scroll area under this high shows no control whole. */
const LINE = 24;
/** The tallest a plugin's frame is made (web/lib/frame.js). */
const TALLEST = 4000;

/** Run in a page or a frame. `sized`: the frame is as tall as its content
 *  says, so nothing in it is to be scrolled to. */
function find({ line, sized }) {
  const name = (el) => {
    const said = (el.getAttribute('aria-label') || el.innerText || el.placeholder || el.title || el.value || '').trim().replace(/\s+/g, ' ').slice(0, 40);
    return `${el.tagName.toLowerCase()} "${said}"`;
  };
  const of = (el) => `${el.tagName.toLowerCase()}${el.classList.length ? `.${[...el.classList].join('.')}` : ''}`;
  const shortened = (el) => {
    for (let e = el; e && e !== document.body; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.textOverflow === 'ellipsis' || s.webkitLineClamp !== 'none') return true;
      if (s.display !== 'inline') break;
    }
    return false;
  };
  const root = document.documentElement;
  const window_ = { top: 0, left: 0, right: root.clientWidth, bottom: innerHeight };
  const found = [];
  const past = (r, box) => ({ down: Math.max(box.top - r.top, r.bottom - box.bottom), across: Math.max(box.left - r.left, r.right - box.right) });

  for (const el of document.querySelectorAll('button, a[href], input, select, textarea, summary, [role="button"]')) {
    if (!el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) continue;
    const r = el.getBoundingClientRect();
    // Nothing drawn, or kept for a screen reader alone.
    if (r.width < 2 || r.height < 2) continue;
    const say = (by, why) => found.push(`${name(el)} is cut ${why} by ${by}`);
    let position = getComputedStyle(el).position;
    let [down, across, said] = [true, true, false];
    for (let a = el.parentElement; a && a !== document.body && position !== 'fixed' && !said; a = a.parentElement) {
      const s = getComputedStyle(a);
      if (position === 'absolute' && s.position === 'static' && s.transform === 'none') continue;
      position = s.position;
      if (s.display === 'contents' || s.display === 'inline') continue;
      const b = a.getBoundingClientRect();
      const box = { top: b.top + a.clientTop, left: b.left + a.clientLeft };
      box.bottom = box.top + a.clientHeight;
      box.right = box.left + a.clientWidth;
      const over = past(r, box);
      const scrolls = (o) => o === 'auto' || o === 'scroll';
      if (down && s.overflowY !== 'visible') {
        if (scrolls(s.overflowY)) {
          down = false;
          if (a.scrollHeight > a.clientHeight + 1 && (a.clientHeight < line || r.height > a.clientHeight + 1)) { say(of(a), 'in height'); said = true; }
        } else if (over.down > 1 && !shortened(el)) { say(of(a), `${Math.round(over.down)}px in height`); said = true; }
      }
      if (across && !said && s.overflowX !== 'visible') {
        if (scrolls(s.overflowX)) across = false;
        else if (over.across > 1 && !shortened(el)) { say(of(a), `${Math.round(over.across)}px across`); said = true; }
      }
    }
    if (said) continue;
    // The window (a frame's, its own height): off it altogether is put away
    // (a phone's drawer), partly off it is cut.
    const over = past(r, window_);
    const away = r.right <= 0 || r.left >= window_.right || r.bottom <= 0;
    if (across && over.across > 1 && !away) say('the window', `${Math.round(over.across)}px across`);
    else if (sized && down && over.down > 1) say('its frame', `${Math.round(over.down)}px in height`);
  }
  for (const el of document.querySelectorAll('.row.static > :is(.row-title, .row-sub)')) {
    const opens = el.parentElement.querySelector(':scope > .row-open');
    if (!opens && el.checkVisibility() && el.scrollWidth > el.clientWidth + 1) found.push(`${name(el)} hides words, in a row that doesn't open`);
  }
  return found;
}

/** What's cut off on `page` now, each named with where it is. */
export async function cutOff(page) {
  const found = [];
  for (const frame of page.frames()) {
    const holder = frame === page.mainFrame() ? null : await frame.frameElement().catch(() => null);
    if (holder && !await holder.isVisible().catch(() => false)) continue;
    // As tall as its screen told, not by the page's own rules; past the most
    // a frame is given (lib/frame.js), it scrolls.
    const sized = !!holder && await holder.evaluate((f, most) => {
      const told = parseFloat(f.style.height);
      return told < most && Math.abs(f.getBoundingClientRect().height - told) < 1;
    }, TALLEST);
    const title = holder && await holder.getAttribute('title');
    const here = await frame.evaluate(find, { line: LINE, sized }).catch(() => []);
    found.push(...here.map((what) => (title ? `${title}: ${what}` : what)));
  }
  return [...new Set(found)];
}

/** The sizes a page is held to, a desktop's first. */
export const SIZES = [{ width: 1920, height: 1080 }, { width: 1024, height: 768 }, { width: 375, height: 812 }];
/** A page is asked again this often, and this many times at most, while what's cut changes. */
const AGAIN_MS = 500;
const TRIES = 20;

/** Resolves once what moves on `page` has come to rest (a menu sliding
 *  away): a slow browser draws it at one place for longer than AGAIN_MS. What
 *  moves without end is left to. */
const atRest = (page) => page.evaluate(() => Promise.allSettled(document.getAnimations()
  .filter((a) => a.playState === 'running' && Number.isFinite(a.effect?.getComputedTiming().endTime))
  .map((a) => a.finished)).then(() => {}));

/** What's cut off on `page` at each of `sizes`, as `<width>x<height>: …`,
 *  once it's the same twice running; left at the first. */
export async function cutAtSizes(page, sizes = SIZES) {
  const found = [];
  for (const size of [...sizes].reverse()) {
    await page.setViewportSize(size);
    let [cut, before] = [[], null];
    for (let n = 0; n < TRIES && cut.join() !== before; n++) {
      before = n ? cut.join() : null;
      await page.waitForTimeout(AGAIN_MS);
      await atRest(page);
      cut = await cutOff(page);
    }
    found.push(...cut.map((what) => `${size.width}x${size.height}: ${what}`));
  }
  return found;
}
