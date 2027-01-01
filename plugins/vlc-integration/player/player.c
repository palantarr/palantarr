/* The disc player: plays one Blu-ray or DVD with libvlc, menus and all, for
 * the plugin that started it. It has no window and no sound card: pictures
 * and sound come out of stdout encoded, commands go in by stdin (wire.h).
 *
 *   disc-player <disc: an image, or its folder> <a folder it may write in>
 *   disc-player fed:<bytes> <folder>    an image the plugin reads for it
 *   disc-player ... <title> <length> <time> <position>    from there (disc.h)
 *   disc-player check <folder>    whether it could play one here
 *   disc-player still <disc, or a video file> <folder>    writes a cover of it there (still.h)
 *
 * Its own words, beside every program's (wire.h): a step (`reading`); `read
 * <from> <count>`, bytes of the disc it's fed (commands.h); `at <title>
 * <length> <time>`, in milliseconds; `choices`, and a line for each of them:
 * `audio`, `subtitle` or `chapter`, its number, 1 for the one in force, its
 * name.
 *
 * What's on a disc is untrusted, its Java programs above all, so it gives up
 * what it doesn't need before it opens one (confine.c). */
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <vlc/vlc.h>

#define MODULE_STRING "disc-player"
#include <vlc_common.h>
#include <vlc_variables.h>

#include "audio.h"
#include "commands.h"
#include "confine.h"
#include "disc.h"
#include "still.h"
#include "stream.h"
#include "video.h"
#include "watch.h"
#include "wire.h"

/* What a disc's Java may use: a player's own has far less. */
#define JAVA_HEAP_MB 256

static _Atomic int over;

/* How it ended, said once. */
static void end(int failed, const char *why)
{
    if (!atomic_exchange(&over, 1)) say_end(failed, why);
}

static void on_event(const struct libvlc_event_t *event, void *unused)
{
    (void)unused;
    switch (event->type) {
    case libvlc_MediaPlayerEndReached: end(0, "The disc has ended"); break;
    case libvlc_MediaPlayerEncounteredError: end(1, "The player couldn't play this disc"); break;
    default: break;
    }
}

/* A command that steers the disc's menus; 0 for one that isn't. */
static int steers(libvlc_media_player_t *player, const char *command)
{
    static const struct { const char *name; libvlc_navigate_mode_t to; } KEYS[] = {
        { "ok", libvlc_navigate_activate }, { "up", libvlc_navigate_up }, { "down", libvlc_navigate_down },
        { "left", libvlc_navigate_left }, { "right", libvlc_navigate_right }, { "popup", libvlc_navigate_popup },
    };
    for (size_t i = 0; i < sizeof KEYS / sizeof *KEYS; i++) {
        if (strcmp(command, KEYS[i].name) == 0) {
            libvlc_media_player_navigate(player, KEYS[i].to);
            return 1;
        }
    }
    return 0;
}

static struct disc disc;
/* Where it is; none, the plugin reads it. */
static const char *at;
/* It goes on from where the user got to: a Blu-ray's title by itself, the
 * disc's own programs not running, or a DVD's gone to past its beginning.
 * Neither can be trusted to have its menu then: it's begun again for it. */
static int resumed;

static int is_bluray(void)
{
    return strcmp(disc.kind, "bluray") == 0;
}

/* Plays the disc from its start, or its title from `place`; -1 when it
 * can't. */
static int begin(libvlc_media_player_t *player, const struct place *place);

/* Its menu is a disc's title 0, but for a Blu-ray's title by itself. */
static int in_menu(libvlc_media_player_t *player)
{
    return !(resumed && is_bluray()) && libvlc_media_player_get_title(player) == 0;
}

/* The disc's own menu. */
static void go_to_menu(libvlc_media_player_t *player)
{
    if (!resumed) libvlc_media_player_set_title(player, 0);
    else if (begin(player, NULL) != 0) end(1, "The player couldn't start this disc's menu");
}

/* A disc has no key for back: a Blu-ray's popup menu closes with the one
 * that opened it, and a DVD's film goes back to its menu. */
