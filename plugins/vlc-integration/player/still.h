/* A cover for a title nobody made one for: the picture its disc brings, or
 * else a frame of its film. */
#ifndef STILL_H
#define STILL_H

#include <stdint.h>

/* What's written, in the folder it may write in. */
#define STILL_NAME "still.jpg"

/* Four bytes a pixel, blue first, its lines one after another. */
struct pixels {
    uint8_t *at;
    unsigned width, height;
};

/* Writes the cover of the disc or video file at `path` as `folder`'s
 * STILL_NAME: NULL, or why there's none, in words for the user. Its caller
 * is confined to the two first. */
const char *still(const char *path, const char *folder);

/* How much there is to see in a picture, 0 for one colour; and whether it's
 * enough for a cover: neither near black or white, nor one colour. */
double still_detail(const struct pixels *picture, int *enough);
/* `from`'s first `width` by `height` pixels as a picture `shape` times as
 * wide as it's high, its long side the size it was or STILL_LONG at most;
 * its bytes are the caller's to free, none when there's no room. */
enum { STILL_LONG = 1000 };
struct pixels still_sized(const struct pixels *from, unsigned width, unsigned height, double shape);

#endif
