/* A module of VLC's that reads a disc from its plugin (commands.h), at
 * `fed://`. VLC's own way to be fed reads ahead of a disc's jumps, and
 * stops for good at some. */
#include <vlc_common.h>
#include <vlc_access.h>
#include <vlc_plugin.h>

#include "commands.h"

struct access_sys_t {
    const struct feed *feed;
    uint64_t at;
};

static ssize_t Read(stream_t *access, void *to, size_t size)
{
    struct access_sys_t *sys = access->p_sys;
    int64_t got = sys->feed->read(sys->at, to, size);
    if (got > 0) sys->at += (uint64_t)got;
    return got < 0 ? 0 : (ssize_t)got;
}

static int Seek(stream_t *access, uint64_t to)
{
    struct access_sys_t *sys = access->p_sys;
    sys->at = to;
    return VLC_SUCCESS;
}

static int Control(stream_t *access, int what, va_list args)
{
    struct access_sys_t *sys = access->p_sys;
    switch (what) {
    case STREAM_CAN_SEEK:
    /* So it's read as it's asked for: what's been read is kept already. */
    case STREAM_CAN_FASTSEEK:
    case STREAM_CAN_PAUSE:
    case STREAM_CAN_CONTROL_PACE:
        *va_arg(args, bool *) = true;
        return VLC_SUCCESS;
    case STREAM_GET_SIZE:
        *va_arg(args, uint64_t *) = sys->feed->size();
        return VLC_SUCCESS;
    case STREAM_GET_PTS_DELAY:
        *va_arg(args, int64_t *) = INT64_C(1000) * var_InheritInteger(access, "disc-caching");
        return VLC_SUCCESS;
    case STREAM_SET_PAUSE_STATE:
        return VLC_SUCCESS;
    default:
        return VLC_EGENERIC;
    }
}

static int Open(vlc_object_t *object)
{
    stream_t *access = (stream_t *)object;
    const struct feed *feed = var_InheritAddress(object, FEED);
    struct access_sys_t *sys = feed ? vlc_obj_calloc(object, 1, sizeof *sys) : NULL;
    if (!sys) return VLC_EGENERIC;
    sys->feed = feed;
    access->p_sys = sys;
    access->pf_read = Read;
    access->pf_seek = Seek;
    access->pf_control = Control;
    return VLC_SUCCESS;
}

vlc_module_begin()
    set_description("A disc its plugin reads")
    set_capability("access", 0)
    add_shortcut("fed")
    set_callbacks(Open, NULL)
vlc_module_end()
