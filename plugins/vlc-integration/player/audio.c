#include "audio.h"

#include "sound.h"
#include "wire.h"

static void play(void *unused, const void *samples, unsigned count, int64_t pts)
{
    (void)unused;
    sound_put(samples, count, wire_now() + libvlc_delay(pts));
}

static void hold(void *unused, int64_t pts)
{
    (void)unused;
    (void)pts;
    sound_hold();
}

static void resume(void *unused, int64_t pts)
{
    (void)unused;
    (void)pts;
    sound_resume();
}

static void flush(void *unused, int64_t pts)
{
    (void)unused;
    (void)pts;
    sound_flush();
}

int audio_from(libvlc_media_player_t *player)
{
    libvlc_audio_set_callbacks(player, play, hold, resume, flush, NULL, NULL);
    libvlc_audio_set_format(player, "S16N", SOUND_HZ, SOUND_CHANNELS);
    return sound_start();
}
