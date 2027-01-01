/* The screen a game is shown on: an X server of the session's own, with
 * nothing else on it, and a key to it only this session has. */
#ifndef SCREEN_H
#define SCREEN_H

/* Starts one of this size, with its files in `folder`: NULL, or why not.
 * DISPLAY and XAUTHORITY say where it is from then on. */
const char *screen_start(const char *folder, unsigned width, unsigned height);
/* Sends what it shows, as it changes, from now on. */
const char *screen_watch(void);
/* Presses the function key `n`, with Shift or not, in the game's window. */
void screen_presses(int n, int shift);

#endif
