#include "wire.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

static int out = -1;
static int64_t began;
static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;

static int64_t clock_us(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

int wire_open(void)
{
    began = clock_us();
    out = fcntl(STDOUT_FILENO, F_DUPFD_CLOEXEC, 10);
    return out < 0 || dup2(STDERR_FILENO, STDOUT_FILENO) < 0 ? -1 : 0;
}

int64_t wire_now(void)
{
    return clock_us() - began;
}

static void put(const void *data, size_t size)
{
    const uint8_t *at = data;
    while (size > 0) {
        ssize_t n = write(out, at, size);
        if (n < 0 && errno == EINTR) continue;
        /* The plugin has gone: so does this. */
        if (n <= 0) _exit(0);
        at += n;
        size -= (size_t)n;
    }
}

void wire_send(int kind, int alone, int64_t time, const void *data, size_t size)
{
    uint8_t header[16] = { (uint8_t)kind, (uint8_t)alone };
    for (int i = 0; i < 8; i++) header[4 + i] = (uint8_t)((uint64_t)time >> (56 - 8 * i));
    for (int i = 0; i < 4; i++) header[12 + i] = (uint8_t)(size >> (24 - 8 * i));
    pthread_mutex_lock(&one);
    put(header, sizeof header);
    put(data, size);
    pthread_mutex_unlock(&one);
}

void say(const char *format, ...)
{
    char words[512];
    va_list args;
    va_start(args, format);
    int n = vsnprintf(words, sizeof words, format, args);
    va_end(args);
    if (n < 0) return;
    wire_send(WIRE_WORDS, 0, wire_now(), words, (size_t)n < sizeof words ? (size_t)n : sizeof words - 1);
}

void say_end(int failed, const char *why)
{
    say("%s %s", failed ? "failed" : "ended", why);
}
