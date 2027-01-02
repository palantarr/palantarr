// The app's own icons: small stroke SVGs in the text colour, so they follow
// the theme. Media types bring their own (a plugin's `icon`); these are for
// the app's places, and the generic stand-ins when nothing else is given.

const PATHS = {
  // A house.
  home: ['M3 11 12 4l9 7', 'M5 10v10h5v-6h4v6h5V10'],
  // Books on a shelf.
  library: ['M4 4h4v16H4z', 'M10 4h4v16h-4z', 'M16.5 4.5l3.8 1 -4 15 -3.8-1z'],
  // A lens.
  search: ['M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13z', 'M15.5 15.5 20 20'],
  // Two joined blocks.
  plugins: ['M4 4h7v7H4z', 'M13 13h7v7h-7z', 'M11 7.5h4.5V13'],
  // An open book.
  docs: ['M3 5h6a3 3 0 0 1 3 3v12a2 2 0 0 0-2-2H3z', 'M21 5h-6a3 3 0 0 0-3 3v12a2 2 0 0 1 2-2h7z'],
  // Sliders.
  settings: ['M4 7h10', 'M18 7h2', 'M16 5v4', 'M4 17h4', 'M12 17h8', 'M10 15v4'],
  // A head and shoulders.
  user: ['M12 4a4 4 0 1 1 0 8 4 4 0 0 1 0-8z', 'M4.5 20a7.5 7.5 0 0 1 15 0'],
  // Two heads and shoulders.
  users: ['M9 5a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7z', 'M2.5 20a6.5 6.5 0 0 1 13 0', 'M16 5.5a3 3 0 0 1 0 6', 'M18 14a6 6 0 0 1 3.5 6'],
  // A page of lines.
  log: ['M5 3h14v18H5z', 'M8.5 8h7', 'M8.5 12h7', 'M8.5 16h4'],
  // A phone, an arrow down into it.
  app: ['M7 3h10v18H7z', 'M12 7v7', 'M9 11.5l3 3 3-3'],
  // A door, an arrow out of it.
  signout: ['M10 4H5v16h5', 'M10 12h10', 'M16.5 8.5 20 12l-3.5 3.5'],
  // A pulse line: operational/activity section.
  activity: ['M3 12h4l3-7 4 14 3-7h4'],
  // A circle, a square and a triangle: a kind of media with no icon of its own.
  media: ['M7.5 4a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7z', 'M13 13h7v7h-7z', 'M7.5 13 11 20H4z'],
};

/** An icon as an inline SVG element, `currentColor` stroked. */
export function icon(name, { size = 16, title } = {}) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.8');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('class', 'icon');
  if (title) {
    const t = document.createElementNS(ns, 'title');
    t.textContent = title;
    svg.appendChild(t);
  } else {
    svg.setAttribute('aria-hidden', 'true');
  }
  for (const d of PATHS[name] || PATHS.media) {
    const p = document.createElementNS(ns, 'path');
    p.setAttribute('d', d);
    svg.appendChild(p);
  }
  return svg;
}

/** Fills every `[data-icon]` placeholder under `root` with its icon. */
export function fillIcons(root = document) {
  root.querySelectorAll('[data-icon]').forEach((node) => {
    if (!node.firstChild) node.appendChild(icon(node.dataset.icon));
  });
}
