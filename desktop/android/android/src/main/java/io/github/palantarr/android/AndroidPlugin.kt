// The app's Kotlin plugin: Rust tells it when this device starts and stops
// serving, or fetching what's kept offline (`serve`), and it runs the
// foreground service that keeps the app going with the screen off. The
// server's launcher asks it for an app's signing certificates (`signer`) and
// starts its intents (`startIntent`), and what's kept offline whether the
// network is metered (`metered`). Rust calls these; the page can't (no
// permissions). What certificates its page is shown, Certificates asks Rust
// about. What the page plays, and pops out, MediaControls has. As the
// app is left, it has the WebView's cookies written.
package io.github.palantarr.android

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.os.Process
import android.webkit.CookieManager
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.security.MessageDigest
import kotlin.concurrent.thread

/** The home network's permission, which Android 17 has. */
private const val HOME_NETWORK = "localNetwork"
private val ASKS_HOME_NETWORK = Build.VERSION.SDK_INT >= 37

@InvokeArg
class ServeArgs {
    /** The instance's name while serving. */
    var appName: String? = null
    /** Whether it's fetching what's kept offline. Neither: the service stops. */
    var fetching: Boolean = false
    /** Sent to when the notification's Stop is pressed. */
    var onStop: Channel? = null
}

@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications"),
        Permission(strings = [Manifest.permission.ACCESS_LOCAL_NETWORK], alias = HOME_NETWORK),
    ]
)
class AndroidPlugin(private val activity: Activity) : Plugin(activity) {
    /** What the service was last asked to be up for; none, for nothing. */
    private var wanted: Intent? = null
    private var page: WebView? = null

    override fun load(webView: WebView) {
        super.load(webView)
        MediaControls.of(activity, webView)
        Certificates.watch(webView)
        page = webView
    }

    /** What the user trusts changed: the WebView asks again of each, and a
     *  server nothing is checked of (`unchecked`) is marked; pressed, the
     *  mark opens the app's `home`, to choose again. */
    @Command
    fun trustChanged(invoke: Invoke) {
        val args = invoke.getArgs()
        val (unchecked, home) = given(args, "unchecked") to args.getString("home")
        activity.runOnUiThread {
            page?.let {
                it.clearSslPreferences()
                UncheckedMark.show(activity, it, unchecked) { it.loadUrl("$home?choose=1") }
            }
            invoke.resolve()
        }
    }

    /** The WebView writes its cookies some time after they're set; an app
     *  out of sight may be ended with no warning, and a server's page just
     *  signed in to would ask again. */
    override fun onPause(activity: AppCompatActivity) {
        super.onPause(activity)
        CookieManager.getInstance().flush()
    }

    @Command
    fun serve(invoke: Invoke) {
        val args = invoke.parseArgs(ServeArgs::class.java)
        ServingService.onStop = args.onStop?.let { closing(it) }
        if (args.appName == null && !args.fetching) {
            wanted = null
            ServingService.finish()
            invoke.resolve()
            return
        }
        // No name: fetching.
        wanted = Intent(activity, ServingService::class.java).putExtra(ServingService.APP_NAME, args.appName)
        val ask = asked().filter { getPermissionState(it) != PermissionState.GRANTED }
        if (ask.isEmpty()) served(invoke) else requestPermissionForAliases(ask.toTypedArray(), invoke, "served")
    }

    /** Starts the service, whatever was answered: without notifications it
     *  still runs, unseen in the drawer. Android refuses one started while
     *  the app is out of sight: said, and the app goes on without it. */
    @PermissionCallback
    fun served(invoke: Invoke) {
        try {
            wanted?.let { ServingService.begin(activity, it) }
            invoke.resolve()
        } catch (e: IllegalStateException) {
            invoke.reject("${e.javaClass.simpleName}: ${e.message}")
        }
    }

    /** Asks to reach the home network, unless it's allowed or this Android
     *  doesn't ask: `allowed`, once answered. Android itself says no, unseen,
     *  after two refusals. */
    @Command
    fun askHomeNetwork(invoke: Invoke) {
        if (homeNetworkAllowed()) homeNetworkAnswered(invoke)
        else requestPermissionForAlias(HOME_NETWORK, invoke, "homeNetworkAnswered")
    }

