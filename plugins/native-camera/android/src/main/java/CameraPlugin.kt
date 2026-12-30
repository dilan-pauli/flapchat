package viewonce.camera

import android.Manifest
import android.app.Activity
import android.content.Context
import android.util.Base64
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

private const val CAMERA = "camera"
private const val PREFS = "camera"
private const val PREF_FRONT = "front"

@InvokeArg
class StartArgs {
    var front: Boolean? = null
}

@InvokeArg
class ShotArgs {
    var id: Int = 0
}

@InvokeArg
class ComposeArgs {
    var id: Int = 0
    var caption: String? = null
    var top: Float = 0f
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.CAMERA], alias = CAMERA)])
class CameraPlugin(private val activity: Activity) : Plugin(activity) {
    private var layer: CameraLayer? = null
    private val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    override fun load(webView: WebView) {
        super.load(webView)
        layer = CameraLayer(activity as AppCompatActivity, webView) { coldStartMs ->
            trigger("ready", JSObject().put("coldStartMs", coldStartMs))
        }
        // Don't wait for the page. If we're allowed, the picture is live before the UI is.
        if (allowed()) layer?.start(prefs.getBoolean(PREF_FRONT, false))
    }

    override fun onPause(activity: AppCompatActivity) {
        layer?.pause()
    }

    override fun onDestroy(activity: AppCompatActivity) {
        layer?.close()
        layer = null
    }

    @Command
    fun state(invoke: Invoke) = onLayer(invoke) { invoke.resolve(describe(it)) }

    @Command
    fun start(invoke: Invoke) = onLayer(invoke) {
        check(allowed()) { "camera permission has not been granted" }
        val front = invoke.parseArgs(StartArgs::class.java).front ?: prefs.getBoolean(PREF_FRONT, false)
        it.start(front)
        invoke.resolve(describe(it))
    }

    @Command
    fun flip(invoke: Invoke) = onLayer(invoke) {
        it.flip()
        prefs.edit().putBoolean(PREF_FRONT, it.frontFacing).apply()
        invoke.resolve(describe(it))
    }

    @Command
    fun shoot(invoke: Invoke) = onLayer(invoke) {
        val shot = it.shoot()
        invoke.resolve(JSObject().put("id", shot.id).put("frozenMs", shot.frozenMs))
    }

    @Command
    fun live(invoke: Invoke) = onLayer(invoke) {
        it.live()
        invoke.resolve()
    }

    @Command
    fun discard(invoke: Invoke) = onLayer(invoke) {
        it.discard(invoke.parseArgs(ShotArgs::class.java).id)
        invoke.resolve()
    }

    /** Reachable from Rust only. It is left out of the command list in build.rs on purpose. */
    @Command
    fun compose(invoke: Invoke) = onLayer(invoke) {
        val args = invoke.parseArgs(ComposeArgs::class.java)
        val caption = args.caption?.let { png -> Base64.decode(png, Base64.NO_WRAP) }
        it.compose(args.id, caption, args.top) { result ->
            result.fold(
                { (jpeg, width, height) ->
                    invoke.resolve(
                        JSObject()
                            .put("jpeg", Base64.encodeToString(jpeg, Base64.NO_WRAP))
                            .put("width", width)
                            .put("height", height),
                    )
                },
                { error -> invoke.reject(error.message ?: "the photo could not be finished") },
            )
        }
    }

    private fun allowed() = getPermissionState(CAMERA) == PermissionState.GRANTED

    private fun describe(layer: CameraLayer) = JSObject()
        .put("allowed", allowed())
        .put("streaming", layer.streaming)
        .put("front", layer.frontFacing)
        .put("canFlip", layer.canFlip)
        .put("coldStartMs", layer.coldStartMs)

    private fun onLayer(invoke: Invoke, block: (CameraLayer) -> Unit) {
        activity.runOnUiThread {
            try {
                block(checkNotNull(layer) { "camera is not ready" })
            } catch (error: Exception) {
                invoke.reject(error.message ?: "camera error")
            }
        }
    }
}
