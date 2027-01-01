/* What a cover is made of (still.h), on films and a disc made here. */
#include "test.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include <turbojpeg.h>

#include "confine.h"
#include "still.h"

enum { WIDE = 320, HIGH = 192, SECONDS = 100 };

/* A picture `level` bright, chequered `apart` lighter and darker. */
static struct pixels chequered(unsigned width, unsigned height, int level, int apart)
{
    struct pixels made = { malloc((size_t)width * height * 4), width, height };
    if (!made.at) abort();
    for (size_t i = 0; i < (size_t)width * height; i++) {
        int light = (i % width / 16 + i / width / 16) % 2 ? apart : -apart;
        memset(made.at + i * 4, level + light, 3);
    }
    return made;
}

static size_t jpeg_of(const struct pixels *picture, uint8_t **jpeg)
{
    unsigned long size = 0;
    tjhandle encoder = tjInitCompress();
    *jpeg = NULL;
    if (tjCompress2(encoder, picture->at, (int)picture->width, 0, (int)picture->height, TJPF_BGRX, jpeg, &size,
                    TJSAMP_420, 90, 0) != 0) abort();
    tjDestroy(encoder);
    return size;
}

static void judged(void)
{
    static const struct { int level, apart, enough; const char *what; } CASES[] = {
        { 0, 0, 0, "black isn't enough to see" }, { 8, 6, 0, "nor nearly black" }, { 128, 0, 0, "nor one colour" },
        { 128, 4, 0, "nor nearly one colour" }, { 250, 5, 0, "nor nearly white" }, { 120, 60, 1, "a picture is" },
        { 40, 30, 1, "and a dark one" },
    };
    for (size_t i = 0; i < sizeof CASES / sizeof *CASES; i++) {
        int enough;
        struct pixels picture = chequered(64, 64, CASES[i].level, CASES[i].apart);
        double detail = still_detail(&picture, &enough);
        check(enough == CASES[i].enough && fabs(detail - CASES[i].apart) < 1, CASES[i].what);
        free(picture.at);
    }
}

static void is_sized(unsigned width, unsigned height, double shape, unsigned w, unsigned h, const char *what)
{
    struct pixels from = chequered(width, height, 100, 0), to = still_sized(&from, width, height, shape);
    int even = to.at && to.at[0] == 100 && to.at[((size_t)to.width * to.height - 1) * 4] == 100;
    check(even && to.width == w && to.height == h, what);
    free(from.at);
    free(to.at);
}

static void sized(void)
{
    is_sized(1920, 1080, 16.0 / 9, 1000, 563, "a cover is 1000 on its long side at most");
    is_sized(1080, 1920, 9.0 / 16, 563, 1000, "whichever that is");
    is_sized(320, 192, 320.0 / 192, 320, 192, "and a small one stays as it is");
    is_sized(720, 576, 4.0 / 3, 720, 540, "narrow pixels are made square");
    is_sized(720, 576, 16.0 / 9, 720, 405, "and wide ones");
    struct pixels from = chequered(64, 64, 50, 0);
    memset(from.at + 64 * 32 * 4, 255, 64 * 32 * 4);
    struct pixels to = still_sized(&from, 64, 32, 2);
    check(to.at && to.height == 32 && to.at[(64 * 32 - 1) * 4] == 50, "the lines a codec pads with aren't in it");
    check(!still_sized(&from, 64, 64, 0).at, "nor is one of no shape made");
    free(from.at);
    free(to.at);
}

/* --- A film --- */

static void number(FILE *to, uint32_t n)
{
    uint8_t bytes[4] = { (uint8_t)n, (uint8_t)(n >> 8), (uint8_t)(n >> 16), (uint8_t)(n >> 24) };
    fwrite(bytes, 4, 1, to);
}

static void numbers(FILE *to, const char *name, const uint32_t *all, size_t count)
{
    fwrite(name, 4, 1, to);
    number(to, (uint32_t)(count * 4));
    for (size_t i = 0; i < count; i++) number(to, all[i]);
}

/* What the film shows in its second `at`. */
struct shot {
    int until;
    int level, apart;
};

