package viewonce.platform

import android.content.Context
import android.content.pm.PackageManager
import org.json.JSONObject

/** What the manifest was given when the app was built. */
internal fun Context.setting(name: String): String =
    packageManager.getApplicationInfo(packageName, PackageManager.GET_META_DATA)
        .metaData.getString("viewonce.$name").orEmpty()

/** What Rust asks of Android, by name. None of it needs the app to be on screen. */
internal class Phone(private val context: Context) {
    private val secrets = SecretStore(context)

    fun identity(): String = JSONObject()
        .put("name", context.applicationInfo.loadLabel(context.packageManager).toString())
        .put("id", context.packageName)
        .put("website", context.setting("website"))
        .put("returnScheme", context.setting("returnScheme"))
        .put("pushRelay", context.setting("pushRelay"))
        .toString()

    fun folder(): String = context.dataDir.path

    fun secret(key: String): String? = secrets.get(key)

    fun setSecret(key: String, value: String) = secrets.set(key, value)

    fun removeSecret(key: String) = secrets.remove(key)

    fun forgetNotifications() {
        Subscription.end(context)
        Notifications.clear(context)
    }
}
