package app.backrow.phone

import android.app.Activity
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONObject

sealed interface Update {
    /** The test app doesn't update itself. */
    data object Off : Update

    data object Checking : Update

    data object Newest : Update

    /** There's a newer one, and it isn't downloaded by itself on mobile data. */
    data class Found(val version: String, val size: Long) : Update

    data class Downloading(val version: String, val percent: Int) : Update

    /** [problem] is why Android didn't install it, if it was tried. */
    data class Ready(
        val version: String,
        val file: File,
        /** Android first shows a page to allow installs from BackRow. */
        val asks: Boolean,
        val problem: String? = null,
    ) : Update

    data class Installing(val version: String) : Update

    data class Failed(val why: String) : Update
}

/**
 * Keeps the installed app up to date from the public releases: it looks for a newer version when the
 * app is opened, downloads it, and gives it to Android to install when the person says so.
 */
object Updates {
    private val state = MutableStateFlow<Update>(Update.Off)
    val update: StateFlow<Update> = state

    /** The version this is. */
    lateinit var version: String
        private set

    /** Whether BackRow may install apps. Android wants the person to allow it once. */
    private val allowed get() = app.packageManager.canRequestPackageInstalls()

    private lateinit var app: Context
    private lateinit var folder: File
    private var list = LIST
    private var testing = false

    /** The person was sent to allow installs, and the update goes on once they have. */
    private var asking = false

    /** Everything after the start happens here, one thing after the other. */
    private val work = Executors.newSingleThreadScheduledExecutor()

    /** What [find] gave, for [download]. */
    private var release = JSONObject()

    /** When it's time to look again, since the phone was turned on. */
    private var next = 0L

    fun start(activity: Activity) {
        if (::app.isInitialized) return
        app = activity.applicationContext
        folder = File(app.filesDir, "updates")
        version = app.packageManager.getPackageInfo(app.packageName, 0).versionName.orEmpty()
        activity.testing("updates")?.let {
            list = it
            testing = true
        }
        if (app.packageName.endsWith(".test") && !testing) return
        state.value = Update.Checking
        work.execute(::look)
    }

    /** The app came to the front: looks again now and then, and downloads what waited for Wi-Fi. */
    fun shown() = work.execute {
        val now = state.value
        val asked = asking
        asking = false
        when {
            now is Update.Ready -> if (asked && allowed) install(now)
            now is Update.Found && !onMobileData() -> bring()
            (now is Update.Newest || now is Update.Failed) && passed() >= next -> look()
            // Android asked something and was left. If it did get a yes, the app closes before this.
            now is Update.Installing ->
                work.schedule({ notInstalled(null) }, 10, TimeUnit.SECONDS)
        }
    }

    fun checkNow() = work.execute { if (state.value !is Update.Off) look() }

    /** Downloads what was found, on mobile data too. */
    fun downloadNow() = work.execute { if (state.value is Update.Found) bring() }

    private fun look() {
        state.value = Update.Checking
        val found = JSONObject(find(list, testing, folder.path, version))
        if (found.has("problem")) return fail(found)
        next = passed() + EVERY
        val newer = found.optJSONObject("release")
        if (newer == null) {
            state.value = Update.Newest
            return
        }
        release = newer
        state.value = Update.Found(newer.getString("version"), newer.getLong("size"))
        if (!onMobileData()) bring()
    }

    private fun bring() {
        val version = release.getString("version")
        state.value = Update.Downloading(version, 0)
        val done = JSONObject(download(list, testing, folder.path, release.toString()))
        if (done.has("problem")) return fail(done)
        state.value = Update.Ready(version, File(done.getString("file")), !allowed)
    }

    private fun fail(answer: JSONObject) {
        val why = answer.getString("problem")
        Log.w(TAG, "Couldn't update: $why")
        next = passed() + TRY_AGAIN
        state.value = Update.Failed(why)
    }

    /**
     * Gives the version that's ready to Android, after the page to allow it if that's needed. Android
     * 11 and before then asks about each update. It closes the app to install.
     */
    fun install(from: Context) = work.execute {
        val ready = state.value as? Update.Ready ?: return@execute
        if (allowed) return@execute install(ready)
        val page = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}"))
        try {
            asking = true
            from.startActivity(page)
        } catch (e: ActivityNotFoundException) {
            // Android then asks in its own way.
            asking = false
            install(ready)
        }
    }

    private fun install(ready: Update.Ready) {
        state.value = Update.Installing(ready.version)
        handed = ready
        try {
            give(ready.file)
        } catch (e: IOException) {
            Log.w(TAG, "Couldn't install the update", e)
            state.value = ready.copy(problem = "There may not be enough room on this phone.")
        }
    }

    /** What Android was given to install. */
    private var handed: Update.Ready? = null

    private fun give(file: File) {
        val installer = app.packageManager.packageInstaller
        // What an earlier try left behind.
        for (old in installer.mySessions) installer.abandonSession(old.sessionId)
        val params = SessionParams(SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(app.packageName)
        params.setSize(file.length())
        if (Build.VERSION.SDK_INT >= 31) {
            params.setRequireUserAction(SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            session.openWrite("BackRow.apk", 0, file.length()).use { to ->
                file.inputStream().use { it.copyTo(to) }
                session.fsync(to)
            }
            // Android fills in how it went.
            val open = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
            val tell = Intent(app, UpdateReceiver::class.java)
            val told = PendingIntent.getBroadcast(app, id, tell, PendingIntent.FLAG_UPDATE_CURRENT or open)
            session.commit(told.intentSender)
        }
    }

    /** Android didn't install it, or the person didn't let it. */
    internal fun notInstalled(problem: String?) = work.execute {
        val ready = handed ?: return@execute
        if (state.value is Update.Installing) state.value = ready.copy(problem = problem)
    }

    private fun onMobileData() =
        app.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered

    private fun passed() = SystemClock.elapsedRealtime()

    // ---- the Rust part, `updates.rs` ----

    private external fun find(list: String, private: Boolean, folder: String, current: String): String

    private external fun download(list: String, private: Boolean, folder: String, release: String): String

    /** Called by [download]. */
    private fun progress(percent: Int) {
        state.value = Update.Downloading(release.getString("version"), percent)
    }

    private const val TAG = "BackRow"

    /** Apart from the PC app's releases, one of which is the newest there. */
    private const val LIST =
        "https://github.com/omarabady1/backrow/releases/download/android/android.yml"
    private val EVERY = TimeUnit.HOURS.toMillis(6)
    private val TRY_AGAIN = TimeUnit.MINUTES.toMillis(30)
}

/** Hears from Android how installing goes. After it worked, this version isn't there to hear it. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val said = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        val problem = when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                // Not behind something that an earlier one left open.
                ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                context.startActivity(ask)
                return
            }
            PackageInstaller.STATUS_SUCCESS -> return
            PackageInstaller.STATUS_FAILURE_ABORTED -> null
            PackageInstaller.STATUS_FAILURE_STORAGE -> "There isn't enough room on this phone."
            PackageInstaller.STATUS_FAILURE_BLOCKED -> "This phone doesn't allow it."
            PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
                "It doesn't fit the BackRow on this phone."
            else -> "Android couldn't install it."
        }
        Log.w("BackRow", "The update wasn't installed: $said")
        Updates.notInstalled(problem)
    }
}
