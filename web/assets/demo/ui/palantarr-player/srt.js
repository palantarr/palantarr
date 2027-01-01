// The player's pure parts: SRT -> WebVTT for browser <track> elements,
// progress across tracks, seeking and playback rates.

const TIME_LINE = /^(\d{1,2}:\d{2}:\d{2}),(\d{3})\s*-->\s*(\d{1,2}:\d{2}:\d{2}),(\d{3})(.*)$/;

/** Converts SubRip (.srt) subtitle text to WebVTT (.vtt). */
export function srtToVtt(raw) {
  const text = String(raw || '').replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
  const lines = text.split('\n');
  const out = ['WEBVTT', ''];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const m = TIME_LINE.exec(line.trim());
    if (m) {
      out.push(`${m[1]}.${m[2]} --> ${m[3]}.${m[4]}${m[5]}`);
    } else if (/^\d+$/.test(line.trim()) && i + 1 < lines.length && TIME_LINE.test(lines[i + 1].trim())) {
      // Drop numeric SRT cue index before a timestamp line.
      continue;
    } else {
      out.push(line);
    }
  }
  return out.join('\n').trimEnd() + '\n';
}

// --- Progress ---
// An item's progress is across its tracks (a multi-file audiobook, a
// season): the cursor is `<track>:<seconds>:<tracks>`, the position the fraction of
// every track.

/** The cursor for `seconds` into track `track` of `tracks`. */
export function progressCursor(track, seconds, tracks) {
  return `${track}:${Math.floor(Number.isFinite(seconds) ? seconds : 0)}:${tracks}`;
}

/** The fraction of `tracks` played, at `current` of `duration` into track `track`. */
export function progressPosition(track, tracks, current, duration) {
  const within = duration > 0 ? Math.min(1, Math.max(0, current / duration)) : 0;
  return Math.min(1, (track + within) / tracks);
}

/** Where to resume among `tracks`, from the latest saved progress:
 *  `{ track, seconds }` from its cursor, else `{ track, fraction }` from its
 *  position; null to start at the beginning, or when the place is in a copy
 *  of another number of tracks, where the same one isn't known. */
export function resumePoint(progressItems, tracks) {
  const latest = Array.isArray(progressItems) && progressItems[0];
  if (!latest || latest.finished) return null;
  if (latest.cursor != null) {
    const m = /^(\d+):(\d+):(\d+)$/.exec(String(latest.cursor));
    const track = m ? Number(m[1]) : -1;
    return track >= 0 && track < tracks && Number(m[3]) === tracks ? { track, seconds: Number(m[2]) } : null;
  }
  if (typeof latest.position === 'number' && latest.position > 0 && latest.position < 1) {
    const at = latest.position * tracks;
    const track = Math.floor(at);
    return { track, fraction: at - track };
  }
  return null;
}

/** The second to start track `track` (of `duration`) at, for resume point `point`: 0 unless it is the point's own. */
export function resumeSeconds(point, track, duration) {
  if (!point || point.track !== track) return 0;
  if (point.seconds != null) return point.seconds;
  return duration > 0 ? Math.floor(point.fraction * duration) : 0;
}

/** Supported playback speeds for audio and video. */
export const PLAYBACK_RATES = [0.75, 1, 1.25, 1.5, 2];

/** Clamps a relative seek (`current + delta`) to `[0, duration]` (or `>= 0` when duration is unknown). */
export function clampSeek(current, delta, duration) {
  const base = Number.isFinite(current) ? current : 0;
  const next = Math.max(0, base + delta);
  return Number.isFinite(duration) && duration > 0 ? Math.min(duration, next) : next;
}

/** Formats a playback rate as e.g. `1.5×`. */
export function formatRate(rate) {
  return `${rate}×`;
}

/** Best artwork URL for the audio stage from item context, or null. */
export function audioArtwork(ctx) {
  if (!ctx || typeof ctx !== 'object') return null;
  return (ctx.artwork && ctx.artwork.poster) || ctx.image || null;
}
