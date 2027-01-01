/* What a game sounds like: its program writes to ALSA, which writes to a
 * named pipe read here as fast as it's heard, and that keeps its time. */
#ifndef HEARD_H
#define HEARD_H

/* Makes the pipe in `folder`, and sends what comes: NULL, or why not.
 * ALSA_CONFIG_PATH says where it is from then on. */
const char *heard_start(const char *folder);

#endif
