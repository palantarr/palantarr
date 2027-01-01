/* The disc's pictures, for the encoder, and the pointer on them. */
#ifndef VIDEO_H
#define VIDEO_H

#include <vlc/vlc.h>

/* Takes `player`'s pictures, from before it plays: the first is `shape` times
 * as wide as it's high. */
int video_from(libvlc_media_player_t *player, double shape);
/* The pointer is at `x`, `y` on the picture, 0 to 1. */
void pointer_at(libvlc_media_player_t *player, double x, double y, int pressed);

#endif
