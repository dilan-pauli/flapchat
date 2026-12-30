package viewonce.platform

import android.content.Context

/** Implemented in Rust. Call once, after the native library has loaded and before any request. */
object Tls {
    @JvmStatic
    external fun init(context: Context)
}
