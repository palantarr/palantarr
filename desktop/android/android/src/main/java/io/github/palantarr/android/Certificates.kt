// A server's own certificate, in the page: what the WebView refuses, a
// page's or anything a page reads, is asked of the app's one rule, in Rust
// (src/certificates.rs), and refused on any doubt. The WebView asks its
// client, which is wry's: so that one is wrapped, and given all the rest.
package io.github.palantarr.android

import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslCertificate
import android.net.http.SslError
import android.os.Build
import android.os.Message
import android.util.Log
import android.view.KeyEvent
import android.webkit.ClientCertRequest
import android.webkit.HttpAuthHandler
import android.webkit.RenderProcessGoneDetail
import android.webkit.SafeBrowsingResponse
import android.webkit.SslErrorHandler
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient

private const val TAG = "palantarr"

object Certificates {
    /** Has `webView` ask of what it refuses. */
    fun watch(webView: WebView) {
        if (Build.VERSION.SDK_INT < 26) {
            Log.w(TAG, "This Android is too old for a server's own certificate in the page")
            return
        }
        webView.webViewClient = Asking(webView.webViewClient)
    }

    /** Whether the one `error` is of is taken, from who showed it. */
    fun taken(error: SslError): Boolean = try {
        val host = Uri.parse(error.url).host
        val leaf = der(error.certificate)
        host != null && leaf != null && takes(host, leaf)
    } catch (e: Exception) {
        Log.e(TAG, "A certificate couldn't be read, so it's refused", e)
        false
    }

    private fun der(shown: SslCertificate): ByteArray? =
        if (Build.VERSION.SDK_INT >= 29) shown.x509Certificate?.encoded
        else SslCertificate.saveState(shown)?.getByteArray("x509-certificate")

    @JvmStatic
    private external fun takes(host: String, leaf: ByteArray): Boolean
}

/** `to`, but for certificates. */
@Suppress("DEPRECATION", "OVERRIDE_DEPRECATION") // passed on as they're called
private class Asking(private val to: WebViewClient) : WebViewClient() {
    override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
        if (Certificates.taken(error)) handler.proceed() else to.onReceivedSslError(view, handler, error)
    }

    override fun shouldOverrideUrlLoading(view: WebView, url: String) = to.shouldOverrideUrlLoading(view, url)
    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = to.shouldOverrideUrlLoading(view, request)
    override fun shouldInterceptRequest(view: WebView, url: String): WebResourceResponse? = to.shouldInterceptRequest(view, url)
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? = to.shouldInterceptRequest(view, request)
    override fun shouldOverrideKeyEvent(view: WebView, event: KeyEvent) = to.shouldOverrideKeyEvent(view, event)
    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = to.onPageStarted(view, url, favicon)
    override fun onPageFinished(view: WebView, url: String) = to.onPageFinished(view, url)
    override fun onPageCommitVisible(view: WebView, url: String) = to.onPageCommitVisible(view, url)
    override fun onLoadResource(view: WebView, url: String) = to.onLoadResource(view, url)
    override fun doUpdateVisitedHistory(view: WebView, url: String, again: Boolean) = to.doUpdateVisitedHistory(view, url, again)
    override fun onReceivedError(view: WebView, code: Int, said: String, url: String) = to.onReceivedError(view, code, said, url)
    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) = to.onReceivedError(view, request, error)
    override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, r: WebResourceResponse) = to.onReceivedHttpError(view, request, r)
    override fun onReceivedHttpAuthRequest(view: WebView, handler: HttpAuthHandler, host: String, realm: String) = to.onReceivedHttpAuthRequest(view, handler, host, realm)
    override fun onReceivedClientCertRequest(view: WebView, request: ClientCertRequest) = to.onReceivedClientCertRequest(view, request)
    override fun onReceivedLoginRequest(view: WebView, realm: String, account: String?, args: String) = to.onReceivedLoginRequest(view, realm, account, args)
    override fun onFormResubmission(view: WebView, no: Message, yes: Message) = to.onFormResubmission(view, no, yes)
    override fun onUnhandledKeyEvent(view: WebView, event: KeyEvent) = to.onUnhandledKeyEvent(view, event)
    override fun onScaleChanged(view: WebView, before: Float, now: Float) = to.onScaleChanged(view, before, now)
    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail) =
        if (Build.VERSION.SDK_INT >= 26) to.onRenderProcessGone(view, detail) else false
    override fun onSafeBrowsingHit(view: WebView, request: WebResourceRequest, threat: Int, response: SafeBrowsingResponse) {
        if (Build.VERSION.SDK_INT >= 27) to.onSafeBrowsingHit(view, request, threat, response)
    }
}
