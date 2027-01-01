/* What comes from the plugin: lines on stdin, each a command, or `data
 * <count>` and as many bytes, the answer to a `read` (disc_feed). They're
 * read apart from being obeyed, which may wait for those bytes. */
#ifndef COMMANDS_H
#define COMMANDS_H

#include <stddef.h>
#include <stdint.h>

/* The most a command's line holds. */
#define COMMAND_MAX 128

int commands_open(void);
/* The next command in `line`, waited for; 0 when the plugin has closed its
 * end. */
int command_next(char line[COMMAND_MAX]);

/* A disc that isn't on a volume here, `size` bytes: the plugin is asked for
 * each part as it's read. */
void feed_open(uint64_t size);
uint64_t feed_size(void);
/* Up to `size` bytes from `from` in `to`: how many, 0 at the end, -1 when
 * they can't be had. */
int64_t feed_read(uint64_t from, void *to, size_t size);
/* The two, as the player's variable of this name has them for VLC's module
 * (fed.c), which can't call into the program. */
#define FEED "disc-feed"
struct feed {
    uint64_t (*size)(void);
    int64_t (*read)(uint64_t from, void *to, size_t size);
};

#endif
