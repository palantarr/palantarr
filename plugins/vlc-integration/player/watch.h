/* What the plugin is told as the disc plays: where it is, and what may be
 * chosen (player.c). */
#ifndef WATCH_H
#define WATCH_H

#include <vlc/vlc.h>

#include "disc.h"

/* Looks at `player` from now on, and says what has changed. The tracks and
 * chapters of the disc's own menu, which `in_menu` says it's in, are the
 * disc's business. Goes to `place`, if there's one, once the disc plays: a
 * DVD begins as it says itself. */
void watch(libvlc_media_player_t *player, const struct place *place, int (*in_menu)(libvlc_media_player_t *player));

#endif
