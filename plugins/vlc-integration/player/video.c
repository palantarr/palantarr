#include "video.h"

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define MODULE_STRING "disc-player"
#include <vlc_common.h>
#include <vlc_variables.h>

#include "picture.h"
#include "track.h"

/* The largest picture sent, a Blu-ray's own. */
enum { WIDTH_MAX = 1920, HEIGHT_MAX = 1080 };
/* Pictures a second, as the encoder plans for them: twice a film's. */
enum { RATE = 48 };

static libvlc_media_player_t *playing;
/* The first picture's width by its height. */
static double first_shape;
/* The player's own: written by it between `lock` and `display`. */
static struct {
    uint8_t *all;
    unsigned width, height;
} drawn;

/* The size the disc's picture is seen at: without the lines its codec pads
 * it with, and its pixels made square. */
static int seen_size(double *width, double *height)
{
    libvlc_video_track_t track;
    if (!picture_track(playing, &track)) return 0;
    *width = track.i_width * pixel_shape(&track);
    *height = track.i_height;
    return 1;
}

/* A disc's picture is one of a few heights, which its codec pads. */
static unsigned standard_height(unsigned padded)
{
    static const unsigned HEIGHTS[] = { 1080, 720, 576, 480 };
    for (size_t i = 0; i < sizeof HEIGHTS / sizeof *HEIGHTS; i++) {
        if (padded >= HEIGHTS[i] && padded < HEIGHTS[i] + 32) return HEIGHTS[i];
    }
    return padded;
}

static unsigned set_up(void **unused, char *chroma, unsigned *width, unsigned *height, unsigned *pitches, unsigned *lines)
{
    (void)unused;
    /* The first is opened before the player knows its size. */
    double w, h;
    if (!seen_size(&w, &h)) {
        h = standard_height(*height);
        w = h * first_shape;
    }
    double by = w / WIDTH_MAX > h / HEIGHT_MAX ? w / WIDTH_MAX : h / HEIGHT_MAX;
    if (by < 1) by = 1;
    drawn.width = (unsigned)(w / by + 0.5) & ~1u;
    drawn.height = (unsigned)(h / by + 0.5) & ~1u;
    drawn.all = malloc(planes_size(drawn.width, drawn.height));
    if (!drawn.all) return 0;
    memcpy(chroma, "I420", 4);
    *width = drawn.width;
    *height = drawn.height;
    pitches[0] = drawn.width;
    pitches[1] = pitches[2] = drawn.width / 2;
    lines[0] = drawn.height;
    lines[1] = lines[2] = drawn.height / 2;
    return 1;
}

static void clean_up(void *unused)
{
    (void)unused;
    free(drawn.all);
    drawn.all = NULL;
}

static void *draw_on(void *unused, void **at)
{
    (void)unused;
    int pitches[3];
    planes_of(drawn.all, drawn.width, drawn.height, (uint8_t **)at, pitches);
    return NULL;
}

static void shown_now(void *unused, void *picture)
{
    (void)unused;
    (void)picture;
    pictures_put(drawn.all, drawn.width, drawn.height);
}

int video_from(libvlc_media_player_t *player, double shape)
{
    playing = player;
    first_shape = shape;
    libvlc_video_set_format_callbacks(player, set_up, clean_up);
    libvlc_video_set_callbacks(player, draw_on, NULL, shown_now, NULL);
    return pictures_start(RATE);
}

/* --- The pointer --- */

/* The player's video output, held; libvlc itself takes no pointer for one
 * without a window. */
static vlc_object_t *video_output(vlc_object_t *in)
{
    vlc_object_t *found = NULL;
    vlc_list_t *children = vlc_list_children(in);
    for (int i = 0; i < children->i_count && !found; i++) {
        vlc_object_t *child = children->p_values[i].p_address;
        const char *type = child->obj.object_type;
        found = type && strcmp(type, "video output") == 0 ? vlc_object_hold(child) : video_output(child);
    }
    vlc_list_release(children);
    return found;
}

void pointer_at(libvlc_media_player_t *player, double x, double y, int pressed)
{
    static int was;
    unsigned width = 0, height = 0;
    if (libvlc_video_get_size(player, 0, &width, &height) != 0) return;
    vlc_object_t *output = video_output((vlc_object_t *)player);
    if (!output) return;
    int across = (int)(x * width), down = (int)(y * height);
    var_SetCoords(output, "mouse-moved", across, down);
    if (pressed && !was) var_SetCoords(output, "mouse-clicked", across, down);
    was = pressed;
    vlc_object_release(output);
}
