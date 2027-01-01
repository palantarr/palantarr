#include "sound.h"

#include <opus/opus.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>
#include <time.h>

#include "wire.h"

enum { HZ = SOUND_HZ, CHANNELS = SOUND_CHANNELS, BITS = 128000 };
/* A packet's samples: 20 ms. */
enum { PACKET = HZ / 50 };
/* A program hands sound over at most two seconds early. */
enum { WAITING = HZ * 4 };
/* How early a packet is sent, for the time it takes to arrive: a picture's
 * is taken by its encoding. */
enum { EARLY_US = 20000 };

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
/* Under `lock`: a ring of samples, and when the first in it is due. */
static int16_t ring[WAITING * CHANNELS];
static size_t first, waiting;
static int64_t due, paused_at = -1;
static enum sound_codec codec;
static int said;

static int64_t length_us(size_t samples)
{
    return (int64_t)samples * 1000000 / HZ;
}

static void put(const int16_t *samples, size_t count)
{
    if (count > WAITING - waiting) count = WAITING - waiting;
    for (size_t i = 0; i < count; i++) {
        size_t to = (first + waiting + i) % WAITING;
        if (samples) memcpy(ring + to * CHANNELS, samples + i * CHANNELS, sizeof(int16_t) * CHANNELS);
        else memset(ring + to * CHANNELS, 0, sizeof(int16_t) * CHANNELS);
    }
    waiting += count;
}

void sound_put(const int16_t *samples, size_t count, int64_t at)
{
    pthread_mutex_lock(&lock);
    int64_t gap = waiting ? at - (due + length_us(waiting)) : 0;
    /* Silence between pieces is kept; a jump begins again. */
    if (gap > 1000000 || gap < -100000) waiting = 0;
    else if (gap > 5000) put(NULL, (size_t)(gap * HZ / 1000000));
    if (!waiting) due = at;
    put(samples, count);
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
}

void sound_hold(void)
{
    pthread_mutex_lock(&lock);
    paused_at = wire_now();
    pthread_mutex_unlock(&lock);
}

void sound_resume(void)
{
    pthread_mutex_lock(&lock);
    if (paused_at >= 0) due += wire_now() - paused_at;
    paused_at = -1;
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
}

void sound_flush(void)
{
    pthread_mutex_lock(&lock);
    waiting = 0;
    pthread_mutex_unlock(&lock);
}

/* The next packet's samples, once they're due, and what to send them as;
 * when they're due. */
static int64_t next(int16_t *packet, enum sound_codec *as)
{
    pthread_mutex_lock(&lock);
    for (;;) {
        int64_t early = due - EARLY_US - wire_now();
        if (waiting >= PACKET && paused_at < 0 && early <= 0) break;
        if (waiting < PACKET || paused_at >= 0) {
            pthread_cond_wait(&changed, &lock);
            continue;
        }
        pthread_mutex_unlock(&lock);
        struct timespec nap = { 0, (early < 10000 ? early : 10000) * 1000 };
        nanosleep(&nap, NULL);
        pthread_mutex_lock(&lock);
    }
    int64_t at = due;
    for (size_t i = 0; i < PACKET; i++)
        memcpy(packet + i * CHANNELS, ring + ((first + i) % WAITING) * CHANNELS, sizeof(int16_t) * CHANNELS);
    first = (first + PACKET) % WAITING;
    waiting -= PACKET;
    due += length_us(PACKET);
    *as = codec;
    if (codec != SOUND_NONE && !said) {
        said = 1;
        say("sound %s %d %d", codec == SOUND_OPUS ? "opus" : "pcm", HZ, CHANNELS);
    }
    pthread_mutex_unlock(&lock);
    return at;
}

static void *encode(void *unused)
{
    int failed;
    OpusEncoder *opus = opus_encoder_create(HZ, CHANNELS, OPUS_APPLICATION_AUDIO, &failed);
    if (!opus) {
        say_end(1, "The sound couldn't be encoded");
        return unused;
    }
    opus_encoder_ctl(opus, OPUS_SET_BITRATE(BITS));
    int16_t packet[PACKET * CHANNELS];
    uint8_t data[4000];
    for (;;) {
        enum sound_codec as;
        int64_t at = next(packet, &as);
        if (as == SOUND_PCM) wire_send(WIRE_SOUND, 1, at, packet, sizeof packet);
        if (as != SOUND_OPUS) continue;
        int size = opus_encode(opus, packet, PACKET, data, sizeof data);
        if (size > 0) wire_send(WIRE_SOUND, 1, at, data, (size_t)size);
    }
}

void sound_as(enum sound_codec as)
{
    pthread_mutex_lock(&lock);
    codec = as;
    said = 0;
    pthread_mutex_unlock(&lock);
}

int sound_start(void)
{
    pthread_t thread;
    return pthread_create(&thread, NULL, encode, NULL) == 0 ? pthread_detach(thread) : -1;
}
