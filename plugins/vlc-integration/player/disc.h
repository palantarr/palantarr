/* What a disc is, and whether it's one that can be played. Its video is in
 * the clear: the plugin looked before the player was started, and nothing
 * here could undo an encryption. */
#ifndef DISC_H
#define DISC_H

/* Where in a disc a user got to: its title as the player numbers it, how
 * long that is and how far in they are, in milliseconds; or, with no title
 * (0), how far through its longest one, 0 to 1. */
struct place {
    int title;
    long long length, time;
    double position;
};

struct disc {
    /* VLC's name for its kind: `bluray` or `dvd`. */
    const char *kind;
    /* How many times as wide as it's high its first picture is. */
    double shape;
};

/* Reads the disc at `path`, an image or a folder, or the one the plugin
 * reads (commands.h) for none: NULL, or why it can't be played, in words
 * for the user. */
const char *disc_read(const char *path, struct disc *disc);
/* Finds `place` on the disc read: what the player opens is title `title` at
 * `time`. 0 when it isn't on it. */
int disc_find(const char *path, const struct disc *disc, struct place *place);

/* A disc's title, and how long it is. */
struct title {
    int number;
    long long length;
};
/* Which of `titles` `place` is in, its time set; -1 for none. */
int place_among(const struct title *titles, int count, struct place *place);

#endif
