// The user's picture: the one they chose in Your settings (an image data:
// URL, kept in their settings) wins; else the login's (the provider's
// `picture` claim, an https URL on /api/v1/me); else none, and the generic
// icon is drawn. The login's is an outside URL: the shell's policy allows
// https images, a frame's doesn't, so it's shown in the shell only.

/** The picture to show, or null. */
export function avatarSrc(settings, me) {
  const own = settings && settings.avatar;
  if (typeof own === 'string' && /^data:image\/(png|jpeg|webp|gif);base64,/.test(own)) return own;
  const login = me && me.picture;
  if (typeof login === 'string' && /^https:\/\/[^/?#\s]+/i.test(login)) return login;
  return null;
}
