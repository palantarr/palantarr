#include "screen.h"

#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <X11/keysym.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/prctl.h>
#include <sys/random.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>

#include "picture.h"

/* How often the screen is looked at: a console shows 50 or 60 a second. */
enum { LOOKS = 60 };
enum { START_MS = 10000 };
enum { COOKIE = 16 };

static unsigned across, down;
static Display *display;
/* The game's, once it's opened: there's no window manager to place it. */
static _Atomic Window window;

/* --- Its server --- */

/* A key to the display, whatever its number, in the format Xlib reads. */
static int write_key(const char *path)
{
    static const char NAME[] = "MIT-MAGIC-COOKIE-1";
    unsigned char out[4 + 2 + 2 + sizeof NAME - 1 + 2 + COOKIE] = { 0xff, 0xff /* any family */ };
    size_t at = 6;
    out[at++] = 0;
    out[at++] = sizeof NAME - 1;
    memcpy(out + at, NAME, sizeof NAME - 1);
    at += sizeof NAME - 1;
    out[at++] = 0;
    out[at++] = COOKIE;
    if (getrandom(out + at, COOKIE, 0) != COOKIE) return -1;
    int file = open(path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (file < 0) return -1;
    ssize_t put = write(file, out, sizeof out);
    return close(file) == 0 && put == (ssize_t)sizeof out ? 0 : -1;
}

/* Becomes the X server, which says its number on `number`. */
static void serve(int number, const char *key)
{
    char fd[16], size[32];
    prctl(PR_SET_PDEATHSIG, SIGKILL);
    fcntl(number, F_SETFD, 0);
    snprintf(fd, sizeof fd, "%d", number);
    snprintf(size, sizeof size, "%ux%ux24", across, down);
    execl("/usr/bin/Xvfb", "Xvfb", "-displayfd", fd, "-screen", "0", size, "-auth", key, "-nolisten", "tcp",
          "-noreset", (char *)NULL);
    _exit(127);
}

const char *screen_start(const char *folder, unsigned width, unsigned height)
{
    char key[512], number[16] = "", name[24];
    int said[2];
    across = width & ~1u;
    down = height & ~1u;
    snprintf(key, sizeof key, "%s/screen-key", folder);
    if (write_key(key) != 0 || pipe2(said, O_CLOEXEC) != 0) return "The screen couldn't be made";
    pid_t server = fork();
    if (server < 0) return "The screen couldn't be started";
    if (server == 0) serve(said[1], key);
    close(said[1]);
    struct pollfd ready = { said[0], POLLIN, 0 };
    size_t got = 0;
    while (got < sizeof number - 1 && !memchr(number, '\n', got) && poll(&ready, 1, START_MS) > 0) {
        ssize_t n = read(said[0], number + got, sizeof number - 1 - got);
        if (n <= 0) break;
        got += (size_t)n;
    }
    close(said[0]);
    if (!memchr(number, '\n', got)) return "The screen didn't start";
    snprintf(name, sizeof name, ":%d", atoi(number));
    setenv("DISPLAY", name, 1);
    setenv("XAUTHORITY", key, 1);
    XInitThreads();
    display = XOpenDisplay(name);
    if (!display) return "The screen couldn't be reached";
    XSelectInput(display, DefaultRootWindow(display), SubstructureNotifyMask);
    return NULL;
}

/* --- What it shows --- */

/* BGRX as I420, in a picture's range (16 to 235), by BT.709. */
static void to_planes(const uint8_t *from, int stride, uint8_t *all)
{
    uint8_t *at[3];
    int pitch[3];
    planes_of(all, across, down, at, pitch);
    for (unsigned y = 0; y < down; y++) {
        const uint8_t *row = from + (size_t)y * (size_t)stride;
        uint8_t *luma = at[0] + (size_t)y * (size_t)pitch[0];
        for (unsigned x = 0; x < across; x++) {
            const uint8_t *p = row + x * 4;
            luma[x] = (uint8_t)(16 + ((4064 * p[0] + 40254 * p[1] + 11966 * p[2] + 32768) >> 16));
        }
    }
    for (unsigned y = 0; y < down / 2; y++) {
        const uint8_t *one = from + (size_t)y * 2 * (size_t)stride, *two = one + stride;
        uint8_t *u = at[1] + (size_t)y * (size_t)pitch[1], *v = at[2] + (size_t)y * (size_t)pitch[2];
        for (unsigned x = 0; x < across / 2; x++) {
            const uint8_t *p = one + x * 8, *q = two + x * 8;
            int b = p[0] + p[4] + q[0] + q[4], g = p[1] + p[5] + q[1] + q[5], r = p[2] + p[6] + q[2] + q[6];
            u[x] = (uint8_t)(128 + ((28785 * b - 22189 * g - 6596 * r + 131072) >> 18));
            v[x] = (uint8_t)(128 + ((-2639 * b - 26145 * g + 28784 * r + 131072) >> 18));
        }
    }
}

struct view {
    XShmSegmentInfo shared;
    XImage *image;
    uint8_t *before, *planes;
};

/* Has the first window opened fill the screen: it's the game's. */
static void place_window(void)
{
    XEvent told;
    while (XPending(display) > 0) {
        XNextEvent(display, &told);
        if (told.type != MapNotify || window) continue;
        window = told.xmap.window;
        XMoveResizeWindow(display, window, 0, 0, across, down);
        XFlush(display);
    }
}

static void *watch(void *of)
{
    struct view *v = of;
    size_t size = (size_t)v->image->bytes_per_line * down;
    struct timespec next;

    clock_gettime(CLOCK_MONOTONIC, &next);
    for (;;) {
        next.tv_nsec += 1000000000 / LOOKS;
        if (next.tv_nsec >= 1000000000) next.tv_nsec -= 1000000000, next.tv_sec++;
        clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &next, NULL);
        place_window();
        if (!XShmGetImage(display, DefaultRootWindow(display), v->image, 0, 0, AllPlanes)) continue;
        /* All black until the game has a window. */
        if (memcmp(v->before, v->image->data, size) == 0) continue;
        memcpy(v->before, v->image->data, size);
        to_planes(v->before, v->image->bytes_per_line, v->planes);
        pictures_put(v->planes, across, down);
    }
    return NULL;
}