static void go_back(libvlc_media_player_t *player)
{
    if (is_bluray()) libvlc_media_player_navigate(player, libvlc_navigate_popup);
    else libvlc_media_player_set_title(player, 0);
}

/* A command that chooses a track or a chapter; 0 for one that isn't. */
static int chooses(libvlc_media_player_t *player, const char *command)
{
    int id;
    if (sscanf(command, "audio %d", &id) == 1) libvlc_audio_set_track(player, id);
    else if (sscanf(command, "subtitle %d", &id) == 1) libvlc_video_set_spu(player, id);
    else if (sscanf(command, "chapter %d", &id) == 1) libvlc_media_player_set_chapter(player, id);
    else return 0;
    return 1;
}

static void obey(libvlc_media_player_t *player, const char *command)
{
    double x, y;
    int pressed;
    if (stream_obeys(command)) return;
    if (resumed && (strcmp(command, "popup") == 0 || strcmp(command, "back") == 0)) command = "menu";
    if (steers(player, command) || chooses(player, command)) return;
    if (strcmp(command, "menu") == 0) go_to_menu(player);
    else if (strcmp(command, "back") == 0) go_back(player);
    else if (strcmp(command, "pause") == 0) libvlc_media_player_pause(player);
    else if (strcmp(command, "next") == 0) libvlc_media_player_next_chapter(player);
    else if (strcmp(command, "previous") == 0) libvlc_media_player_previous_chapter(player);
    else if (strcmp(command, "rewind") == 0) libvlc_media_player_set_time(player, libvlc_media_player_get_time(player) - 10000);
    else if (strcmp(command, "forward") == 0) libvlc_media_player_set_time(player, libvlc_media_player_get_time(player) + 10000);
    else if (sscanf(command, "pointer %lf %lf %d", &x, &y, &pressed) == 3) pointer_at(player, x, y, pressed);
    else fprintf(stderr, "no such command: %s\n", command);
}

/* Where a disc's Java and the player's libraries keep their files: `folder`,
 * the only place they can. The Java's own memory is bounded. */
