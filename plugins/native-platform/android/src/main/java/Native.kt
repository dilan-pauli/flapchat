package viewonce.platform

import android.content.Context

/** Implemented in Rust. Works whether or not the app is on screen. */
object Native {
    private var started = false

    /** Comes first, and before Tauri, because the first thing Rust does is go online. */
    @Synchronized
    fun start(context: Context) {
        if (started) return
        System.loadLibrary("client_lib")
        init(context.applicationContext, Phone(context.applicationContext))
        started = true
    }

    @JvmStatic
    private external fun init(context: Context, phone: Phone)

    /**
     * Finds out what a push was about, which takes up to this many seconds. Returns what to say
     * as a JSON list, or null if there was no way to find out.
     */
    @JvmStatic
    external fun check(message: String, seconds: Int): String?

    /** Where the push service takes messages for this phone, or null if it no longer does. */
    @JvmStatic
    external fun setEndpoint(url: String?)

    @JvmStatic
    external fun setVisible(visible: Boolean)
}
