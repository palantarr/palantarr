/* Runs one game in Dolphin for the plugin that started it: on a screen and
 * with a sound of its own, which come out of stdout encoded; commands go in
 * by stdin (wire.h).
 *
 *   dolphin-player <the program> <its folder> <a game> <Dolphin's folder> <a folder> <width> <height>
 *   dolphin-player check <a folder>    whether it could play one here
 *
 * Commands, beside the stream's own (stream.h):
 *   pad <n> <line>     a line for the pipe of player n, 1 first
 *   save <slot>, load <slot>
 *   stop               has Dolphin end, its saves written
 *
 * A game is untrusted, and so is Dolphin with one in it: it gives up what it
 * doesn't need before it starts (confine.c). */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "confine.h"
#include "heard.h"
#include "picture.h"
#include "screen.h"
#include "sound.h"
#include "stream.h"
#include "wire.h"

#define COMMAND_MAX 128
enum { PADS = 4, SLOTS = 8 };
/* Pictures a second, as the encoder plans for them. */
enum { RATE = 60 };

static int pads[PADS];
static pid_t game;
static _Atomic int stopping;

struct wanted {
    const char *program, *files, *game, *user, *folder;
};

static int open_pads(const char *user)
{
    char path[512];
    for (int i = 0; i < PADS; i++) {
        snprintf(path, sizeof path, "%s/Pipes/pad%d", user, i + 1);
        if (mkfifo(path, 0600) != 0) return -1;
        /* Both ends: writing doesn't wait for a reader. */
        pads[i] = open(path, O_RDWR | O_NONBLOCK | O_CLOEXEC);
        if (pads[i] < 0) return -1;
    }
    return 0;
}

/* Becomes the game's program, confined; says why it can't on `why`. */
static void become(const struct wanted *w, int why)
{
    const struct given given[] = { { w->files, 0 }, { w->game, 0 }, { w->user, 1 }, { w->folder, 1 }, { NULL, 0 } };
    prctl(PR_SET_PDEATHSIG, SIGKILL);
    dup2(open("/dev/null", O_RDONLY | O_CLOEXEC), STDIN_FILENO);
    setenv("HOME", w->folder, 1);
    setenv("XDG_RUNTIME_DIR", w->folder, 1);
    const char *failed = confine(given, w->program);
    if (!failed) {
        execl(w->program, w->program, "-p", "x11", "-u", w->user, "-e", w->game, (char *)NULL);
        failed = "Dolphin couldn't be started";
    }
    (void)!write(why, failed, strlen(failed));
    _exit(127);
}

static const char *start_game(const struct wanted *w)
{
    static char failed[256];
    int why[2];
    if (pipe2(why, O_CLOEXEC) != 0 || (game = fork()) < 0) return "Dolphin couldn't be started";
    if (game == 0) become(w, why[1]);
    close(why[1]);
    ssize_t n = read(why[0], failed, sizeof failed - 1);
    close(why[0]);
    return n > 0 ? failed : NULL;
}

/* Says how the game ends, whenever it does. */
static void *await(void *unused)
{
    int how;
    while (waitpid(game, &how, 0) < 0 && errno == EINTR) {}
    if (stopping || (WIFEXITED(how) && WEXITSTATUS(how) == 0)) say_end(0, "The game has ended");
    else if (WIFSIGNALED(how)) say_end(1, "Dolphin stopped: start the game again");
    else say_end(1, "Dolphin couldn't open this game");
    _exit(0);
    return unused;
}

static void obey(const char *command)
{
    int n;
    char line[COMMAND_MAX + 1];
    if (stream_obeys(command)) return;
    if (sscanf(command, "pad %d %127[^\n]", &n, line) == 2 && n >= 1 && n <= PADS) {
        strcat(line, "\n");
        /* Full, Dolphin isn't reading: what's held then is said again. */
        (void)!write(pads[n - 1], line, strlen(line));
    } else if (sscanf(command, "save %d", &n) == 1 && n >= 1 && n <= SLOTS) screen_presses(n, 1);
    else if (sscanf(command, "load %d", &n) == 1 && n >= 1 && n <= SLOTS) screen_presses(n, 0);
    else if (strcmp(command, "stop") == 0) {
        stopping = 1;
        kill(game, SIGTERM);
    } else fprintf(stderr, "no such command: %s\n", command);
}

static const char *begin(const struct wanted *w, unsigned width, unsigned height)
{
    say("starting");
    const char *why = screen_start(w->folder, width, height);
    if (!why) why = heard_start(w->folder);
    if (!why && open_pads(w->user) != 0) why = "The gamepads couldn't be made";
    if (!why && (pictures_start(RATE) != 0 || sound_start() != 0)) why = "The game's picture couldn't be sent";
    if (!why) why = start_game(w);
    if (!why) say("loading");
    return why ? why : screen_watch();
}

/* Whether a game could be played here, said as an end. */
static int check(const char *folder)
{
    const struct given given[] = { { folder, 1 }, { NULL, 0 } };
    const char *why = screen_start(folder, 64, 64);
    if (!why) why = heard_start(folder);
    if (!why) why = confine(given, "/usr/bin/true");
    say_end(why != NULL, why ? why : "ready");
    return why != NULL;
}

int main(int argc, char **argv)
{
    if (argc == 3 && strcmp(argv[1], "check") == 0) return wire_open() != 0 || check(argv[2]);
    if (argc != 8) {
        fprintf(stderr, "dolphin-player <program> <its folder> <game> <Dolphin's folder> <folder> <width> <height>\n");
        return 2;
    }
    if (wire_open() != 0) return 1;
    const struct wanted w = { argv[1], argv[2], argv[3], argv[4], argv[5] };
    const char *why = begin(&w, (unsigned)atoi(argv[6]), (unsigned)atoi(argv[7]));
    if (why) {
        say_end(1, why);
        return 1;
    }
    pthread_t thread;
    if (pthread_create(&thread, NULL, await, NULL) != 0) return 1;
    char command[COMMAND_MAX];
    while (fgets(command, sizeof command, stdin)) {
        command[strcspn(command, "\n")] = 0;
        obey(command);
    }
    /* The plugin has closed its end: what it started goes with it. */
    _exit(0);
}
