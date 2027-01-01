#ifndef CONFINE_H
#define CONFINE_H

/* Gives up, for good, what playing a disc doesn't need: NULL, or why it
 * couldn't, and then nothing may be played. After it this process, its Java
 * included, can
 *   read: the disc (none when the plugin reads it, commands.h), the system's libraries and its own /proc;
 *   write: `folder`;
 *   and open no socket, start no program, signal or trace no other process. */
const char *confine(const char *disc, const char *folder);

#endif
