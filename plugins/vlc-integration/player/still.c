#include "still.h"

#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>

#include <libbluray/bluray.h>
#include <libbluray/filesystem.h>
#include <turbojpeg.h>
#include <vlc/vlc.h>

#include "disc.h"
#include "track.h"

static const char NOTHING[] = "There's no picture in it to show as its cover";

/* How far through its film it's looked at, in tenths of a percent: first
 * past the logos, then on for one that opens dark. */
static const int PLACES[] = { 100, 200, 350, 500, 700 };
/* A frame is taken once a few have been shown or a moment has passed since
 * the first: what's decoded just after a jump can be broken. */
enum { SETTLED = 4, SETTLES_MS = 600 };
/* How long a place may take to show anything, and all of it together: the
 * plugin stops waiting a little later (src/still.rs). */
enum { SHOWS_MS = 5000, ALL_MS = 11000 };
enum { QUALITY = 88, PICTURE_BYTES_MAX = 16 << 20, SIDE_MAX = 8192 };

static long long now_ms(void)
{
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return now.tv_sec * 1000LL + now.tv_nsec / 1000000;
}

/* --- Pictures --- */

static int luma(const uint8_t *pixel)
{
    return (29 * pixel[0] + 150 * pixel[1] + 77 * pixel[2]) >> 8;
}

double still_detail(const struct pixels *picture, int *enough)
{
    size_t count = (size_t)picture->width * picture->height;
    double sum = 0, squares = 0;
    for (size_t i = 0; i < count; i++) {
        int y = luma(picture->at + i * 4);
        sum += y;
        squares += (double)y * y;
    }
    double mean = count ? sum / count : 0;
    double detail = count ? sqrt(fmax(0, squares / count - mean * mean)) : 0;
    *enough = mean > 24 && mean < 235 && detail > 16;
    return detail;
}

/* One pixel of the smaller picture: the mean of those it's in place of. */
static void averaged(const struct pixels *from, unsigned x0, unsigned x1, unsigned y0, unsigned y1, uint8_t *to)
{
    unsigned long long sums[3] = { 0 };
    for (unsigned y = y0; y < y1; y++) {
        const uint8_t *pixel = from->at + ((size_t)y * from->width + x0) * 4;
        for (unsigned x = x0; x < x1; x++, pixel += 4)
            for (int c = 0; c < 3; c++) sums[c] += pixel[c];
    }
    unsigned long long count = (unsigned long long)(x1 - x0) * (y1 - y0);
    for (int c = 0; c < 3; c++) to[c] = (uint8_t)((sums[c] + count / 2) / count);
    to[3] = 0;
}

struct pixels still_sized(const struct pixels *from, unsigned width, unsigned height, double shape)
{
    struct pixels to = { 0 };
    if (width > from->width) width = from->width;
    if (height > from->height) height = from->height;
    if (!width || !height || !(shape > 0.05 && shape < 20)) return to;
    /* No side is made longer than it was. */
    double w = width, h = width / shape;
    if (h > height) {
        h = height;
        w = h * shape;
    }
    double by = fmax(1, fmax(w, h) / STILL_LONG);
    to.width = (unsigned)fmax(1, round(w / by));
    to.height = (unsigned)fmax(1, round(h / by));
    to.at = malloc((size_t)to.width * to.height * 4);
    if (!to.at) return (struct pixels){ 0 };
    for (unsigned y = 0; y < to.height; y++) {
        unsigned y0 = (unsigned)((unsigned long long)y * height / to.height);
        unsigned y1 = (unsigned)((unsigned long long)(y + 1) * height / to.height);
        for (unsigned x = 0; x < to.width; x++) {
            unsigned x0 = (unsigned)((unsigned long long)x * width / to.width);
            unsigned x1 = (unsigned)((unsigned long long)(x + 1) * width / to.width);
            averaged(from, x0, x1 > x0 ? x1 : x0 + 1, y0, y1 > y0 ? y1 : y0 + 1, to.at + ((size_t)y * to.width + x) * 4);
        }
    }
    return to;
}

