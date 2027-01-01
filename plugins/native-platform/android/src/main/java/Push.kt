package viewonce.platform

import android.app.Activity
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.PersistableBundle
import android.util.Log
import androidx.core.app.NotificationManagerCompat
import java.util.concurrent.Executors
import kotlin.concurrent.thread
import org.json.JSONArray
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage
import org.unifiedpush.android.embedded_fcm_distributor.EmbeddedDistributorReceiver
import org.unifiedpush.android.embedded_fcm_distributor.Gateway

private const val TAG = "Push"
private const val JOB = 1
private const val MESSAGE = "message"
private const val OFF = "off"

/** The arrangement with whichever push service this phone has. */
internal object Subscription {
    private fun prefs(context: Context) = context.getSharedPreferences("notifications", Context.MODE_PRIVATE)

    fun possible(context: Context) = UnifiedPush.getDistributors(context).isNotEmpty()

    /** Turned off in the app. Separate from Android's own permission. */
    fun isOff(context: Context) = prefs(context).getBoolean(OFF, false)

    fun setOff(context: Context, off: Boolean) = prefs(context).edit().putBoolean(OFF, off).apply()

    /**
     * Push services want to be asked again each time an app starts. One that the person installed
     * is used if there is one, and Google's otherwise.
     */
    fun renew(activity: Activity) = UnifiedPush.tryUseCurrentOrDefaultDistributor(activity) { found ->
        if (found) UnifiedPush.register(activity.applicationContext)
    }

    fun end(context: Context) = UnifiedPush.unregister(context)
}

/** Hears from the push service, with or without the app on screen. */
class Push : PushService() {
    override fun onMessage(message: PushMessage, instance: String) {
        val context = applicationContext
        if (Screen.visible || !NotificationManagerCompat.from(context).areNotificationsEnabled()) return
        val text = String(message.content)
        LookAgain.schedule(context, text)
        Finder.find(context, text)
    }

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) = pass(endpoint.url)

    override fun onUnregistered(instance: String) = pass(null)

    /** The next start asks again. */
    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        Log.w(TAG, "the push service said no: $reason")
    }

    private fun pass(endpoint: String?) {
        val context = applicationContext
        thread {
            Native.start(context)
            Native.setEndpoint(endpoint)
        }
    }
}

/** Finds out what a push was about, and says so. Nothing is ever said twice. */
private object Finder {
    private val worker = Executors.newSingleThreadExecutor()

    fun find(context: Context, message: String, lastChance: Boolean = false, done: () -> Unit = {}) =
        worker.execute {
            try {
                Native.start(context)
                val news = Native.check(message, if (lastChance) 40 else 20)
                if (news != null) {
                    Notifications.show(context, JSONArray(news))
                    if (!lastChance) LookAgain.cancel(context)
                } else if (lastChance) {
                    Notifications.showUnknown(context)
                }
            } catch (error: Exception) {
                Log.e(TAG, "couldn't find out what arrived", error)
            } finally {
                done()
            }
        }
}

/**
 * A push only buys a few seconds before Android may freeze the app again, which is usually plenty.
 * This is for when it isn't: a job is left to finish, and waits for a connection if there is none.
 */
class LookAgain : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        val message = params.extras.getString(MESSAGE).orEmpty()
        Finder.find(applicationContext, message, lastChance = true) { jobFinished(params, false) }
        return true
    }

    override fun onStopJob(params: JobParameters) = true

    companion object {
        private fun jobs(context: Context) = context.getSystemService(JobScheduler::class.java)

        fun schedule(context: Context, message: String) {
            val job = JobInfo.Builder(JOB, ComponentName(context, LookAgain::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setExtras(PersistableBundle().apply { putString(MESSAGE, message) })
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                if (jobs(context).schedule(job.setExpedited(true).build()) == JobScheduler.RESULT_SUCCESS) return
                // Used up what Android allows in a day. An ordinary one may be slower.
                job.setExpedited(false)
            }
            jobs(context).schedule(job.build())
        }

        fun cancel(context: Context) = jobs(context).cancel(JOB)
    }
}

/**
 * Google's push service, for phones where the person hasn't installed another. It only takes
 * messages signed in a way that Matrix servers can't, so a relay signs them on the way.
 */
class GooglePush : EmbeddedDistributorReceiver() {
    private var relay: Gateway? = null
    override val gateway get() = relay

    override fun onReceive(context: Context, intent: Intent) {
        relay = object : Gateway {
            override val vapid = context.setting("googleRelayKey")
            override fun getEndpoint(token: String) = "${context.setting("googleRelay")}?t=$token"
        }
        super.onReceive(context, intent)
    }
}
