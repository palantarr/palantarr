// The mark on a server nothing is checked of: a bar of the app's own above
// the page, whichever it is, a sign-in provider's too. No page draws it, so
// none can take it away, and it's over none: the page is moved down.
package io.github.palantarr.android

import android.app.Activity
import android.graphics.Color
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/** As the page's own warnings are (web/linear.css, #unchecked-mark). */
private const val RED = 0xFFB3261E.toInt()
private const val PAD_DP = 8

object UncheckedMark {
    private var bar: TextView? = null

    /** Marks `server` over `page`, or takes the mark away for none. */
    fun show(activity: Activity, page: WebView, server: String?, pressed: () -> Unit) {
        val above = page.parent as? ViewGroup ?: return
        if (server == null) {
            bar?.let { above.removeView(it) }
            bar = null
            move(page, 0)
            return
        }
        val shown = bar ?: made(activity, page).also {
            bar = it
            above.addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP))
            ViewCompat.requestApplyInsets(it)
        }
        shown.text = "\u26A0 Certificate not checked: $server"
        shown.contentDescription = "${shown.text}. Anyone on the way can pose as this server, read what you send and change what you see. Press to change it."
        shown.setOnClickListener { pressed() }
    }

    private fun made(activity: Activity, page: WebView) = TextView(activity).apply {
        val pad = (PAD_DP * resources.displayMetrics.density).toInt()
        setBackgroundColor(RED)
        setTextColor(Color.WHITE)
        gravity = Gravity.CENTER
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.MIDDLE
        setPadding(pad, pad, pad, pad)
        ViewCompat.setOnApplyWindowInsetsListener(this) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            view.setPadding(pad + bars.left, pad + bars.top, pad + bars.right, pad)
            insets
        }
        addOnLayoutChangeListener { view, _, top, _, bottom, _, _, _, _ ->
            view.post { if (bar === view) move(page, if (view.visibility == View.VISIBLE) bottom - top else 0) }
        }
        // Popped out, there's room for the film alone.
        (activity as? AppCompatActivity)?.addOnPictureInPictureModeChangedListener { mode ->
            visibility = if (mode.isInPictureInPictureMode) View.GONE else View.VISIBLE
            if (bar === this && mode.isInPictureInPictureMode) move(page, 0)
        }
    }

    private fun move(page: WebView, down: Int) {
        val at = page.layoutParams as? ViewGroup.MarginLayoutParams ?: return
        if (at.topMargin == down) return
        at.topMargin = down
        page.layoutParams = at
    }
}