/* `picture` as `folder`'s STILL_NAME; 0 when it couldn't be written. */
static int written(const struct pixels *picture, const char *folder)
{
    tjhandle encoder = tjInitCompress();
    unsigned char *jpeg = NULL;
    unsigned long size = 0;
    char *name = NULL;
    int done = encoder && tjCompress2(encoder, picture->at, (int)picture->width, 0, (int)picture->height, TJPF_BGRX,
                                      &jpeg, &size, TJSAMP_420, QUALITY, 0) == 0;
    if (done) done = asprintf(&name, "%s/" STILL_NAME, folder) > 0;
    FILE *file = done ? fopen(name, "wb") : NULL;
    done = file && fwrite(jpeg, size, 1, file) == 1;
    if (file && fclose(file) != 0) done = 0;
    free(name);
    tjFree(jpeg);
    if (encoder) tjDestroy(encoder);
    return done;
}

/* --- The picture a disc brings --- */

static int is_jpeg(const char *name)
{
    const char *dot = strrchr(name, '.');
    return dot && (strcasecmp(dot, ".jpg") == 0 || strcasecmp(dot, ".jpeg") == 0);
}

/* The JPEG `bytes`, decoded by `decoder` in place of `best` when it's
 * larger. */
static void decoded(tjhandle decoder, const uint8_t *bytes, size_t size, struct pixels *best)
{
    int width, height, sampling, colours;
    if (tjDecompressHeader3(decoder, bytes, size, &width, &height, &sampling, &colours) != 0) return;
    if (width < 1 || height < 1 || width > SIDE_MAX || height > SIDE_MAX) return;
    if ((size_t)width * (size_t)height <= (size_t)best->width * best->height) return;
    uint8_t *at = malloc((size_t)width * (size_t)height * 4);
    if (at && tjDecompress2(decoder, bytes, size, at, width, 0, height, TJPF_BGRX, 0) == 0) {
        free(best->at);
        *best = (struct pixels){ at, (unsigned)width, (unsigned)height };
    } else {
        free(at);
    }
}

/* As `decoded`, by a decoder of its own: one that's met a broken picture
 * refuses the whole ones after it. */
static void larger(const uint8_t *bytes, size_t size, struct pixels *best)
{
    tjhandle decoder = tjInitDecompress();
    if (!decoder) return;
    decoded(decoder, bytes, size, best);
    tjDestroy(decoder);
}

/* The largest of the pictures a Blu-ray has of itself, for a player to list
 * it by; none when it has none. */
static struct pixels disc_picture(const char *path)
{
    static const char FOLDER[] = "BDMV/META/DL";
    struct pixels best = { 0 };
    BLURAY *bluray = bd_open(path, NULL);
    struct bd_dir_s *folder = bluray ? bd_open_dir(bluray, FOLDER) : NULL;
    BD_DIRENT entry;
    while (folder && folder->read(folder, &entry) == 0) {
        char name[sizeof FOLDER + sizeof entry.d_name + 1];
        void *bytes = NULL;
        int64_t size = 0;
        if (!is_jpeg(entry.d_name)) continue;
        snprintf(name, sizeof name, "%s/%s", FOLDER, entry.d_name);
        if (bd_read_file(bluray, name, &bytes, &size) && size > 0 && size <= PICTURE_BYTES_MAX)
            larger(bytes, (size_t)size, &best);
        free(bytes);
    }
    if (folder) folder->close(folder);
    if (bluray) bd_close(bluray);
    return best;
}

/* --- A frame of it --- */

/* What the player draws on, by its own thread, and what's been shown. */
static struct {
    pthread_mutex_t held;
    pthread_cond_t changed;
    struct pixels drawn, frame;
    int shown, over;
    long long first;
} screen = { .held = PTHREAD_MUTEX_INITIALIZER, .changed = PTHREAD_COND_INITIALIZER };

static unsigned set_up(void **unused, char *chroma, unsigned *width, unsigned *height, unsigned *pitches, unsigned *lines)
{
    (void)unused;
    if (*width > SIDE_MAX || *height > SIDE_MAX) return 0;
    screen.drawn = (struct pixels){ malloc((size_t)*width * *height * 4), *width, *height };
    if (!screen.drawn.at) return 0;
    memcpy(chroma, "RV32", 4);
    *pitches = *width * 4;
    *lines = *height;
    return 1;
}

static void clean_up(void *unused)
{
    (void)unused;
    free(screen.drawn.at);
    screen.drawn.at = NULL;
}

static void *draw_on(void *unused, void **at)
{
    (void)unused;
    *at = screen.drawn.at;
    return NULL;
}

