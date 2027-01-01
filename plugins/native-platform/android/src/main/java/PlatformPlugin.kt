package viewonce.platform

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.Settings
import android.webkit.WebView
import androidx.browser.customtabs.CustomTabsIntent
import androidx.core.app.NotificationManagerCompat
import androidx.core.graphics.Insets
import androidx.core.net.toUri
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsAnimationCompat
import androidx.core.view.WindowInsetsCompat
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

private const val NOTIFICATIONS = "notifications"

@InvokeArg
class UrlArgs {
    lateinit var url: String
}

@InvokeArg
class TextArgs {
    lateinit var text: String
}

@InvokeArg
class ReturnArgs {
    lateinit var handler: Channel
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = NOTIFICATIONS)])
class PlatformPlugin(private val activity: Activity) : Plugin(activity) {
    private val returnScheme by lazy { activity.setting("returnScheme") }

    private var returnHandler: Channel? = null
    /** A link that arrived before Rust was listening. */
    private var waitingReturn: String? = null
    /** Who the notification that opened the app was about, until the page asks. */
    private var about: String? = null

    override fun load(webView: WebView) {
        super.load(webView)
        watchInsets(webView)
        receive(activity.intent)
    }

    override fun onNewIntent(intent: Intent) = receive(intent)

    /** A browser tab over the app: it shares the person's existing sign-ins, unlike a webview. */
    @Command
    fun openBrowser(invoke: Invoke) = run(invoke) {
        val url = invoke.parseArgs(UrlArgs::class.java).url.toUri()
        require(url.scheme == "https" || url.scheme == "http") { "only web pages can be opened" }
        CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(activity, url)
        invoke.resolve()
    }

    @Command
    fun onReturn(invoke: Invoke) = run(invoke) {
        returnHandler = invoke.parseArgs(ReturnArgs::class.java).handler
        waitingReturn?.let(::deliver)
        waitingReturn = null
        invoke.resolve()
    }

    @Command
    fun share(invoke: Invoke) = run(invoke) {
        val text = invoke.parseArgs(TextArgs::class.java).text
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        activity.startActivity(Intent.createChooser(send, null))
        invoke.resolve()
    }

    /** Marked as sensitive, so Android doesn't show it on screen while confirming the copy. */
    @Command
    fun copy(invoke: Invoke) = run(invoke) {
        val clip = ClipData.newPlainText(null, invoke.parseArgs(TextArgs::class.java).text)
        clip.description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
        activity.runOnUiThread {
            activity.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
            invoke.resolve()
        }
    }

    @Command
    fun openAppSettings(invoke: Invoke) = run(invoke) {
        activity.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null)),
        )
        invoke.resolve()
    }

    /** Where notifications stand. If they're on, this also keeps them working. */
    @Command
    fun notifications(invoke: Invoke) = run(invoke) {
        val permission = getPermissionState(NOTIFICATIONS)
        val state = when {
            !Subscription.possible(activity) -> "unavailable"
            Subscription.isOff(activity) -> "off"
            NotificationManagerCompat.from(activity).areNotificationsEnabled() -> "on"
            // Before Android 13 nobody is asked, and only the phone's settings can change it.
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || permission == PermissionState.DENIED -> "blocked"
            else -> "ask"
        }
        if (state == "on") Subscription.renew(activity)
        invoke.resolve(JSObject().put("state", state))
    }

    @Command
    fun turnOnNotifications(invoke: Invoke) = run(invoke) {
        Subscription.setOff(activity, false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            requestPermissionForAlias(NOTIFICATIONS, invoke, "askedForNotifications")
        } else {
            notifications(invoke)
        }
    }

    @PermissionCallback
    fun askedForNotifications(invoke: Invoke) = notifications(invoke)

    @Command
    fun turnOffNotifications(invoke: Invoke) = run(invoke) {
        Subscription.setOff(activity, true)
        Subscription.end(activity)
        Native.setEndpoint(null)
        notifications(invoke)
    }

    @Command
    fun takeOpened(invoke: Invoke) {
        invoke.resolve(JSObject().put("about", about))
        about = null
    }

    /** Keeps the app, and its camera session, ready to come straight back. */
    @Command
    fun leave(invoke: Invoke) {
        activity.runOnUiThread { activity.moveTaskToBack(true) }
        invoke.resolve()
    }

    @Command
    fun insets(invoke: Invoke) {
        activity.runOnUiThread {
            invoke.resolve(measure(ViewCompat.getRootWindowInsets(activity.window.decorView)))
        }
    }

    private fun receive(intent: Intent?) {
        // Android repeats the last one when the app is picked from the recent ones. Following it
        // again would open a photo nobody asked for.
        val repeated = intent != null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        intent?.getStringExtra(EXTRA_ABOUT)?.takeUnless { repeated }?.let {
            about = it
            trigger("opened", JSObject())
        }
        val link = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.data ?: return
        if (link.scheme != returnScheme) return
        // Used once. Otherwise recreating the activity would replay an old sign-in.
        intent.data = null
        if (returnHandler == null) waitingReturn = link.toString() else deliver(link.toString())
    }

    private fun deliver(url: String) {
        returnHandler?.send(JSObject().put("url", url))
    }

    /**
     * The window draws edge to edge, so the page has to be told where the bars and keyboard are.
     * The keyboard's final height is sent as it starts moving, letting the page animate alongside
     * it instead of chasing it frame by frame across the bridge.
     */
    private fun watchInsets(webView: WebView) {
        val root = activity.window.decorView
        // Newer webviews also react to the keyboard, by panning the page. Two things moving the
        // caption at once looks like a stumble, so the webview never hears about it.
        ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
            val withoutKeyboard = WindowInsetsCompat.Builder(insets)
                .setInsets(WindowInsetsCompat.Type.ime(), Insets.NONE)
                .build()
            ViewCompat.onApplyWindowInsets(view, withoutKeyboard)
        }
        ViewCompat.setWindowInsetsAnimationCallback(
            root,
            object : WindowInsetsAnimationCompat.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                override fun onStart(
                    animation: WindowInsetsAnimationCompat,
                    bounds: WindowInsetsAnimationCompat.BoundsCompat,
                ): WindowInsetsAnimationCompat.BoundsCompat {
                    send()
                    return bounds
                }

                override fun onProgress(
                    insets: WindowInsetsCompat,
                    running: MutableList<WindowInsetsAnimationCompat>,
                ) = insets

                override fun onEnd(animation: WindowInsetsAnimationCompat) = send()
            },
        )
        root.post(::send)
    }

    private fun send() {
        trigger("insets", measure(ViewCompat.getRootWindowInsets(activity.window.decorView)))
    }

    private fun measure(insets: WindowInsetsCompat?): JSObject {
        val density = activity.resources.displayMetrics.density
        val bars = insets?.getInsets(
            WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
        )
        val keyboard = insets?.getInsets(WindowInsetsCompat.Type.ime())
        return JSObject()
            .put("top", (bars?.top ?: 0) / density)
            .put("bottom", (bars?.bottom ?: 0) / density)
            .put("keyboard", (keyboard?.bottom ?: 0) / density)
    }

    private fun run(invoke: Invoke, block: () -> Unit) {
        try {
            block()
        } catch (error: Exception) {
            invoke.reject(error.message ?: "something went wrong")
        }
    }
}
