#include "watch.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "wire.h"

enum { EVERY_MS = 500 };
/* How often it's tried to go to a place, and how many times: what a disc
 * begins with may not let it at first. */
enum { TRY_MS = 200, TRIES = 50 };

static int (*is_in_menu)(libvlc_media_player_t *player);
static struct place going;

/* A line of the choices: `text` is the disc's own, so what would end the
 * line is left out. */
static void choice(FILE *out, const char *kind, int id, int current, const char *text)
{
    fprintf(out, "%s %d %d ", kind, id, current);
    for (const char *c = text ? text : ""; *c; c++) fputc((unsigned char)*c < ' ' ? ' ' : *c, out);
    fputc('\n', out);
}

static void tracks(FILE *out, const char *kind, libvlc_track_description_t *list, int current)
{
    for (const libvlc_track_description_t *t = list; t; t = t->p_next) {
        choice(out, kind, t->i_id, t->i_id == current, t->i_id < 0 ? "" : t->psz_name);
    }
    if (list) libvlc_track_description_list_release(list);
}

static void chapters(FILE *out, libvlc_media_player_t *player)
{
    libvlc_chapter_description_t **list = NULL;
    int count = libvlc_media_player_get_full_chapter_descriptions(player, -1, &list);
    int current = libvlc_media_player_get_chapter(player);
    for (int i = 0; i < count; i++) choice(out, "chapter", i, i == current, list[i]->psz_name);
    if (count > 0) libvlc_chapter_descriptions_release(list, (unsigned)count);
}

/* What may be chosen, one a line; the caller's to free. */
static char *choices(libvlc_media_player_t *player)
{
    char *text = NULL;
    size_t size = 0;
    FILE *out = open_memstream(&text, &size);
    if (!out) return NULL;
    fputs("choices\n", out);
    if (!is_in_menu(player)) {
        tracks(out, "audio", libvlc_audio_get_track_description(player), libvlc_audio_get_track(player));
        tracks(out, "subtitle", libvlc_video_get_spu_description(player), libvlc_video_get_spu(player));
        chapters(out, player);
    }
    fclose(out);
    return text;
}

static void nap(int ms)
{
    struct timespec for_ms = { 0, ms * 1000000L };
    nanosleep(&for_ms, NULL);
}

/* Goes to the place asked for: its title, and then its time. */
static void go(libvlc_media_player_t *player)
{
    for (int i = 0; i < TRIES; i++) {
        nap(TRY_MS);
        if (libvlc_media_player_get_state(player) != libvlc_Playing || libvlc_media_player_get_time(player) <= 0) continue;
        if (libvlc_media_player_get_title(player) == going.title) {
            libvlc_media_player_set_time(player, going.time);
            return;
        }
        libvlc_media_player_set_title(player, going.title);
    }
}

static void *look(void *arg)
{
    libvlc_media_player_t *player = arg;
    char *said = NULL;
    long long was = -1;
    if (going.title) go(player);
    for (;;) {
        nap(EVERY_MS);
        libvlc_state_t state = libvlc_media_player_get_state(player);
        if (state != libvlc_Playing && state != libvlc_Paused) continue;
        long long time = libvlc_media_player_get_time(player), length = libvlc_media_player_get_length(player);
        if (time > 0 && time != was) say("at %d %lld %lld", libvlc_media_player_get_title(player), length, time);
        was = time;
        char *now = choices(player);
        if (now && (!said || strcmp(now, said) != 0)) {
            wire_send(WIRE_WORDS, 0, wire_now(), now, strlen(now));
            free(said);
            said = now;
        } else {
            free(now);
        }
    }
    return arg;
}

void watch(libvlc_media_player_t *player, const struct place *place, int (*in_menu)(libvlc_media_player_t *player))
{
    is_in_menu = in_menu;
    if (place) going = *place;
    pthread_t thread;
    if (pthread_create(&thread, NULL, look, player) == 0) pthread_detach(thread);
}