    @PermissionCallback
    fun homeNetworkAnswered(invoke: Invoke) {
        invoke.resolve(JSObject().put("allowed", homeNetworkAllowed()))
    }

    private fun homeNetworkAllowed(): Boolean =
        !ASKS_HOME_NETWORK || getPermissionState(HOME_NETWORK) == PermissionState.GRANTED

    /** The SHA-256s of an installed app's signing certificates, in order,
     *  `,`-joined: what approving it pins. */
    @Command
    fun signer(invoke: Invoke) {
        val pkg = invoke.getArgs().getString("package")
        val certs = try {
            signingCertificates(pkg)
        } catch (e: PackageManager.NameNotFoundException) {
            invoke.reject("isn't installed on this device, or isn't visible to palantarr")
            return
        }
        if (certs.isEmpty()) {
            invoke.reject("has no signing certificate")
            return
        }
        val sha256 = certs.joinToString(",") { cert ->
            MessageDigest.getInstance("SHA-256").digest(cert.toByteArray()).joinToString("") { "%02x".format(it) }
        }
        invoke.resolve(JSObject().put("sha256", sha256))
    }

    /** Whether the network in use is metered; Android takes none for one that is. */
    @Command
    fun metered(invoke: Invoke) {
        val networks = activity.getSystemService(ConnectivityManager::class.java)
        invoke.resolve(JSObject().put("metered", networks.isActiveNetworkMetered))
    }

    /** Starts an explicit intent to an app, as the launcher filled it:
     *  `package`, `action`, and `activity`, `data`, `mime`, string `extras`
     *  where given. */
    @Command
    fun startIntent(invoke: Invoke) {
        val args = invoke.getArgs()
        val pkg = args.getString("package")
        val intent = Intent(args.getString("action")).setPackage(pkg).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        given(args, "activity")?.let { intent.setClassName(pkg, it) }
        val data = given(args, "data")?.let(Uri::parse)
        val mime = given(args, "mime")
        when {
            data != null && mime != null -> intent.setDataAndType(data, mime)
            data != null -> intent.data = data
            mime != null -> intent.type = mime
        }
        args.optJSONObject("extras")?.let { extras ->
            extras.keys().forEach { key -> intent.putExtra(key, extras.getString(key)) }
        }
        try {
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("${e.javaClass.simpleName}: ${e.message}")
        }
    }

    private fun given(args: JSObject, key: String): String? =
        if (args.has(key) && !args.isNull(key)) args.getString(key) else null

    /** The certificates an installed app's contents are signed with. */
    @Suppress("DEPRECATION") // getPackageInfo(String, Int): the one from API 24 on.
    private fun signingCertificates(pkg: String): Array<Signature> {
        val pm = activity.packageManager
        if (Build.VERSION.SDK_INT >= 28) {
            val info = pm.getPackageInfo(pkg, PackageManager.GET_SIGNING_CERTIFICATES).signingInfo
            return info?.apkContentsSigners ?: emptyArray()
        }
        return pm.getPackageInfo(pkg, PackageManager.GET_SIGNATURES).signatures ?: emptyArray()
    }

    /** The notification's Stop: Rust stops the app (its server drained),
     *  then the task goes and the process ends. Not `exit`: its C exit
     *  handlers abort the WebView's threads still running. */
    private fun closing(stop: Channel): () -> Unit = {
        thread(name = "palantarr-stop") {
            stop.send(JSObject())
            activity.runOnUiThread {
                activity.finishAndRemoveTask()
                Process.killProcess(Process.myPid())
            }
        }
    }

    /** What serving asks for, on the versions that have it: the notification
     *  (Android 13), and the home network (Android 17). */
    private fun asked(): List<String> = listOfNotNull(
        "notifications".takeIf { Build.VERSION.SDK_INT >= 33 },
        HOME_NETWORK.takeIf { ASKS_HOME_NETWORK },
    )
}
