#include "track.h"

int picture_track(libvlc_media_player_t *player, libvlc_video_track_t *track)
{
    libvlc_media_t *media = libvlc_media_player_get_media(player);
    if (!media) return 0;
    int known = 0;
    libvlc_media_track_t **tracks = NULL;
    unsigned count = libvlc_media_tracks_get(media, &tracks);
    for (unsigned i = 0; i < count && !known; i++) {
        const libvlc_video_track_t *video = tracks[i]->i_type == libvlc_track_video ? tracks[i]->video : NULL;
        if (!video || !video->i_width || !video->i_height) continue;
        *track = *video;
        known = 1;
    }
    if (tracks) libvlc_media_tracks_release(tracks, count);
    libvlc_media_release(media);
    return known;
}

double pixel_shape(const libvlc_video_track_t *track)
{
    return track->i_sar_num && track->i_sar_den ? (double)track->i_sar_num / track->i_sar_den : 1;
}
