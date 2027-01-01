/* A program's pictures, encoded as they're shown: the newest only, and none
 * while a few sent aren't on the screen yet. */
#ifndef PICTURE_H
#define PICTURE_H

#include <stddef.h>
#include <stdint.h>

enum picture_codec { PICTURE_NONE, PICTURE_H264, PICTURE_JPEG };

/* An I420 picture, its sides even: its bytes, and its three planes in them. */
size_t planes_size(unsigned width, unsigned height);
void planes_of(uint8_t *all, unsigned width, unsigned height, uint8_t *at[3], int pitches[3]);

/* Encodes what's put, planned for `a_second` pictures. */
int pictures_start(int a_second);
/* The picture shown now, copied. */
void pictures_put(const uint8_t *all, unsigned width, unsigned height);
/* Sends them as `codec` from now on, said again, and the last one first. */
void pictures_as(enum picture_codec codec);
/* The next stands alone, and is sent now. */
void pictures_fresh(void);
/* The one of `time`, and those before it, are on the screen. */
void pictures_shown(int64_t time);

#endif
