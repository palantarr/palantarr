// The default logo's blink. `assets/logo-blink.svg` blinks on a loop (its
// lids are SMIL animations); in an <img> nothing can start one, so the app
// inlines it: as shipped for "always", made a single blink it starts for
// "hover" and "click". With reduced motion asked for, it stays still.

const BLINK = '0.5s';

/** Each lid animation as one blink (open, shut, open) that waits to be begun. */
export function blinkOnDemand(svg) {
  return svg.replace(/<animate\b[^>]*>/g, (tag) => {
    const get = (name) => (tag.match(new RegExp(`\\b${name}="([^"]*)"`)) || [])[1] || '';
    const values = get('values').split(';').slice(-3).join(';');
    const splines = get('keySplines').split(';').slice(-2).join(';');
    let out = tag;
    const set = (name, value) => {
      out = new RegExp(`\\b${name}="`).test(out)
        ? out.replace(new RegExp(`\\b${name}="[^"]*"`), `${name}="${value}"`)
        : out.replace(/^<animate\b/, `<animate ${name}="${value}"`);
    };
    set('values', values);
    set('keyTimes', '0;0.5;1');
    set('keySplines', splines);
    set('dur', BLINK);
    set('repeatCount', '1');
    set('begin', 'indefinite');
    return out;
  });
}

/** Prefixes the SVG's ids, and its references to them, so an inlined copy
 * can't take another SVG's gradients or clips (or lend it its own). */
export function scopeIds(svg, prefix) {
  return svg
    .replace(/\bid="([^"]+)"/g, (_, id) => `id="${prefix}${id}"`)
    .replace(/url\(#([^)]+)\)/g, (_, id) => `url(#${prefix}${id})`)
    .replace(/href="#([^"]+)"/g, (_, id) => `href="#${prefix}${id}"`);
}

let source = null;

/**
 * The default logo as an inline <svg> that blinks per `mode` ("always",
 * "hover", "click"), or null if it can't be had (the caller keeps its <img>).
 */
export async function blinkingLogo(mode, { height, alt }) {
  source ??= fetch('assets/logo-blink.svg').then((r) => (r.ok ? r.text() : Promise.reject(new Error(r.status))));
  let text;
  try {
    text = await source;
  } catch (e) {
    console.warn("Couldn't load the logo that blinks:", e);
    source = null;
    return null;
  }
  const markup = scopeIds(mode === 'always' ? text : blinkOnDemand(text), 'brand-logo-');
  const svg = new DOMParser().parseFromString(markup, 'image/svg+xml').documentElement;
  if (svg.nodeName !== 'svg') return null;
  const [, , w, h] = (svg.getAttribute('viewBox') || '0 0 1 1').split(/\s+/).map(Number);
  svg.setAttribute('height', String(height));
  svg.setAttribute('width', String(Math.round(((height * w) / h) * 10) / 10));
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', alt);
  svg.setAttribute('class', 'brand-logo');
  return document.importNode(svg, true);
}

/** Starts one blink of the logo inside `host`, if it has one to start. */
export function blink(host) {
  host.querySelectorAll('svg animate').forEach((a) => a.beginElement?.());
}
