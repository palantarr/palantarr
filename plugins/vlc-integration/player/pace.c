/* A module of VLC's that holds a disc's reading to the time it plays in.
 * VLC paces it by the film's own clock, which begins only once its sound
 * and picture are set up: read from a fast disk, a menu was 20 seconds
 * ahead by then, and what was chosen in it showed after those. */
#include <vlc_common.h>
#include <vlc_demux.h>
#include <vlc_plugin.h>

enum { WAIT = 10000 };
/* How far ahead of the clock it may read, in microseconds. The disc says
 * its time at each whole picture, so to a second or so. */
#define AHEAD INT64_C(1500000)

struct demux_sys_t {
    /* Where its time was, and when: what's read since is measured from there. */
    int64_t from, since, last;
};

/* Whether what's read next is due already. */
static bool due(demux_t *filter)
{
    struct demux_sys_t *sys = filter->p_sys;
    int64_t time, now = mdate();
    if (demux_Control(filter->p_next, DEMUX_GET_TIME, &time) != VLC_SUCCESS) return true;
    /* Back, or far on: another title, or another place in it. */
    if (time < sys->last || time > sys->last + 2 * AHEAD) {
        sys->from = time;
        sys->since = now;
    }
    sys->last = time;
    return time - sys->from <= now - sys->since + AHEAD;
}

static int Demux(demux_t *filter)
{
    if (due(filter)) return demux_Demux(filter->p_next);
    msleep(WAIT);
    return VLC_DEMUXER_SUCCESS;
}

/* The disc's own, some of which it answers in its `info` alone. */
static int Control(demux_t *filter, int what, va_list args)
{
    demux_t *disc = filter->p_next;
    va_list again;
    va_copy(again, args);
    int answer = demux_vaControl(disc, what, args);
    if (answer != VLC_SUCCESS) {
        answer = VLC_SUCCESS;
        if (what == DEMUX_TEST_AND_CLEAR_FLAGS) {
            unsigned *flags = va_arg(again, unsigned *), asked = *flags;
            *flags = disc->info.i_update & asked;
            disc->info.i_update &= ~asked;
        } else if (what == DEMUX_GET_TITLE) {
            *va_arg(again, int *) = disc->info.i_title;
        } else if (what == DEMUX_GET_SEEKPOINT) {
            *va_arg(again, int *) = disc->info.i_seekpoint;
        } else {
            answer = VLC_EGENERIC;
        }
    }
    va_end(again);
    return answer;
}

static int Open(vlc_object_t *object)
{
    demux_t *filter = (demux_t *)object;
    filter->p_sys = vlc_obj_calloc(object, 1, sizeof *filter->p_sys);
    if (!filter->p_sys) return VLC_ENOMEM;
    filter->p_sys->since = mdate();
    filter->pf_demux = Demux;
    filter->pf_control = Control;
    return VLC_SUCCESS;
}

vlc_module_begin()
    set_description("Reads a disc no faster than it plays")
    set_capability("demux_filter", 0)
    add_shortcut("disc_pace")
    set_callbacks(Open, NULL)
vlc_module_end()
