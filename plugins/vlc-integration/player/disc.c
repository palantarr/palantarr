#include "disc.h"

#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <dvdread/dvd_reader.h>
#include <dvdread/ifo_read.h>
#include <libbluray/bluray.h>

#include "commands.h"

static const char UNREADABLE[] = "This isn't a Blu-ray or DVD that can be read";

#define BLOCK DVD_VIDEO_LB_LEN

/* How far apart two lengths of one title may be read as, and the shortest
 * title a place is kept in, as the player lists them: a menu's is less. */
enum { SAME_MS = 2000, TITLE_MIN_S = 60, TITLES = 512 };

/* --- The disc's bytes, from the plugin --- */

static int blocks_at(void *unused, void *to, int block, int count)
{
    (void)unused;
    int64_t got = feed_read((uint64_t)block * BLOCK, to, (size_t)count * BLOCK);
    return got < 0 ? -1 : (int)(got / BLOCK);
}

static BLURAY *open_bluray(const char *path)
{
    if (path) return bd_open(path, NULL);
    BLURAY *bluray = bd_init();
    if (bluray && bd_open_stream(bluray, NULL, blocks_at)) return bluray;
    if (bluray) bd_close(bluray);
    return NULL;
}

/* --- Whether it may be played --- */

/* The Blu-ray library's own, for VLC too, which refuses a disc for the
 * folders an encryption leaves beside its video. The plugin has read that
 * video before this runs (src/disc.rs), and it's in the clear. */
const BLURAY_DISC_INFO *bd_get_disc_info(BLURAY *bluray)
{
    static _Thread_local BLURAY_DISC_INFO clear;
    const BLURAY_DISC_INFO *(*own)(BLURAY *) = NULL;
    *(void **)&own = dlsym(RTLD_NEXT, "bd_get_disc_info");
    const BLURAY_DISC_INFO *info = own ? own(bluray) : NULL;
    if (!info) return NULL;
    clear = *info;
    clear.aacs_detected = clear.bdplus_detected = 0;
    return &clear;
}

static const char *bluray_refused(const char *disc)
{
    BLURAY *bluray = open_bluray(disc);
    if (!bluray) return UNREADABLE;
    const BLURAY_DISC_INFO *info = bd_get_disc_info(bluray);
    const char *why = NULL;
    if (!info || !info->bluray_detected) why = UNREADABLE;
    else if (info->bdj_detected && !info->bdj_handled)
        why = "This disc's menus are a Java program, and the player's Java didn't start";
    bd_close(bluray);
    return why;
}

/* What a DVD's menus are shown at: its own, or its first title's. */
static double menu_shape(dvd_reader_t *dvd, const ifo_handle_t *main)
{
    if (main->vmgi_mat->vmgm_vobs) return main->vmgi_mat->vmgm_video_attr.display_aspect_ratio ? 16.0 / 9 : 4.0 / 3;
    ifo_handle_t *title = ifoOpen(dvd, 1);
    int wide = title && title->vtsi_mat && title->vtsi_mat->vts_video_attr.display_aspect_ratio;
    if (title) ifoClose(title);
    return wide ? 16.0 / 9 : 4.0 / 3;
}

static const char *dvd_refused(const char *disc, double *shape)
{
    dvd_reader_t *dvd = DVDOpen(disc);
    if (!dvd) return UNREADABLE;
    const char *why = NULL;
    ifo_handle_t *main = ifoOpen(dvd, 0);
    if (!main || !main->vmgi_mat) why = UNREADABLE;
    if (!why) *shape = menu_shape(dvd, main);
    if (main) ifoClose(main);
    DVDClose(dvd);
    return why;
}

const char *disc_read(const char *path, struct disc *disc)
{
    *disc = (struct disc){ "bluray", 16.0 / 9 };
    const char *why = bluray_refused(path);
    if (why != UNREADABLE) return why;
    /* The DVD libraries read by themselves only what they can open. */
    if (!path) return "Of discs in a library that isn't mounted here, only a Blu-ray's image can be played";
    disc->kind = "dvd";
    return dvd_refused(path, &disc->shape);
}

/* --- Where the user got to --- */

int place_among(const struct title *titles, int count, struct place *place)
{
    int found = -1;
    for (int i = 0; i < count; i++) {
        if (!place->title) {
            if (found < 0 || titles[i].length > titles[found].length) found = i;
            continue;
        }
        if (llabs(titles[i].length - place->length) > SAME_MS) continue;
        if (found < 0 || titles[i].number == place->title) found = i;
    }
    if (found < 0) return -1;
    if (!place->title) place->time = (long long)(place->position * (double)titles[found].length);
    if (place->time < 0 || place->time >= titles[found].length) return -1;
    place->length = titles[found].length;
    place->title = titles[found].number;
    return found;
}

/* As the player numbers them without the disc's menus. */
static int bluray_titles(const char *path, struct title *titles)
{
    BLURAY *bluray = open_bluray(path);
    if (!bluray) return 0;
    int count = (int)bd_get_titles(bluray, TITLES_RELEVANT, TITLE_MIN_S), kept = 0;
    for (int i = 0; i < count && kept < TITLES; i++) {
        BLURAY_TITLE_INFO *info = bd_get_title_info(bluray, (uint32_t)i, 0);
        if (!info) continue;
        titles[kept++] = (struct title){ i, (long long)(info->duration / 90) };
        bd_free_title_info(info);
    }
    bd_close(bluray);
    return kept;
}

static int two_digits(uint8_t bcd)
{
    return (bcd >> 4) * 10 + (bcd & 15);
}

/* How long title `n` of a DVD is: its first program chain's. */
static long long dvd_length(dvd_reader_t *dvd, const title_info_t *title)
{
    ifo_handle_t *set = ifoOpen(dvd, title->title_set_nr);
    long long length = 0;
    int within = title->vts_ttn - 1;
    if (set && set->vts_ptt_srpt && set->vts_pgcit && within >= 0 && within < set->vts_ptt_srpt->nr_of_srpts &&
        set->vts_ptt_srpt->title[within].nr_of_ptts > 0) {
        int chain = set->vts_ptt_srpt->title[within].ptt[0].pgcn;
        if (chain > 0 && chain <= set->vts_pgcit->nr_of_pgci_srp) {
            const dvd_time_t *time = &set->vts_pgcit->pgci_srp[chain - 1].pgc->playback_time;
            length = (two_digits(time->hour) * 3600 + two_digits(time->minute) * 60 + two_digits(time->second)) * 1000LL;
        }
    }
    if (set) ifoClose(set);
    return length;
}

static int dvd_titles(const char *path, struct title *titles)
{
    dvd_reader_t *dvd = DVDOpen(path);
    if (!dvd) return 0;
    ifo_handle_t *main = ifoOpen(dvd, 0);
    int count = main && main->tt_srpt ? main->tt_srpt->nr_of_srpts : 0;
    if (count > TITLES) count = TITLES;
    for (int i = 0; i < count; i++) titles[i] = (struct title){ i + 1, dvd_length(dvd, &main->tt_srpt->title[i]) };
    if (main) ifoClose(main);
    DVDClose(dvd);
    return count;
}

int disc_find(const char *path, const struct disc *disc, struct place *place)
{
    static struct title titles[TITLES];
    int bluray = strcmp(disc->kind, "bluray") == 0;
    int count = bluray ? bluray_titles(path, titles) : dvd_titles(path, titles);
    return place_among(titles, count, place) >= 0;
}
