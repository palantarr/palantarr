#include "heard.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "sound.h"
#include "wire.h"

/* A piece read at a time: 10 ms. */
enum { PIECE = SOUND_HZ / 100 };
/* What waits in the pipe, the least it holds: as much delay. */
enum { WAITS = 8192 };

static int sound = -1;

static void *hear(void *unused)
{
    int16_t piece[PIECE * SOUND_CHANNELS];
    size_t had = 0;
    int64_t next = wire_now();
    for (;;) {
        next += (int64_t)PIECE * 1000000 / SOUND_HZ;
        int64_t early = next - wire_now();
        if (early < -200000) next = wire_now();
        if (early > 0) nanosleep(&(struct timespec){ 0, early * 1000 }, NULL);
        ssize_t n = read(sound, (char *)piece + had, sizeof piece - had);
        if (n > 0) had += (size_t)n;
        if (had < sizeof piece) continue;
        had = 0;
        sound_put(piece, PIECE, wire_now());
    }
    return unused;
}

const char *heard_start(const char *folder)
{
    char pipe[512], config[512];
    snprintf(pipe, sizeof pipe, "%s/sound", folder);
    snprintf(config, sizeof config, "%s/sound.conf", folder);
    FILE *file = fopen(config, "w");
    if (!file || mkfifo(pipe, 0600) != 0) return "The game's sound couldn't be taken";
    fprintf(file,
            "pcm.!default {\n type plug\n slave { pcm piped rate %d channels %d format S16_LE }\n}\n"
            "pcm.piped {\n type file\n file \"%s\"\n format raw\n slave.pcm { type null }\n}\n"
            "ctl.!default { type null }\n",
            SOUND_HZ, SOUND_CHANNELS, pipe);
    if (fclose(file) != 0) return "The game's sound couldn't be taken";
    /* Both ends, so that it's never closed while the game is between sounds. */
    sound = open(pipe, O_RDWR | O_NONBLOCK | O_CLOEXEC);
    if (sound < 0) return "The game's sound couldn't be taken";
    fcntl(sound, F_SETPIPE_SZ, WAITS);
    setenv("ALSA_CONFIG_PATH", config, 1);
    pthread_t thread;
    if (pthread_create(&thread, NULL, hear, NULL) != 0) return "The game's sound couldn't be taken";
    pthread_detach(thread);
    return NULL;
}
