/* What goes to the plugin: messages of a 16-byte header and their data.
 *
 *   0      kind: 1 a picture, 2 sound, 3 words
 *   1      bit 0: a picture that stands alone
 *   2-3    zero
 *   4-11   when it's shown, in microseconds since it began, big-endian
 *   12-15  how many bytes follow, big-endian
 *
 * Words are `<what> <the rest>`: `picture <codec> <width> <height>`, `sound
 * <codec> <rate> <channels>`, `ended <why>`, `failed <why>`, and the
 * program's own. */
#ifndef WIRE_H
#define WIRE_H

#include <stddef.h>
#include <stdint.h>

enum { WIRE_PICTURE = 1, WIRE_SOUND = 2, WIRE_WORDS = 3 };

/* Keeps stdout for these messages: what anything else prints goes to
 * stderr. */
int wire_open(void);
/* Microseconds since it began. */
int64_t wire_now(void);
void wire_send(int kind, int alone, int64_t time, const void *data, size_t size);
void say(const char *format, ...) __attribute__((format(printf, 1, 2)));
void say_end(int failed, const char *why);

#endif
