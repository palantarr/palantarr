#include "picture.h"

#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <turbojpeg.h>
#include <x264.h>

#include "wire.h"

/* How many are sent and not yet shown before the next waits. */
enum { UNSHOWN_MAX = 4 };
enum { JPEG_QUALITY = 85 };
enum { KBPS_MAX = 12000 };
/* Pictures a second, as the encoder plans for them. */
static int rate;

struct planes {
    uint8_t *all;
    unsigned width, height;
};

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
/* Under `lock`: the last picture shown, and what's asked of the encoder. */
static struct planes last;
static int64_t last_at;
static int is_new, wants_alone, reopen, unshown;
static int64_t sent_at[UNSHOWN_MAX];
static enum picture_codec codec;

size_t planes_size(unsigned width, unsigned height)
{
    return (size_t)width * height * 3 / 2;
}

void planes_of(uint8_t *all, unsigned width, unsigned height, uint8_t *at[3], int pitches[3])
{
    at[0] = all;
    at[1] = all + (size_t)width * height;
    at[2] = at[1] + (size_t)(width / 2) * (height / 2);
    pitches[0] = (int)width;
    pitches[1] = pitches[2] = (int)width / 2;
}

/* --- From the program --- */

void pictures_put(const uint8_t *all, unsigned width, unsigned height)
{
    size_t size = planes_size(width, height);
    pthread_mutex_lock(&lock);
    if (last.width != width || last.height != height) {
        free(last.all);
        last = (struct planes){ malloc(size), width, height };
    }
    if (last.all) {
        memcpy(last.all, all, size);
        last_at = wire_now();
        is_new = 1;
        pthread_cond_signal(&changed);
    }
    pthread_mutex_unlock(&lock);
}

/* --- To the plugin --- */

struct encoder {
    enum picture_codec codec;
    unsigned width, height;
    x264_t *x264;
    tjhandle jpeg;
    int64_t count;
};

static void encoder_close(struct encoder *e)
{
    if (e->x264) x264_encoder_close(e->x264);
    if (e->jpeg) tjDestroy(e->jpeg);
    *e = (struct encoder){ 0 };
}

/* The codec's full name, as a browser is told it. */
static void say_h264(struct encoder *e)
{
    x264_nal_t *nals;
    int count;
    if (x264_encoder_headers(e->x264, &nals, &count) < 0) return;
    for (int i = 0; i < count; i++) {
        if (nals[i].i_type != NAL_SPS) continue;
        const uint8_t *sps = nals[i].p_payload + (nals[i].b_long_startcode ? 5 : 4);
        say("picture avc1.%02X%02X%02X %u %u", sps[0], sps[1], sps[2], e->width, e->height);
    }
}

static int encoder_open(struct encoder *e, enum picture_codec as, unsigned width, unsigned height)
{
    encoder_close(e);
    *e = (struct encoder){ .codec = as, .width = width, .height = height };
    if (as == PICTURE_JPEG) {
        e->jpeg = tjInitCompress();
        if (e->jpeg) say("picture jpeg %u %u", width, height);
        return e->jpeg != NULL;
    }
    x264_param_t p;
    x264_param_default_preset(&p, "veryfast", "zerolatency");
    p.i_width = (int)width;
    p.i_height = (int)height;
    p.i_csp = X264_CSP_I420;
    p.i_threads = 2;
    p.i_fps_num = (uint32_t)rate;
    p.i_fps_den = 1;
    p.i_keyint_max = X264_KEYINT_MAX_INFINITE;
    p.b_repeat_headers = 1;
    p.b_annexb = 1;
    p.i_log_level = X264_LOG_WARNING;
    p.rc.i_rc_method = X264_RC_CRF;
    p.rc.f_rf_constant = 21;
    p.rc.i_vbv_max_bitrate = KBPS_MAX;
    p.rc.i_vbv_buffer_size = KBPS_MAX / 4;
    p.vui.i_colmatrix = p.vui.i_colorprim = p.vui.i_transfer = height > 576 ? 1 : 2;
    x264_param_apply_profile(&p, "main");
    e->x264 = x264_encoder_open(&p);
    if (e->x264) say_h264(e);
    return e->x264 != NULL;
}

static void send_h264(struct encoder *e, uint8_t *all, int64_t at, int alone)
{
    x264_picture_t in, out;
    x264_nal_t *nals;
    int count;
    x264_picture_init(&in);
    in.i_type = alone ? X264_TYPE_IDR : X264_TYPE_AUTO;
    in.i_pts = e->count++;
    in.img.i_csp = X264_CSP_I420;
    in.img.i_plane = 3;
    planes_of(all, e->width, e->height, in.img.plane, in.img.i_stride);
    int size = x264_encoder_encode(e->x264, &nals, &count, &in, &out);
    if (size > 0) wire_send(WIRE_PICTURE, out.b_keyframe, at, nals[0].p_payload, (size_t)size);
}

static void send_jpeg(struct encoder *e, uint8_t *all, int64_t at)
{
    const uint8_t *planes[3];
    int pitches[3];
    unsigned char *data = NULL;
    unsigned long size = 0;
    planes_of(all, e->width, e->height, (uint8_t **)planes, pitches);
    if (tjCompressFromYUVPlanes(e->jpeg, planes, (int)e->width, pitches, (int)e->height, TJSAMP_420, &data, &size,
                                JPEG_QUALITY, TJFLAG_FASTDCT) == 0)
        wire_send(WIRE_PICTURE, 1, at, data, size);
    tjFree(data);
}

static void *encode(void *unused)
{
    struct encoder e = { 0 };
    uint8_t *mine = NULL;
    size_t room = 0;
    for (;;) {
        pthread_mutex_lock(&lock);
        while (codec == PICTURE_NONE || !last.all || !(is_new || wants_alone) || unshown >= UNSHOWN_MAX)
            pthread_cond_wait(&changed, &lock);
        size_t size = planes_size(last.width, last.height);
        if (size > room) {
            free(mine);
            mine = malloc(size);
            room = mine ? size : 0;
        }
        if (mine) memcpy(mine, last.all, size);
        unsigned width = last.width, height = last.height;
        enum picture_codec as = codec;
        int alone = wants_alone, again = reopen;
        /* One sent again is of now: its first time has been shown. */
        int64_t at = is_new ? last_at : wire_now();
        is_new = wants_alone = reopen = 0;
        sent_at[unshown++] = at;
        pthread_mutex_unlock(&lock);
        if (!mine) continue;
        if (again || e.codec != as || e.width != width || e.height != height) {
            if (!encoder_open(&e, as, width, height)) say_end(1, "The picture couldn't be encoded");
            alone = 1;
        }
        if (e.x264) send_h264(&e, mine, at, alone);
        else if (e.jpeg) send_jpeg(&e, mine, at);
    }
    return unused;
}

int pictures_start(int a_second)
{
    pthread_t thread;
    rate = a_second;
    return pthread_create(&thread, NULL, encode, NULL) == 0 ? pthread_detach(thread) : -1;
}

void pictures_as(enum picture_codec as)
{
    pthread_mutex_lock(&lock);
    codec = as;
    reopen = 1;
    pthread_mutex_unlock(&lock);
    pictures_fresh();
}

void pictures_fresh(void)
{
    pthread_mutex_lock(&lock);
    wants_alone = 1;
    unshown = 0;
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
}

void pictures_shown(int64_t time)
{
    pthread_mutex_lock(&lock);
    int left = 0;
    for (int i = 0; i < unshown; i++) {
        if (sent_at[i] > time) sent_at[left++] = sent_at[i];
    }
    unshown = left;
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
}
