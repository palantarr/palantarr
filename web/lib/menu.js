// The app menu, the phone drawer, and the user menu at the sidebar's foot.

import { api, getInstanceUrl, isDemo, isDesktop, mode } from './api.js';
import { clear, el, toast } from './dom.js';
import { readAll } from './failures.js';
import { avatarSrc } from './avatar.js';
import { icon } from './icons.js';
import { mySettings } from '../app.js';
import { isMac, openPalette } from './palette.js';
import { openDocsModal } from './docs.js';
import { showSettings } from './settings.js';
import { showYourSettings } from './your-settings.js';

// ── Menu (without the desktop window actions) ─────────────
let zoom = 1;
function setZoom(z) { zoom = Math.min(3, Math.max(0.5, z)); document.body.style.zoom = zoom; }
/** Where this server's own app files are offered (get/); null in the app. */
export function getAppUrl() {
  if (isDesktop()) return null;
  return isDemo() ? 'get/?demo=1' : getInstanceUrl() + '/get/';
}

function menuDef() {
  const getApp = getAppUrl();
  return [
    { label: 'File', items: [{ label: 'Settings…', run: showSettings }] },
    { label: 'View', items: [
      { label: 'Search…', accel: isMac ? '⌘K' : 'Ctrl+K', run: openPalette },
      { label: 'Back', run: () => history.back() },
      { label: 'Forward', run: () => history.forward() },
      { label: 'Reload', accel: 'Ctrl+R', run: () => location.reload() },
      { sep: true },
      { label: 'Actual Size', run: () => setZoom(1) },
      { label: 'Zoom In', run: () => setZoom(zoom + 0.1) },
      { label: 'Zoom Out', run: () => setZoom(zoom - 0.1) },
      { label: 'Toggle Full Screen', accel: 'F11', run: () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen?.()) },
    ] },
    { label: 'Help', items: [
      { label: 'Documentation', run: () => openDocsModal() },
      ...(getApp ? [{ label: 'Get the app', run: () => { location.href = getApp; } }] : []),
      { label: 'About', run: showSettings },
    ] },
  ];
}
function closeMenu() {
  const open = document.getElementById('app-menu');
  if (open && open.contains(document.activeElement)) document.getElementById('menu-btn').focus();
  open?.remove();
  document.removeEventListener('click', outsideMenuClose);
}
function outsideMenuClose(e) {
  const m = document.getElementById('app-menu');
  if (m && !m.contains(e.target) && e.target.id !== 'menu-btn') closeMenu();
}
/** `byKey`: opened from a keyboard, remote or pad, so focus goes into it. */
function openMenu(byKey) {
  closeMenu();
  const menu = el('div', { class: 'app-menu', id: 'app-menu', onkeydown: (e) => { if (e.key === 'Escape') { e.stopPropagation(); closeMenu(); } } });
  for (const top of menuDef()) {
    const sub = el('div', { class: 'menu-sub' });
    for (const it of top.items) {
      if (it.sep) { sub.appendChild(el('div', { class: 'menu-sep' })); continue; }
      sub.appendChild(el('button', {
        type: 'button',
        class: 'menu-item',
        onclick: async () => { closeMenu(); try { await it.run(); } catch (e) { toast(String(e.message || e), true); } },
      }, [el('span', {}, it.label), it.accel ? el('span', { class: 'menu-accel' }, it.accel) : null]));
    }
    menu.appendChild(el('div', { class: 'menu-top' }, [
      el('button', { type: 'button', class: 'menu-head', 'aria-haspopup': 'menu' }, [el('span', {}, top.label), el('span', { class: 'menu-arrow' }, '▸')]),
      sub,
    ]));
  }
  document.body.appendChild(menu);
  const r = document.getElementById('menu-btn').getBoundingClientRect();
  menu.style.left = r.left + 'px';
  menu.style.top = r.bottom + 4 + 'px';
  if (byKey) menu.querySelector('.menu-head').focus();
  setTimeout(() => document.addEventListener('click', outsideMenuClose), 0);
}
document.getElementById('menu-btn').addEventListener('click', (e) => {
  e.stopPropagation();
  // A click from a key or a pad's Enter has no mouse position: `detail` 0.
  if (document.getElementById('app-menu')) closeMenu(); else openMenu(e.detail === 0);
});
// On a phone the sidebar is a drawer: opened from the corner, closed by
// going anywhere, a tap beside it, or Escape.
function setNavOpen(open) {
  document.body.classList.toggle('nav-open', open);
  document.getElementById('nav-toggle').setAttribute('aria-expanded', String(open));
}
document.getElementById('nav-toggle').addEventListener('click', () => setNavOpen(!document.body.classList.contains('nav-open')));
document.getElementById('nav-backdrop').addEventListener('click', () => setNavOpen(false));
window.addEventListener('hashchange', () => setNavOpen(false));
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') setNavOpen(false); });
document.getElementById('docs-btn').addEventListener('click', () => openDocsModal());
document.getElementById('settings-btn').addEventListener('click', () => showSettings());

