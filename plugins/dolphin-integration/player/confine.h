#ifndef CONFINE_H
#define CONFINE_H

/* The most folders and files a program may be given. */
enum { GIVEN_MAX = 8 };

struct given {
    const char *path;
    int writes;
};

/* Gives up, for good, what a game doesn't need: NULL, or why it couldn't,
 * and then none may be started. After it this process, and what it becomes,
 * can
 *   read: what it's `given` (up to a NULL path), the system's libraries;
 *   write: those of `given` that say so, and shared memory;
 *   run: the program `runs` alone, once it has become it;
 *   and open no socket but this machine's own, start no process, and
 *   signal or trace no other. */
const char *confine(const struct given *given, const char *runs);

#endif
