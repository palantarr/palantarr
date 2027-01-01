// What a page of the app plays: the web's Media Session and
// picture-in-picture, which the WebView has neither of. A script in every
// frame (res/raw/palantarr_media.js) adds them, and tells this what they're
// told; the lock screen's keys go back to the frame that plays. Any frame, a
// hostile plugin's too, can say anything here, with no script of ours: so
// what it says is held to a size, and none is shown, kept awake for or
// popped out but while a viewer is open, as the app's own page says.
package io.github.palantarr.android

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Base64
import android.util.Log
import android.util.Rational
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject

private const val TAG = "palantarr"
/** The most a frame may say at once: a picture of the script's is less. */
private const val SAID_MAX = 1 shl 20
/** The longest title or artist shown, and a picture's longest side, the
 *  script's own: more is no film's, and could end the app. */
private const val WORDS_MAX = 300
private const val ART_MAX = 512
/** How often it's asked whether the viewer that plays is still open. */
private const val STILL_OPEN_MS = 60_000L
/** Back in the app, it stays this long: time to close what popped it out. */
private const val STAYS_MS = 5_000L

/** What plays, as a frame says it. */
class NowPlaying(said: JSONObject, before: NowPlaying?) {
    val playing = said.optString("state") == "playing"
    val title: String = said.optString("title").take(WORDS_MAX)
    val artist: String = said.optString("artist").take(WORDS_MAX)
    val durationMs = (said.optDouble("duration", 0.0) * 1000).toLong()
    val positionMs = (said.optDouble("position", 0.0) * 1000).toLong()
    val rate = said.optDouble("rate", 1.0).toFloat()
    val actions: Set<String> = said.optJSONArray("actions")
        ?.let { all -> (0 until all.length()).map { all.getString(it) }.toSet() } ?: emptySet()
    private val drawn: String = said.optString("art")
    val art: Bitmap? = if (drawn == before?.drawn) before.art else picture(drawn)

    private fun picture(text: String): Bitmap? {
        if (text.isEmpty()) return null
        val bytes = try { Base64.decode(text, Base64.DEFAULT) } catch (e: IllegalArgumentException) { return null }
        // A few bytes can be a picture of any size: it's asked for first.
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
        if (size.outWidth > ART_MAX || size.outHeight > ART_MAX) return null
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    }
}

// Everything here runs on the main thread, as the WebView's messages do.
object MediaControls {
    /** The film popped out, by the frame it's in. */
    private var poppedOut: JavaScriptReplyProxy? = null
    /** When a film was last back, by the time since the device started. */
    private var backAt: Long? = null
    private val main = Handler(Looper.getMainLooper())
    /** Asked of the app's page: whether a viewer is open. */
    private var viewingScript = ""

    /** Adds them to every page `webView` opens from now on. */
    fun of(activity: Activity, webView: WebView) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            Log.w(TAG, "this WebView is too old to say what plays: no lock screen controls")
            return
        }
        val every = setOf("*")
        WebViewCompat.addWebMessageListener(webView, "palantarrMedia", every) { _, message, _, isMain, frame ->
            val text = message.data ?: return@addWebMessageListener
            if (text.length > SAID_MAX) {
                Log.w(TAG, "a page said too much of what plays: ${text.length} characters")
                return@addWebMessageListener
            }
            try {
                heard(activity, webView, JSONObject(text), isMain, frame)
            } catch (e: JSONException) {
                Log.w(TAG, "a page said what plays as nothing known: ${e.message}")
            }
        }
        val script = { id: Int -> activity.resources.openRawResource(id).bufferedReader().use { it.readText() } }
        viewingScript = script(R.raw.palantarr_viewing)
        WebViewCompat.addDocumentStartJavaScript(webView, script(R.raw.palantarr_media), every)
        (activity as? AppCompatActivity)?.addOnPictureInPictureModeChangedListener { mode ->
            if (!mode.isInPictureInPictureMode) {
                backAt = SystemClock.elapsedRealtime()
                poppedOut?.postMessage(JSONObject().put("poppedOut", false).toString())
                poppedOut = null
            }
        }
    }

    private fun heard(activity: Activity, webView: WebView, said: JSONObject, isMain: Boolean, frame: JavaScriptReplyProxy) {
        said.optJSONObject("session")?.let { session ->
            val none = session.optString("state") == "none"
            // Asked for one that's over too: answered in turn, it's never
            // before what was said ahead of it.
            ifViewing(webView, isMain) { viewing ->
                if (viewing && !none) PlayingService.show(activity, session, frame) else PlayingService.over(frame)
                if (!isMain && PlayingService.isOf(frame)) watch(webView, frame)
            }
        }
        said.optJSONObject("popOut")?.let { popOut(activity, webView, it, isMain, frame) }
    }

    /** Whether a viewer is open, as the app's page says: a frame is another
     *  origin's, and can't answer for it. The page itself, where a trusted
     *  plugin's viewer runs, isn't asked. */
    private fun ifViewing(webView: WebView, isMain: Boolean, then: (Boolean) -> Unit) {
        if (isMain) then(true) else webView.evaluateJavascript(viewingScript) { then(it == "true") }
    }

    /** Ends what `frame` plays once no viewer is open: closed, a frame that
     *  hasn't said it's over never will. */
    private fun watch(webView: WebView, frame: JavaScriptReplyProxy) {
        main.removeCallbacksAndMessages(null)
        main.postDelayed({
            if (PlayingService.isOf(frame)) ifViewing(webView, false) { viewing ->
                if (viewing) watch(webView, frame) else PlayingService.over(frame)
            }
        }, STILL_OPEN_MS)
    }

    private fun popOut(activity: Activity, webView: WebView, film: JSONObject, isMain: Boolean, frame: JavaScriptReplyProxy) {
        val can = Build.VERSION.SDK_INT >= 26
            && activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
            && backAt.let { it == null || SystemClock.elapsedRealtime() - it >= STAYS_MS }
        ifViewing(webView, isMain) { viewing ->
            val out = viewing && can && try {
                activity.enterPictureInPictureMode(PictureInPictureParams.Builder().setAspectRatio(shape(film)).build())
            } catch (e: IllegalStateException) {
                Log.w(TAG, "not popped out: ${e.message}")
                false
            }
            if (out) poppedOut = frame else frame.postMessage(JSONObject().put("poppedOut", false).toString())
        }
    }

    /** The film's shape, within what Android takes (1:2.39 to 2.39:1). */
    private fun shape(film: JSONObject): Rational {
        val (w, h) = film.optInt("width") to film.optInt("height")
        if (w <= 0 || h <= 0) return Rational(16, 9)
        val ratio = w.toDouble() / h
        return when {
            ratio > 2.39 -> Rational(239, 100)
            ratio < 1 / 2.39 -> Rational(100, 239)
            else -> Rational(w, h)
        }
    }
}