static void live_in(const char *folder)
{
    static const char *const HOMES[] = { "HOME", "TMPDIR", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME" };
    char options[1024];
    for (size_t i = 0; i < sizeof HOMES / sizeof *HOMES; i++) setenv(HOMES[i], folder, 1);
    snprintf(options, sizeof options, "-Djava.io.tmpdir=%s -Duser.home=%s -Xmx%dm -XX:-UsePerfData -Xlog:disable",
             folder, folder, JAVA_HEAP_MB);
    setenv("JAVA_TOOL_OPTIONS", options, 1);
}

static libvlc_instance_t *vlc(void)
{
    static const char *const ARGS[] = {
        "--no-video-title-show", "--no-osd", "--no-stats", "--no-media-library", "--no-lua",
        "--no-metadata-network-access", "--no-sub-autodetect-file", "--no-spdif", "--aout=dummy", "--avcodec-hw=none",
        "--no-snapshot-preview", "--file-caching=300", "--disc-caching=300", "--bluray-menu", "--dvdnav-menu",
        "--demux-filter=disc_pace",
    };
    return libvlc_new(sizeof ARGS / sizeof *ARGS, ARGS);
}

static libvlc_instance_t *instance;
static struct feed FED = { feed_size, feed_read };

static libvlc_media_t *media(void)
{
    char *mrl;
    if (!at) return libvlc_media_new_location(instance, "fed://disc");
    if (asprintf(&mrl, "%s://%s", disc.kind, at) < 0) return NULL;
    libvlc_media_t *there = libvlc_media_new_location(instance, mrl);
    free(mrl);
    return there;
}

static int begin(libvlc_media_player_t *player, const struct place *place)
{
    char option[64];
    libvlc_media_t *from = media();
    if (!from) return -1;
    resumed = place != NULL;
    if (place && is_bluray()) {
        libvlc_media_add_option(from, ":no-bluray-menu");
        snprintf(option, sizeof option, ":title=%d", place->title);
        libvlc_media_add_option(from, option);
        snprintf(option, sizeof option, ":start-time=%lld.%03lld", place->time / 1000, place->time % 1000);
        libvlc_media_add_option(from, option);
    }
    say(place ? "resuming" : "loading");
    libvlc_media_player_set_media(player, from);
    libvlc_media_release(from);
    return libvlc_media_player_play(player);
}

/* Plays the disc, from `place` if there's one, the player's events and
 * pictures its own from now on: none if it can't start. */
static libvlc_media_player_t *play(const struct place *place)
{
    static const int HEARD[] = { libvlc_MediaPlayerEndReached, libvlc_MediaPlayerEncounteredError };
    instance = vlc();
    libvlc_media_player_t *player = instance ? libvlc_media_player_new(instance) : NULL;
    if (!player) return NULL;
    var_Create((vlc_object_t *)player, FEED, VLC_VAR_ADDRESS);
    var_SetAddress((vlc_object_t *)player, FEED, &FED);
    libvlc_event_manager_t *events = libvlc_media_player_event_manager(player);
    for (size_t i = 0; i < sizeof HEARD / sizeof *HEARD; i++) libvlc_event_attach(events, HEARD[i], on_event, NULL);
    if (video_from(player, disc.shape) != 0 || audio_from(player) != 0) return NULL;
    if (begin(player, place) != 0) return NULL;
    watch(player, is_bluray() ? NULL : place, in_menu);
    return player;
}

/* Whether a disc could be played here, said as an end. */
static int check(const char *folder)
{
    const char *why = confine(folder, folder);
    if (!why) live_in(folder);
    if (!why && !vlc()) why = "The player didn't start";
    end(why != NULL, why ? why : "ready");
    return why != NULL;
}

/* Its cover written, said as an end. */
static int cover(const char *folder)
{
    const char *why = confine(at, folder);
    if (!why) live_in(folder);
    if (!why) why = still(at, folder);
    end(why != NULL, why ? why : "ready");
    return why != NULL;
}

/* Ready to play the disc: NULL, or why not. */
static const char *prepare(const char *folder)
{
    say("confining");
    const char *why = confine(at, folder);
    if (why) return why;
    live_in(folder);
    say("reading");
    why = disc_read(at, &disc);
    if (!why) say("starting");
    return why;
}

/* The place the arguments name, if it's on the disc. */
static int asked_place(char **argv, struct place *place)
{
    *place = (struct place){ atoi(argv[0]), atoll(argv[1]), atoll(argv[2]), strtod(argv[3], NULL) };
    return disc_find(at, &disc, place);
}

int main(int argc, char **argv)
{
    unsigned long long size;
    int covers = argc == 4 && strcmp(argv[1], "still") == 0;
    if (argc != 3 && argc != 7 && !covers) {
        fprintf(stderr, "disc-player <disc> <folder> [<title> <length> <time> <position>]\n"
                        "disc-player still <disc or file> <folder>\n");
        return 2;
    }
    if (wire_open() != 0) return 1;
    if (strcmp(argv[1], "check") == 0) return check(argv[2]);
    if (covers) {
        at = argv[2];
        /* VLC's threads may never stop when asked: they go with the process. */
        _exit(cover(argv[3]));
    }
    if (sscanf(argv[1], "fed:%llu", &size) == 1) feed_open(size);
    else at = argv[1];
    const char *why = commands_open() != 0 ? "The player didn't start" : prepare(argv[2]);
    if (why) {
        end(1, why);
        return 1;
    }
    struct place place;
    libvlc_media_player_t *player = play(argc == 7 && asked_place(argv + 3, &place) ? &place : NULL);
    if (!player) {
        end(1, "The player couldn't start this disc");
        return 1;
    }
    char command[COMMAND_MAX];
    while (command_next(command)) obey(player, command);
    /* The plugin has closed its end. A disc's Java may never stop when
     * asked: everything here goes with the process. */
    _exit(0);
}
