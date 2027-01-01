#ifndef STREAM_H
#define STREAM_H

/* Obeys `command` if it's one of the stream's own, which every program takes
 * (`h264`, `jpeg`, `opus`, `pcm`, `silent`, `fresh`, `shown <time>`); 0 for
 * one that isn't. */
int stream_obeys(const char *command);

#endif
