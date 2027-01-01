#ifndef AUDIO_H
#define AUDIO_H

#include <vlc/vlc.h>

/* Takes `player`'s sound, from before it plays, for the encoder. */
int audio_from(libvlc_media_player_t *player);

#endif