// ── The user's picture ────────────────────────────────────────────────
export const AVATAR_PX = 96;

/** Their picture (`avatarSrc`: their own, else the login's), or the
 *  generic user icon, also when the picture won't load. */
export function avatarEl(settings, size = 20, me = null) {
  const box = `width:${size}px;height:${size}px`;
  const none = () => el('span', { class: 'user-avatar user-avatar-none', style: box }, icon('user', { size: Math.round(size * 0.7) }));
  const src = avatarSrc(settings, me);
  if (!src) return none();
  const img = el('img', { class: 'user-avatar', src, alt: '', referrerpolicy: 'no-referrer', width: String(size), height: String(size), style: box });
  img.addEventListener('error', () => {
    console.warn('your picture did not load, the user icon instead:', src.startsWith('data:') ? 'your own' : src);
    img.replaceWith(none());
  }, { once: true });
  return img;
}

/** An image file, centre-cropped to a `px` square, as a data: URL (WebP
 *  where the browser can write it, PNG otherwise). */
export async function squareImage(file, px) {
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = el('canvas', { width: String(px), height: String(px) });
  canvas.getContext('2d').drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, px, px);
  const webp = canvas.toDataURL('image/webp', 0.85);
  return webp.startsWith('data:image/webp') ? webp : canvas.toDataURL('image/png');
}

// ── Who's signed in (the user menu) ────────────────────────────
export async function renderUserMenu() {
  const menu = document.getElementById('user-menu');
  if (!menu || isDemo()) return;
  const { values: { you: me, 'your settings': kept }, failed } = await readAll({ you: [api.me(), null], 'your settings': [mySettings(), null] });
  const settings = kept || {};
  clear(menu);
  if (failed.includes('you')) {
    menu.append(el('button', { class: 'foot-item user-name', type: 'button', title: "Couldn't load who's signed in: try again", onclick: () => renderUserMenu() },
      [avatarEl(settings, 20, me), el('span', {}, 'Retry')]));
  } else if (me && me.signed_in) {
    // Signed in through the login proxy: picture, name, and its sign-out.
    menu.append(
      el('button', { class: 'foot-item user-name', type: 'button', title: 'Signed in as ' + me.id + ': your settings', onclick: () => showYourSettings() },
        [avatarEl(settings, 20, me), el('span', {}, me.name)]),
      el('a', { class: 'user-logout', title: 'Sign out', 'aria-label': 'Sign out', href: getInstanceUrl() + '/oauth2/sign_out?rd=%2F' }, icon('signout')),
    );
  } else if (mode() === 'web') {
    // No login in front of this server (local): everyone is its one user.
    menu.append(el('button', { class: 'foot-item user-name', type: 'button', onclick: () => showYourSettings(), title: 'Your settings (no login here)' }, [avatarEl(settings, 20, me), el('span', {}, me ? me.name : 'You')]));
  }
  const getApp = getAppUrl();
  const app = document.getElementById('get-app');
  if (getApp) app.href = getApp;
  app.hidden = !getApp;
  menu.hidden = !menu.childElementCount;
}
