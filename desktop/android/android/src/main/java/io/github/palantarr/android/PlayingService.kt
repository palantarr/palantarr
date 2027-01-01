// The foreground service while a page plays something: the app keeps running
// out of sight, and the lock screen, a headset and the notification work it.
// Paused, it stays for a while, so the lock screen can go on with it.
package io.github.palantarr.android

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.webkit.JavaScriptReplyProxy
import org.json.JSONObject

class PlayingService : Service() {
    companion object {
        private const val CHANNEL = "palantarr-playing"
        private const val NOTIFICATION = 2
        private const val TAG = "palantarr"
        private const val PAUSED_MS = 10 * 60 * 1000L
        /** Awake this long once paused: the next track may be on its way. */
        private const val NEXT_MS = 60 * 1000L
        private const val LONGEST_MS = 12 * 60 * 60 * 1000L

        // All changed on the main thread only.
        private var now: NowPlaying? = null
        private var frame: JavaScriptReplyProxy? = null
        private var running: PlayingService? = null
        private var starting = false

        /** Shows what `from` plays, as it said. Paused with nothing shown is
         *  nothing to show; one playing takes over from another frame's. */
        fun show(context: Context, said: JSONObject, from: JavaScriptReplyProxy) {
            val next = NowPlaying(said, now)
            if (!next.playing && (frame != from || (running == null && !starting))) return
            now = next
            frame = from
            running?.let { it.tell(); return }
            if (starting) return
            try {
                ContextCompat.startForegroundService(context, Intent(context, PlayingService::class.java))
                starting = true
            } catch (e: IllegalStateException) {
                // Begun out of sight: Android refuses it, and it plays on without.
                Log.w(TAG, "nothing on the lock screen: ${e.message}")
            }
        }

        /** `from` plays no more. A service on its way up stops itself. */
        fun over(from: JavaScriptReplyProxy) {
            if (frame != from) return
            now = null
            frame = null
            running?.stop()
        }

        /** Whether what's shown is what `from` plays. */
        fun isOf(from: JavaScriptReplyProxy): Boolean = frame == from

        private fun act(action: String, details: JSONObject = JSONObject()) {
            frame?.postMessage(details.put("action", action).toString())
        }
    }

    private lateinit var session: MediaSession
    private var awake: PowerManager.WakeLock? = null
    private val main = Handler(Looper.getMainLooper())
    private val left = Runnable { stop() }
    private val rest = Runnable { sleep() }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        session = MediaSession(this, "palantarr")
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = act("play")
            override fun onPause() = act("pause")
            override fun onRewind() = act("seekbackward")
            override fun onFastForward() = act("seekforward")
            override fun onSkipToPrevious() = act("previoustrack")
            override fun onSkipToNext() = act("nexttrack")
            override fun onSeekTo(pos: Long) = act("seekto", JSONObject().put("seekTime", pos / 1000.0))
            override fun onStop() = act("pause")
        })
        session.isActive = true
        NotificationManagerCompat.from(this).createNotificationChannel(
            NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW)
                .setName(getString(R.string.palantarr_playing_channel))
                .build()
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // A key of the notification's: the action it names.
        intent?.action?.let {
            act(it)
            return START_NOT_STICKY
        }
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0
        starting = false
        running = this
        ServiceCompat.startForeground(this, NOTIFICATION, notification(now), type)
        if (now == null) stop() else tell()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        main.removeCallbacks(left)
        main.removeCallbacks(rest)
        sleep()
        session.release()
        if (running === this) running = null
        super.onDestroy()
    }

    /** Has the system show `now`. */
    private fun tell() {
        val of = now ?: return
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, of.title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, of.artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, of.durationMs)
                .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, of.art)
                .build()
        )
        val state = if (of.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        session.setPlaybackState(
            PlaybackState.Builder()
                .setState(state, of.positionMs, if (of.playing) of.rate else 0f)
                .setActions(keys(of))
                .build()
        )
        // A notification not allowed isn't shown; the lock screen's is the session's.
        try {
            NotificationManagerCompat.from(this).notify(NOTIFICATION, notification(of))
        } catch (e: SecurityException) {
            Log.i(TAG, "no notification of what plays: ${e.message}")
        }
        main.removeCallbacks(left)
        main.removeCallbacks(rest)
        if (of.playing) stayAwake() else {
            main.postDelayed(rest, NEXT_MS)
            main.postDelayed(left, PAUSED_MS)
        }
    }

    private fun keys(of: NowPlaying): Long {
        val known = mapOf(
            "play" to PlaybackState.ACTION_PLAY, "pause" to PlaybackState.ACTION_PAUSE,
            "seekbackward" to PlaybackState.ACTION_REWIND, "seekforward" to PlaybackState.ACTION_FAST_FORWARD,
            "previoustrack" to PlaybackState.ACTION_SKIP_TO_PREVIOUS, "nexttrack" to PlaybackState.ACTION_SKIP_TO_NEXT,
            "seekto" to PlaybackState.ACTION_SEEK_TO,
        )
        return of.actions.fold(PlaybackState.ACTION_PLAY_PAUSE) { all, action -> all or (known[action] ?: 0L) }
    }

    private fun notification(of: NowPlaying?): Notification {
        val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }
        @Suppress("DEPRECATION") // Without a channel: before Android 8, which has none.
        val said = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        said.setSmallIcon(R.drawable.palantarr_notification)
            .setContentTitle(of?.title)
            .setContentText(of?.artist)
            .setLargeIcon(of?.art)
            .setContentIntent(open)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
            .addAction(key("seekbackward", R.string.palantarr_back, android.R.drawable.ic_media_rew))
        if (of?.playing == false) said.addAction(key("play", R.string.palantarr_play, android.R.drawable.ic_media_play))
        else said.addAction(key("pause", R.string.palantarr_pause, android.R.drawable.ic_media_pause))
        return said.addAction(key("seekforward", R.string.palantarr_on, android.R.drawable.ic_media_ff)).build()
    }

    private fun key(action: String, name: Int, icon: Int): Notification.Action {
        val pressed = Intent(this, PlayingService::class.java).setAction(action)
        val sent = PendingIntent.getService(this, 0, pressed, PendingIntent.FLAG_IMMUTABLE)
        return Notification.Action.Builder(Icon.createWithResource("android", icon), getString(name), sent).build()
    }

    /** Playing, the processor and so the stream go on with the screen off. */
    private fun stayAwake() {
        if (awake != null) return
        val power = getSystemService(PowerManager::class.java)
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "palantarr:playing").apply { acquire(LONGEST_MS) }
    }

    private fun sleep() {
        awake?.let { if (it.isHeld) it.release() }
        awake = null
    }

    private fun stop() {
        sleep()
        main.removeCallbacks(left)
        main.removeCallbacks(rest)
        if (running === this) running = null
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }
}