/* Keeps the frame that's shown, until one is settled. */
static void shown_now(void *unused, void *picture)
{
    (void)unused;
    (void)picture;
    pthread_mutex_lock(&screen.held);
    int settled = screen.shown >= SETTLED || (screen.shown && now_ms() - screen.first >= SETTLES_MS);
    if (!settled) {
        size_t size = (size_t)screen.drawn.width * screen.drawn.height * 4;
        uint8_t *at = realloc(screen.frame.at, size);
        if (at) {
            memcpy(at, screen.drawn.at, size);
            screen.frame = (struct pixels){ at, screen.drawn.width, screen.drawn.height };
            if (!screen.shown++) screen.first = now_ms();
        }
    }
    pthread_cond_signal(&screen.changed);
    pthread_mutex_unlock(&screen.held);
}

static void on_end(const struct libvlc_event_t *event, void *unused)
{
    (void)event;
    (void)unused;
    pthread_mutex_lock(&screen.held);
    screen.over = 1;
    pthread_cond_signal(&screen.changed);
    pthread_mutex_unlock(&screen.held);
}

/* Waits for a settled frame, until `latest`: whether there's one. */
static int frame_by(long long latest)
{
    pthread_mutex_lock(&screen.held);
    for (;;) {
        long long now = now_ms();
        int settled = screen.shown >= SETTLED || (screen.shown && now - screen.first >= SETTLES_MS);
        if (settled || screen.over || (!screen.shown && now >= latest)) break;
        struct timespec soon;
        clock_gettime(CLOCK_REALTIME, &soon);
        soon.tv_nsec += 50 * 1000000;
        if (soon.tv_nsec >= 1000000000) soon = (struct timespec){ soon.tv_sec + 1, soon.tv_nsec - 1000000000 };
        pthread_cond_timedwait(&screen.changed, &screen.held, &soon);
    }
    int shown = screen.shown;
    pthread_mutex_unlock(&screen.held);
    return shown > 0;
}

/* What's looked at, as the player opens it. */
struct film {
    const char *path;
    /* None for a video file. */
    const struct disc *disc;
    libvlc_instance_t *vlc;
};

/* The place `thousandths` through the film: a disc's longest title; 0 when
 * it can't be told. */
static int place_at(const struct film *film, int thousandths, long long length, struct place *place)
{
    *place = (struct place){ .position = thousandths / 1000.0 };
    if (film->disc) return disc_find(film->path, film->disc, place);
    place->time = length * thousandths / 1000;
    return length > 0;
}

static void option(libvlc_media_t *media, const char *format, long long value)
{
    char said[64];
    snprintf(said, sizeof said, format, value);
    libvlc_media_add_option(media, said);
}

/* The media the player opens for `place` of it. */
static libvlc_media_t *media_at(const struct film *film, const struct place *place)
{
    libvlc_media_t *file = libvlc_media_new_path(film->vlc, film->path), *media = file;
    if (!file) return NULL;
    if (film->disc) {
        int bluray = strcmp(film->disc->kind, "bluray") == 0;
        /* Its name as VLC writes one, `file://...`, by the disc's own scheme:
         * without its menus. */
        char *name = libvlc_media_get_mrl(file), *mrl = NULL;
        const char *path = name ? strstr(name, "://") : NULL;
        media = path && asprintf(&mrl, "%s%s", bluray ? "bluray" : "dvdsimple", path) > 0
            ? libvlc_media_new_location(film->vlc, mrl) : NULL;
        free(mrl);
        libvlc_free(name);
        libvlc_media_release(file);
        if (!media) return NULL;
        if (bluray) libvlc_media_add_option(media, ":no-bluray-menu");
        option(media, ":title=%lld", bluray ? place->title : place->title - 1);
    }
    option(media, ":start-time=%lld", place->time / 1000);
    return media;
}

/* The frame at `place`, by `latest`, as it's seen; none when nothing's
 * shown there. */
