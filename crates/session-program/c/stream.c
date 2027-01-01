#include "stream.h"

#include <stdio.h>
#include <string.h>

#include "picture.h"
#include "sound.h"

int stream_obeys(const char *command)
{
    long long time;
    if (strcmp(command, "h264") == 0) pictures_as(PICTURE_H264);
    else if (strcmp(command, "jpeg") == 0) pictures_as(PICTURE_JPEG);
    else if (strcmp(command, "opus") == 0) sound_as(SOUND_OPUS);
    else if (strcmp(command, "pcm") == 0) sound_as(SOUND_PCM);
    else if (strcmp(command, "silent") == 0) sound_as(SOUND_NONE);
    else if (strcmp(command, "fresh") == 0) pictures_fresh();
    else if (sscanf(command, "shown %lld", &time) == 1) pictures_shown(time);
    else return 0;
    return 1;
}
