package viewonce.platform

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONArray

/** Says who a tapped notification was about. */
internal const val EXTRA_ABOUT = "viewonce.about"

private const val PHOTOS = "photos"
private const val REQUESTS = "requests"

internal object Notifications {
    /** One for each person. A newer one about the same person takes its place. */
    fun show(context: Context, news: JSONArray) {
        for (i in 0 until news.length()) {
            val notice = news.getJSONObject(i)
            val from = notice.getString("from")
            val name = notice.getString("name")
            if (notice.getString("kind") == "photos") {
                val count = notice.getInt("count")
                post(context, PHOTOS, from, name, if (count == 1) "Sent you a photo" else "Sent you $count photos")
            } else {
                post(context, REQUESTS, from, name, "Wants to be your friend")
            }
        }
    }

    fun showUnknown(context: Context) =
        post(context, PHOTOS, "", "Something arrived", "Your server can’t be reached right now. Open the app to see what it is.")

    fun clear(context: Context) = NotificationManagerCompat.from(context).cancelAll()

    /** Android quietly drops it if the person has said no to notifications. */
    @SuppressLint("MissingPermission")
    private fun post(context: Context, channel: String, about: String, title: String, text: String) {
        if (Screen.visible) return
        val manager = NotificationManagerCompat.from(context)
        manager.createNotificationChannelsCompat(
            listOf(
                NotificationChannelCompat.Builder(PHOTOS, NotificationManagerCompat.IMPORTANCE_HIGH)
                    .setName("Photos").build(),
                NotificationChannelCompat.Builder(REQUESTS, NotificationManagerCompat.IMPORTANCE_DEFAULT)
                    .setName("Friend requests").build(),
            ),
        )
        val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?.putExtra(EXTRA_ABOUT, about)
            ?: Intent()
        val tap = PendingIntent.getActivity(
            context,
            about.hashCode(),
            open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(context.getColor(R.color.notification))
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            // Decides what happens before Android 8, which has no channels.
            .setPriority(if (channel == PHOTOS) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
            .setDefaults(NotificationCompat.DEFAULT_ALL)
            .build()
        manager.notify(about, 0, notification)
    }
}
