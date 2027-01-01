package viewonce.platform

import android.content.Context

/** Whether anyone is looking. Android knows better than the page does. */
object Screen {
    @Volatile
    internal var visible = false
        private set

    fun shown(context: Context) {
        visible = true
        Native.setVisible(true)
        // Whatever they were about is in front of you now.
        Notifications.clear(context)
    }

    fun hidden() {
        visible = false
        Native.setVisible(false)
    }
}
