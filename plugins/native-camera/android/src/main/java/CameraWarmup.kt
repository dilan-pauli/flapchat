package viewonce.camera

import android.content.Context
import androidx.camera.lifecycle.ProcessCameraProvider

/**
 * Opening CameraX is the slowest part of reaching a live preview, and it does not need a view.
 * The activity starts it before the webview exists, so both load side by side.
 */
object CameraWarmup {
    fun begin(context: Context) {
        ProcessCameraProvider.getInstance(context.applicationContext)
    }
}
