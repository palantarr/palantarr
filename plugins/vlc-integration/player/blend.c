/* A VLC module: draws a Blu-ray's menus, which come as BGRA, on an I420
 * picture. VLC's own blending has every other pair but this one, as its
 * windows leave it to the graphics card. */
#include <vlc_common.h>
#include <vlc_filter.h>
#include <vlc_picture.h>
#include <vlc_plugin.h>

/* Of a colour's red, green and blue, in 1/65536: what each gives to luma and
 * to the two chromas, at a picture's range (16 to 235). */
struct matrix {
    int y[3], u[3], v[3];
};
static const struct matrix BT601 = { { 16829, 33039, 6416 }, { -9714, -19070, 28784 }, { 28784, -24103, -4681 } };
static const struct matrix BT709 = { { 11966, 40254, 4064 }, { -6596, -22189, 28785 }, { 28784, -26145, -2639 } };

static int of(const int by[3], const uint8_t *bgra, int from)
{
    return from + ((by[0] * bgra[2] + by[1] * bgra[1] + by[2] * bgra[0] + 32768) >> 16);
}

static void mix(uint8_t *at, int colour, int alpha)
{
    int sum = *at * (255 - alpha) + colour * alpha + 127;
    *at = (uint8_t)(sum / 255);
}

static void blend(filter_t *filter, picture_t *to, const picture_t *from, int x, int y, int alpha)
{
    const video_format_t *out = &filter->fmt_out.video, *in = &filter->fmt_in.video;
    const struct matrix *m = out->i_visible_height > 576 ? &BT709 : &BT601;
    int across = (int)in->i_visible_width, down = (int)in->i_visible_height;
    if (across > (int)out->i_visible_width - x) across = (int)out->i_visible_width - x;
    if (down > (int)out->i_visible_height - y) down = (int)out->i_visible_height - y;
    for (int row = y < 0 ? -y : 0; row < down; row++) {
        const uint8_t *bgra = from->p[0].p_pixels + ((int)in->i_y_offset + row) * from->p[0].i_pitch + in->i_x_offset * 4;
        int line = (int)out->i_y_offset + y + row;
        uint8_t *lumas = to->p[0].p_pixels + line * to->p[0].i_pitch;
        uint8_t *us = to->p[1].p_pixels + line / 2 * to->p[1].i_pitch;
        uint8_t *vs = to->p[2].p_pixels + line / 2 * to->p[2].i_pitch;
        for (int i = x < 0 ? -x : 0; i < across; i++) {
            const uint8_t *pixel = bgra + i * 4;
            int a = pixel[3] * alpha / 255, column = (int)out->i_x_offset + x + i;
            if (a == 0) continue;
            mix(lumas + column, of(m->y, pixel, 16), a);
            if ((line | column) & 1) continue;
            mix(us + column / 2, of(m->u, pixel, 128), a);
            mix(vs + column / 2, of(m->v, pixel, 128), a);
        }
    }
}

static int open_blend(vlc_object_t *object)
{
    filter_t *filter = (filter_t *)object;
    if (filter->fmt_in.video.i_chroma != VLC_CODEC_BGRA || filter->fmt_out.video.i_chroma != VLC_CODEC_I420)
        return VLC_EGENERIC;
    filter->pf_video_blend = blend;
    return VLC_SUCCESS;
}

vlc_module_begin()
    set_description("Draws BGRA on I420")
    set_capability("video blending", 50)
    set_callbacks(open_blend, NULL)
vlc_module_end()
