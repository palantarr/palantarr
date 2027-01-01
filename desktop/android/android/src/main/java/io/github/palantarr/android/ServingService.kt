// The foreground service while this device is the server, or fetches what's
// kept offline: the app's process (and the embedded server's threads in it)
// keeps running with the screen off, and its notification says why. Serving,
// it has a Stop that closes the app (the plugin's `onStop`).
package io.github.palantarr.android

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

class ServingService : Service() {
    companion object {
        const val APP_NAME = "appName"
        private const val STOP = "io.github.palantarr.android.STOP"
        private const val CHANNEL = "palantarr-serving"
        private const val NOTIFICATION = 1
        private const val TAG = "palantarr"

        /** The longest dataSync may run in a day, from Android 15. */
        private const val LONGEST_MS = 6 * 60 * 60 * 1000L

        // Both changed on the main thread only.
        private var wanted = false
        private var running: ServingService? = null

        /** Starts it, for what `intent` says. */
        fun begin(context: Context, intent: Intent) {
            ContextCompat.startForegroundService(context, intent)
            wanted = true
        }

        /** Stops it. One started that isn't up yet stops itself once it is:
         *  Android ends an app whose service is stopped before then. */
        fun finish() {
            wanted = false
            running?.stop()
        }

        /** Run when the notification's Stop is pressed. */
        @Volatile
        var onStop: (() -> Unit)? = null
    }

    /** Held while it fetches: the processor sleeps with the screen off. */
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            Log.i(TAG, "serving stopped from its notification")
            stop()
            onStop?.invoke()
            return START_NOT_STICKY
        }
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        val appName = intent?.getStringExtra(APP_NAME)
        ServiceCompat.startForeground(this, NOTIFICATION, notification(appName), type)
        running = this
        if (!wanted) stop() else if (appName == null) stayAwake()
        return START_NOT_STICKY
    }

    /** dataSync's daily allowance (6 hours, from Android 15) is spent: the
     *  service has to stop. The app goes on while it's open. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.w(TAG, "the foreground service ran out of time: stopped")
        stop()
    }

    override fun onDestroy() {
        sleep()
        if (running === this) running = null
        super.onDestroy()
    }

    private fun stayAwake() {
        if (awake != null) return
        val power = getSystemService(PowerManager::class.java)
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "palantarr:fetching").apply { acquire(LONGEST_MS) }
    }

    private fun sleep() {
        awake?.let { if (it.isHeld) it.release() }
        awake = null
    }

    private fun stop() {
        sleep()
        if (running === this) running = null
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Of serving as `appName`; none, of fetching. */
    private fun notification(appName: String?): Notification {
        NotificationManagerCompat.from(this).createNotificationChannel(
            NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW)
                .setName(getString(R.string.palantarr_serving_channel))
                .build()
        )
        val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }
        val text = if (appName == null) R.string.palantarr_fetching_text else R.string.palantarr_serving_text
        val said = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.palantarr_notification)
            .setContentTitle(appName ?: applicationInfo.loadLabel(packageManager))
            .setContentText(getString(text))
            .setContentIntent(open)
            .setOngoing(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        if (appName == null) return said.setProgress(0, 0, true).build()
        val stop = PendingIntent.getService(
            this, 0, Intent(this, ServingService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE
        )
        return said.addAction(0, getString(R.string.palantarr_serving_stop), stop).build()
    }
}
