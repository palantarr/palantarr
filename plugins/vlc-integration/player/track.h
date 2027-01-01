/* What a media's own track says of its picture. */
#ifndef TRACK_H
#define TRACK_H

#include <vlc/vlc.h>

/* The picture `player` plays, once it knows: its size without the lines its
 * codec pads it with, the shape of its pixels and which way up it is. 0
 * until then. */
int picture_track(libvlc_media_player_t *player, libvlc_video_track_t *track);
/* How much wider its pixels are than they're high. */
double pixel_shape(const libvlc_video_track_t *track);

#endif
