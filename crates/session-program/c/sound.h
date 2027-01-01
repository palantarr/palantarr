#ifndef SOUND_H
#define SOUND_H

#include <stddef.h>
#include <stdint.h>

/* The sound taken: 16-bit samples, the channels interleaved. */
enum { SOUND_HZ = 48000, SOUND_CHANNELS = 2 };

enum sound_codec { SOUND_NONE, SOUND_OPUS, SOUND_PCM };

/* Encodes what's put, and sends each piece as it's due, so it comes with
 * the picture it belongs to. */
int sound_start(void);
/* `count` samples of each channel, the first due `at` (wire_now's clock), at
 * most two seconds on. */
void sound_put(const int16_t *samples, size_t count, int64_t at);
/* Nothing's due until it resumes. */
void sound_hold(void);
void sound_resume(void);
/* What's waiting isn't played. */
void sound_flush(void);
/* Sends it as `codec` from now on, said again. */
void sound_as(enum sound_codec codec);

#endif
