#include "commands.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "wire.h"

/* What's asked for at once, and how many of those are kept. */
enum { PART = 1 << 20, PARTS = 24 };

struct waiting {
    struct waiting *next;
    char line[COMMAND_MAX];
};

struct part {
    /* Which of the disc's it is, and when it was last read. */
    uint64_t number, used;
    int64_t size;
    uint8_t *bytes;
};

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
/* Under `lock`. */
static struct waiting *first, **last = &first;
static int closed;
/* The answer awaited: where it goes, how many bytes at most, and how many
 * came (-1 none), once `answered`. */
static uint8_t *awaited;
static int64_t awaited_size, came;
static int answered;

/* Takes `count` bytes as the answer awaited; 0 when there are no more. */
static int take_data(int64_t count)
{
    pthread_mutex_lock(&lock);
    uint8_t *to = answered ? NULL : awaited;
    int64_t room = awaited_size;
    pthread_mutex_unlock(&lock);
    if (count > 0 && (!to || count > room || fread(to, 1, (size_t)count, stdin) != (size_t)count)) return 0;
    pthread_mutex_lock(&lock);
    came = count;
    answered = 1;
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
    return 1;
}

static void *hear(void *unused)
{
    char line[COMMAND_MAX];
    long long count;
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        if (sscanf(line, "data %lld", &count) == 1) {
            if (!take_data(count)) break;
            continue;
        }
        struct waiting *one = calloc(1, sizeof *one);
        if (!one) break;
        memcpy(one->line, line, sizeof line);
        pthread_mutex_lock(&lock);
        *last = one;
        last = &one->next;
        pthread_cond_broadcast(&changed);
        pthread_mutex_unlock(&lock);
    }
    pthread_mutex_lock(&lock);
    closed = 1;
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
    return unused;
}

int commands_open(void)
{
    pthread_t thread;
    if (pthread_create(&thread, NULL, hear, NULL) != 0) return -1;
    return pthread_detach(thread);
}

int command_next(char line[COMMAND_MAX])
{
    pthread_mutex_lock(&lock);
    while (!first && !closed) pthread_cond_wait(&changed, &lock);
    /* Closed, what still waits doesn't matter any more. */
    struct waiting *one = closed ? NULL : first;
    if (one) {
        first = one->next;
        if (!first) last = &first;
    }
    pthread_mutex_unlock(&lock);
    if (one) memcpy(line, one->line, COMMAND_MAX);
    free(one);
    return one != NULL;
}

/* --- A disc the plugin reads --- */

static uint64_t disc_size;
/* One read at a time. */
static pthread_mutex_t reading = PTHREAD_MUTEX_INITIALIZER;
static struct part parts[PARTS];
static uint64_t reads;

void feed_open(uint64_t size)
{
    disc_size = size;
}

uint64_t feed_size(void)
{
    return disc_size;
}

/* `size` bytes from `from`, asked of the plugin. */
static int64_t ask(uint64_t from, uint8_t *to, int64_t size)
{
    pthread_mutex_lock(&lock);
    awaited = to;
    awaited_size = size;
    answered = 0;
    pthread_mutex_unlock(&lock);
    say("read %llu %lld", (unsigned long long)from, (long long)size);
    pthread_mutex_lock(&lock);
    while (!answered && !closed) pthread_cond_wait(&changed, &lock);
    int64_t got = answered ? came : -1;
    awaited = NULL;
    pthread_mutex_unlock(&lock);
    return got == size ? got : -1;
}

/* The disc's part `number`, kept or asked for in place of the one longest
 * unread; NULL when it can't be had. */
static const struct part *part_of(uint64_t number)
{
    struct part *oldest = &parts[0];
    for (int i = 0; i < PARTS; i++) {
        if (parts[i].size > 0 && parts[i].number == number) {
            parts[i].used = ++reads;
            return &parts[i];
        }
        if (parts[i].used < oldest->used) oldest = &parts[i];
    }
    if (!oldest->bytes && !(oldest->bytes = malloc(PART))) return NULL;
    uint64_t from = number * PART;
    int64_t size = disc_size - from < PART ? (int64_t)(disc_size - from) : PART;
    oldest->size = ask(from, oldest->bytes, size);
    oldest->number = number;
    oldest->used = ++reads;
    return oldest->size > 0 ? oldest : NULL;
}

int64_t feed_read(uint64_t from, void *to, size_t size)
{
    size_t done = 0;
    pthread_mutex_lock(&reading);
    while (done < size && from + done < disc_size) {
        const struct part *part = part_of((from + done) / PART);
        if (!part) break;
        size_t in = (size_t)((from + done) % PART), n = (size_t)part->size - in;
        if (n > size - done) n = size - done;
        memcpy((uint8_t *)to + done, part->bytes + in, n);
        done += n;
    }
    pthread_mutex_unlock(&reading);
    return done || size == 0 || from >= disc_size ? (int64_t)done : -1;
}