/* An AVI of a JPEG a second, by `shots`. */
static void put_film(const char *path, const struct shot *shots)
{
    static struct { uint8_t *jpeg; size_t size; } frames[SECONDS];
    static uint32_t index[SECONDS * 4];
    uint32_t held = 4;
    for (int i = 0; i < SECONDS; i++) {
        while (i >= shots->until) shots++;
        struct pixels picture = chequered(WIDE, HIGH, shots->level, shots->apart);
        frames[i].size = jpeg_of(&picture, &frames[i].jpeg);
        free(picture.at);
        uint32_t padded = (uint32_t)(frames[i].size + 1) & ~1u;
        memcpy(&index[i * 4], "00dc", 4);
        index[i * 4 + 1] = 0x10;
        index[i * 4 + 2] = held;
        index[i * 4 + 3] = (uint32_t)frames[i].size;
        held += 8 + padded;
    }
    const uint32_t main[14] = { 1000000, 0, 0, 0x10, SECONDS, 0, 1, 1 << 20, WIDE, HIGH };
    uint32_t stream[14] = { 0, 0, 0, 0, 0, 1, 1, 0, SECONDS, 1 << 20, 0xffffffff, 0, 0, WIDE | HIGH << 16 };
    uint32_t format[10] = { 40, WIDE, HIGH, 1 | 24 << 16, 0, WIDE * HIGH * 3 };
    memcpy(&stream[0], "vids", 4);
    memcpy(&stream[1], "MJPG", 4);
    memcpy(&format[4], "MJPG", 4);
    const uint32_t strl = 4 + 8 + sizeof stream + 8 + sizeof format, hdrl = 4 + 8 + sizeof main + 8 + strl;
    FILE *to = fopen(path, "wb");
    if (!to) abort();
    fwrite("RIFF", 4, 1, to);
    number(to, 4 + 8 + hdrl + 8 + held + 8 + sizeof index);
    fwrite("AVI LIST", 8, 1, to);
    number(to, hdrl);
    fwrite("hdrl", 4, 1, to);
    numbers(to, "avih", main, 14);
    fwrite("LIST", 4, 1, to);
    number(to, strl);
    fwrite("strl", 4, 1, to);
    numbers(to, "strh", stream, 14);
    numbers(to, "strf", format, 10);
    fwrite("LIST", 4, 1, to);
    number(to, held);
    fwrite("movi", 4, 1, to);
    for (int i = 0; i < SECONDS; i++) {
        fwrite("00dc", 4, 1, to);
        number(to, (uint32_t)frames[i].size);
        fwrite(frames[i].jpeg, (frames[i].size + 1) & ~(size_t)1, 1, to);
        tjFree(frames[i].jpeg);
    }
    numbers(to, "idx1", index, SECONDS * 4);
    if (fclose(to) != 0) abort();
}

/* The cover written in `own`, gone with it read; none, nothing's there. */
static struct pixels cover(void)
{
    static uint8_t jpeg[1 << 20];
    struct pixels read = { 0 };
    int width, height, sampling, colours;
    FILE *file = fopen("own/" STILL_NAME, "rb");
    if (!file) return read;
    size_t size = fread(jpeg, 1, sizeof jpeg, file);
    fclose(file);
    unlink("own/" STILL_NAME);
    tjhandle decoder = tjInitDecompress();
    if (tjDecompressHeader3(decoder, jpeg, size, &width, &height, &sampling, &colours) == 0) {
        read = (struct pixels){ malloc((size_t)width * (size_t)height * 4), (unsigned)width, (unsigned)height };
        tjDecompress2(decoder, jpeg, size, read.at, width, 0, height, TJPF_BGRX, 0);
    }
    tjDestroy(decoder);
    return read;
}

/* Makes `of`'s cover as the plugin does: in a process of its own, confined.
 * Whether it said there's one. */
static int makes(const char *of)
{
    int status = 1;
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) {
        const char *why = confine(of, "own");
        if (!why) why = still(of, "own");
        if (why) fprintf(stderr, "%s: %s\n", of, why);
        _exit(why != NULL);
    }
    waitpid(child, &status, 0);
    return status == 0;
}

static void of_a_film(void)
{
    /* Dark at the tenth and the fifth of it, one colour at a third. */
    static const struct shot OPENS_DARK[] = { { 25, 2, 1 }, { 45, 128, 0 }, { SECONDS, 120, 60 } };
    static const struct shot DARK[] = { { SECONDS, 0, 0 } };
    int enough = 0;
    put_film("dark.avi", OPENS_DARK);
    int made = makes("dark.avi");
    struct pixels picture = cover();
    check(made && picture.at && picture.width == WIDE && picture.height == HIGH, "a film's cover is a frame of it");
    if (picture.at) still_detail(&picture, &enough);
    check(enough, "past a black opening and a plain title");
    free(picture.at);
    put_film("black.avi", DARK);
    check(!makes("black.avi") && !cover().at, "one that's black all through has none");
    FILE *notes = fopen("notes.avi", "wb");
    fputs("not a film", notes);
    fclose(notes);
    check(!makes("notes.avi") && !cover().at, "nor has what isn't one");
}

static void put_picture(const char *path, unsigned width, unsigned height, int level)
{
    uint8_t *jpeg;
    struct pixels picture = chequered(width, height, level, 20);
    size_t size = jpeg_of(&picture, &jpeg);
    FILE *file = fopen(path, "wb");
    if (!file || fwrite(jpeg, size, 1, file) != 1 || fclose(file) != 0) abort();
    tjFree(jpeg);
    free(picture.at);
}

static void put_broken(const char *path)
{
    FILE *broken = fopen(path, "wb");
    if (!broken) abort();
    fputs("\xff\xd8\xff not a picture", broken);
    fclose(broken);
}

/* Broken pictures before and after the whole ones: a folder is listed in
 * the order made, its reverse, or another, as its disk has it. */
static void of_a_disc(const char *disc)
{
    char path[256];
    snprintf(path, sizeof path, "%s/BDMV/META", disc);
    mkdir(path, 0700);
    strcat(path, "/DL");
    mkdir(path, 0700);
    char *name = path + strlen(path);
    strcpy(name, "/first.jpg");
    put_broken(path);
    strcpy(name, "/small.jpg");
    put_picture(path, 416, 240, 60);
    strcpy(name, "/LARGE.JPG");
    put_picture(path, 1280, 720, 180);
    strcpy(name, "/last.jpg");
    put_broken(path);
    int made = makes(disc);
    struct pixels picture = cover();
    check(made && picture.width == 1000 && picture.height == 563, "a disc's own picture, its largest, is its cover, whatever broken ones it has");
    free(picture.at);
}

void stills(const char *disc)
{
    judged();
    sized();
    of_a_film();
    of_a_disc(disc);
}
