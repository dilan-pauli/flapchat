package viewonce.camera

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.util.Size
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.annotation.OptIn
import androidx.appcompat.app.AppCompatActivity
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalZeroShutterLag
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.UseCaseGroup
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.core.view.doOnAttach
import androidx.core.view.doOnNextLayout
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

private const val TAG = "CameraLayer"
private const val FULL_CAPTURE_TIMEOUT_S = 10L
private const val RETRY_MS = 1000L

/** Unsent shots kept in memory. Older ones are dropped, so a leak in the UI can't exhaust it. */
private const val MAX_HELD_SHOTS = 3

internal class Shot(val id: Int, val frozenMs: Long)

/**
 * The camera, stacked bottom to top as: live preview, still, webview.
 *
 * The "still" view covers the preview whenever live frames would be wrong or missing: after the
 * shutter, while switching lenses, and while coming back from the background. That is what keeps
 * the screen from ever flashing black. Everything here runs on the main thread unless noted.
 */
internal class CameraLayer(
    private val activity: AppCompatActivity,
    private val webView: WebView,
    private val onReady: (coldStartMs: Long) -> Unit,
) {
    private val preview = PreviewView(activity).apply {
        layoutParams = fill()
        setBackgroundColor(Color.BLACK)
        scaleType = PreviewView.ScaleType.FILL_CENTER
    }
    private val still = ImageView(activity).apply {
        layoutParams = fill()
        scaleType = ImageView.ScaleType.CENTER_CROP
        visibility = View.GONE
    }
    private val worker = Executors.newSingleThreadExecutor()

    private val shots = ConcurrentHashMap<Int, CompletableFuture<Bitmap>>()
    private var nextId = 1
    /** The shot being captioned, or null when the preview is live. */
    private var showing: Int? = null

    private var started = false
    private var closed = false
    private var provider: ProcessCameraProvider? = null
    private var capture: ImageCapture? = null

    var frontFacing = false
        private set
    var coldStartMs: Long? = null
        private set
    val streaming get() = preview.previewStreamState.value == PreviewView.StreamState.STREAMING
    val canFlip get() = provider?.let {
        it.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) && it.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)
    } ?: false

    init {
        webView.setBackgroundColor(Color.TRANSPARENT)
        webView.doOnAttach {
            val parent = webView.parent as ViewGroup
            parent.setBackgroundColor(Color.BLACK)
            parent.addView(preview, 0)
            parent.addView(still, 1)
        }
        preview.previewStreamState.observe(activity) { state ->
            if (state != PreviewView.StreamState.STREAMING) return@observe
            if (coldStartMs == null) {
                val ms = SystemClock.uptimeMillis() - Process.getStartUptimeMillis()
                Log.i(TAG, "first live frame after $ms ms")
                coldStartMs = ms
                onReady(ms)
            }
            if (showing == null) uncover()
        }
    }

    /**
     * The page asks for this too, and usually while the camera is already opening. Binding a
     * second time would make it start over, so only the first request counts.
     */
    fun start(front: Boolean) {
        if (started && front == frontFacing) return
        started = true
        frontFacing = front
        open()
    }

    private fun open() {
        if (closed) return
        val pending = ProcessCameraProvider.getInstance(activity)
        pending.addListener({
            try {
                provider = pending.get()
                bind()
            } catch (error: Exception) {
                // Another app or a busy phone can hold the camera service up. It comes back.
                Log.w(TAG, "the camera could not be opened, trying again", error)
                preview.postDelayed(::open, RETRY_MS)
            }
        }, ContextCompat.getMainExecutor(activity))
    }

    fun flip() {
        if (!canFlip) return
        cover()
        frontFacing = !frontFacing
        bind()
    }

    /** Keeps the last frame up while the camera restarts. Call when leaving the foreground. */
    fun pause() {
        if (showing == null) cover()
    }

    fun shoot(): Shot {
        val capture = checkNotNull(capture) { "camera is not ready" }
        val startedAt = SystemClock.uptimeMillis()
        val id = nextId++
        val frame = preview.bitmap

        showing = id
        if (frame != null) showStill(frame)
        webView.performHapticFeedback(
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM
            else HapticFeedbackConstants.VIRTUAL_KEY,
        )

        val result = CompletableFuture<Bitmap>()
        shots[id] = result
        shots.keys.filter { it <= id - MAX_HELD_SHOTS }.forEach(shots::remove)

        val mirrored = frontFacing
        capture.takePicture(worker, object : ImageCapture.OnImageCapturedCallback() {
            override fun onCaptureSuccess(image: ImageProxy) {
                val full = runCatching { image.use { it.toPreviewBitmap(mirrored) } }
                finish(full.getOrNull(), full.exceptionOrNull())
            }

            override fun onError(exception: ImageCaptureException) = finish(null, exception)

            private fun finish(full: Bitmap?, error: Throwable?) {
                if (error != null) Log.w(TAG, "full capture failed, keeping the preview frame", error)
                val photo = full ?: frame
                if (photo == null) {
                    result.completeExceptionally(error ?: IllegalStateException("no image"))
                    return
                }
                Log.i(TAG, "shot $id ready, ${photo.width}x${photo.height} after ${SystemClock.uptimeMillis() - startedAt} ms")
                result.complete(photo)
                activity.runOnUiThread { if (showing == id) showStill(photo) }
            }
        })
        val frozenMs = SystemClock.uptimeMillis() - startedAt
        Log.i(TAG, "shot $id frozen in $frozenMs ms")
        return Shot(id, frozenMs)
    }

    /** Back to the live preview. An unsent shot stays available to [compose]. */
    fun live() {
        showing = null
        uncover()
    }

    fun discard(id: Int) {
        shots.remove(id)
        if (showing == id) live()
    }

    /** Runs [done] off the main thread with the finished JPEG and its size. */
    fun compose(id: Int, caption: ByteArray?, top: Float, done: (Result<Triple<ByteArray, Int, Int>>) -> Unit) {
        val shot = shots.remove(id)
        // Not on `worker`: this waits for the capture that `worker` is about to deliver.
        CompletableFuture.runAsync {
            done(runCatching {
                val photo = checkNotNull(shot) { "that photo is no longer available" }
                    .get(FULL_CAPTURE_TIMEOUT_S, TimeUnit.SECONDS)
                val startedAt = SystemClock.uptimeMillis()
                val jpeg = burnIn(photo, caption, top)
                Log.i(TAG, "shot $id finished, ${jpeg.size / 1024} KB in ${SystemClock.uptimeMillis() - startedAt} ms")
                Triple(jpeg, photo.width, photo.height)
            })
        }
    }

    fun close() {
        closed = true
        provider?.unbindAll()
        worker.shutdown()
        shots.clear()
    }

    @OptIn(ExperimentalZeroShutterLag::class)
    private fun bind() {
        val provider = provider ?: return
        if (closed) return
        val viewPort = preview.viewPort ?: run {
            Log.i(TAG, "waiting for the preview to be laid out")
            preview.doOnNextLayout { bind() }
            return
        }
        val wanted = if (frontFacing) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
        val selector = if (provider.hasCamera(wanted)) wanted else {
            frontFacing = !frontFacing
            if (frontFacing) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
        }

        val live = Preview.Builder()
            .setResolutionSelector(wide(Size(1920, 1080)))
            .build()
            .also { it.surfaceProvider = preview.surfaceProvider }
        // Falls back to minimum latency by itself on phones without zero-shutter-lag support.
        val stills = ImageCapture.Builder()
            .setCaptureMode(ImageCapture.CAPTURE_MODE_ZERO_SHUTTER_LAG)
            .setFlashMode(ImageCapture.FLASH_MODE_OFF)
            .setResolutionSelector(wide(Size(2560, 1440)))
            .build()

        provider.unbindAll()
        provider.bindToLifecycle(
            activity,
            selector,
            // One viewport for both, so the photo is framed exactly like the preview.
            UseCaseGroup.Builder().setViewPort(viewPort).addUseCase(live).addUseCase(stills).build(),
        )
        capture = stills
    }

    private fun wide(target: Size) = ResolutionSelector.Builder()
        .setAspectRatioStrategy(AspectRatioStrategy.RATIO_16_9_FALLBACK_AUTO_STRATEGY)
        .setResolutionStrategy(
            ResolutionStrategy(target, ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER),
        )
        .build()

    private fun cover() {
        preview.bitmap?.let(::showStill)
    }

    private fun showStill(bitmap: Bitmap) {
        still.animate().cancel()
        still.alpha = 1f
        still.setImageBitmap(bitmap)
        still.visibility = View.VISIBLE
    }

    private fun uncover() {
        if (still.visibility != View.VISIBLE || !streaming) return
        still.animate().alpha(0f).setDuration(120).withEndAction {
            still.visibility = View.GONE
            still.setImageDrawable(null)
        }
    }

    private fun fill() = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT,
    )
}