static struct pixels frame_at(const struct film *film, const struct place *place, long long latest)
{
    struct pixels seen = { 0 };
    libvlc_media_t *media = media_at(film, place);
    libvlc_media_player_t *player = media ? libvlc_media_player_new_from_media(media) : NULL;
    if (media) libvlc_media_release(media);
    if (!player) return seen;
    screen.shown = screen.over = 0;
    libvlc_event_manager_t *events = libvlc_media_player_event_manager(player);
    libvlc_event_attach(events, libvlc_MediaPlayerEndReached, on_end, NULL);
    libvlc_event_attach(events, libvlc_MediaPlayerEncounteredError, on_end, NULL);
    libvlc_video_set_format_callbacks(player, set_up, clean_up);
    libvlc_video_set_callbacks(player, draw_on, NULL, shown_now, NULL);
    if (libvlc_media_player_play(player) == 0 && frame_by(latest)) {
        libvlc_video_track_t track = { 0 };
        unsigned width = screen.frame.width, height = screen.frame.height;
        double pixel = 1;
        if (picture_track(player, &track)) {
            /* A picture taken on its side is turned as it's drawn. */
            int turned = track.i_orientation >= libvlc_video_orient_left_top;
            width = turned ? track.i_height : track.i_width;
            height = turned ? track.i_width : track.i_height;
            pixel = turned ? 1 / pixel_shape(&track) : pixel_shape(&track);
        }
        seen = still_sized(&screen.frame, width, height, height ? pixel * width / height : 0);
    }
    libvlc_media_player_stop(player);
    libvlc_media_player_release(player);
    return seen;
}

/* How long a video file is, by `latest`; 0 when it doesn't say. */
static long long length_of(const struct film *film, long long latest)
{
    struct place start = { 0 };
    libvlc_media_t *media = media_at(film, &start);
    if (!media) return 0;
    if (libvlc_media_parse_with_options(media, libvlc_media_parse_local, SHOWS_MS) == 0) {
        while (libvlc_media_get_parsed_status(media) == 0 && now_ms() < latest)
            nanosleep(&(struct timespec){ .tv_nsec = 20 * 1000000 }, NULL);
    }
    long long length = libvlc_media_get_duration(media);
    libvlc_media_release(media);
    return length > 0 ? length : 0;
}

/* The first frame with enough to see, or else the one with the most. */
static struct pixels best_frame(const struct film *film)
{
    struct pixels best = { 0 };
    double most = 0;
    int enough = 0;
    long long latest = now_ms() + ALL_MS;
    long long length = film->disc ? 0 : length_of(film, now_ms() + SHOWS_MS);
    for (size_t i = 0; i < sizeof PLACES / sizeof *PLACES && !enough && now_ms() < latest; i++) {
        struct place place;
        /* One that can't say how long it is is looked at from its start. */
        int known = place_at(film, PLACES[i], length, &place);
        if (!known && i > 0) break;
        if (!known && film->disc) place = (struct place){ .title = 1 };
        long long by = now_ms() + SHOWS_MS;
        struct pixels frame = frame_at(film, &place, by < latest ? by : latest);
        double detail = frame.at ? still_detail(&frame, &enough) : 0;
        if (detail > most) {
            free(best.at);
            best = frame;
            most = detail;
        } else {
            free(frame.at);
        }
    }
    return best;
}

/* --- Its cover --- */

static libvlc_instance_t *quiet_vlc(void)
{
    static const char *const ARGS[] = {
        "--no-audio", "--aout=dummy", "--no-spu", "--no-osd", "--no-stats", "--no-media-library", "--no-lua", "--no-interact",
        "--no-video-title-show", "--no-metadata-network-access", "--no-sub-autodetect-file", "--avcodec-hw=none",
        "--file-caching=300", "--disc-caching=300",
    };
    return libvlc_new(sizeof ARGS / sizeof *ARGS, ARGS);
}

const char *still(const char *path, const char *folder)
{
    struct disc disc;
    struct stat is;
    struct pixels picture = { 0 };
    const char *why = disc_read(path, &disc);
    int video = why && stat(path, &is) == 0 && S_ISREG(is.st_mode);
    if (why && !video) return why;
    if (!video && strcmp(disc.kind, "bluray") == 0) {
        struct pixels own = disc_picture(path);
        if (own.at) picture = still_sized(&own, own.width, own.height, (double)own.width / own.height);
        free(own.at);
    }
    if (!picture.at) {
        struct film film = { path, video ? NULL : &disc, quiet_vlc() };
        if (!film.vlc) return "The player didn't start";
        picture = best_frame(&film);
    }
    if (!picture.at) return NOTHING;
    why = written(&picture, folder) ? NULL : "The cover couldn't be written";
    free(picture.at);
    return why;
}