const char *screen_watch(void)
{
    static struct view v;
    int screen = DefaultScreen(display);
    v.image = XShmCreateImage(display, DefaultVisual(display, screen), (unsigned)DefaultDepth(display, screen), ZPixmap,
                              NULL, &v.shared, across, down);
    if (!v.image || v.image->bits_per_pixel != 32) return "The screen can't be read";
    size_t size = (size_t)v.image->bytes_per_line * down;
    v.shared.shmid = shmget(IPC_PRIVATE, size, IPC_CREAT | 0600);
    if (v.shared.shmid < 0) return "The screen can't be read";
    v.shared.shmaddr = v.image->data = shmat(v.shared.shmid, NULL, 0);
    XShmAttach(display, &v.shared);
    XSync(display, False);
    /* Gone with the two that have it. */
    shmctl(v.shared.shmid, IPC_RMID, NULL);
    v.before = calloc(1, size);
    v.planes = malloc(planes_size(across, down));
    pthread_t thread;
    if (!v.before || !v.planes || pthread_create(&thread, NULL, watch, &v) != 0) return "The screen can't be read";
    pthread_detach(thread);
    return NULL;
}

/* --- Its keys --- */

void screen_presses(int n, int shift)
{
    if (!window) return;
    XEvent press = { .xkey = { .type = KeyPress, .display = display, .window = window, .root = DefaultRootWindow(display),
                               .time = CurrentTime, .state = shift ? ShiftMask : 0, .same_screen = True,
                               .keycode = XKeysymToKeycode(display, XK_F1 + (KeySym)(n - 1)) } };
    /* Given to whoever made the window, by no mask: drawing with OpenGL,
     * Dolphin has it listen for no keys. */
    XSendEvent(display, window, False, NoEventMask, &press);
    XFlush(display);
}
