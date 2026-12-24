package app.backrow.phone

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.provider.Settings
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager

/** What a computer asked for with `am start --es`, if the phone is set up for that. */
internal fun Activity.testing(name: String): String? =
    intent.getStringExtra(name)?.takeIf {
        Settings.Global.getInt(contentResolver, Settings.Global.ADB_ENABLED, 0) == 1
    }

/** What the app needs of its activity: choosing a file, and the screen while watching. */
class Stage(private val activity: Activity) {
    // The activity has no context yet while it's being made.
    private val files by lazy { PickedFiles(activity.applicationContext) }
    private var watching = false
    val folder = MovieFolder(activity)

    private var picked: ((String) -> Unit)? = null

    /** Before anything else of the app. */
    fun prepare() {
        val app = activity.applicationContext
        Native.load()
        Native.files = files
        val movies = MovieFolder.usual(app).path
        Native.prepare(app, app.filesDir.path, movies, activity.testing("server").orEmpty())
    }

    /** Starts the Rust part, or finds it running. Gives what went wrong, or nothing. */
    fun start(): String {
        val problem = Native.start()
        if (problem.isEmpty()) {
            followConnection(activity.applicationContext)
            folder.start()
        }
        return problem
    }

    /** Has the person choose a file, and gives its address. */
    fun pick(then: (String) -> Unit) {
        picked = then
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            // Android doesn't know every movie file for one, MKV among them.
            .setType("*/*")
        @Suppress("DEPRECATION")
        activity.startActivityForResult(pick, PICK)
    }

    /** Whether the result was this one's. */
    fun onResult(request: Int, result: Int, data: Intent?): Boolean {
        if (request != PICK) return folder.onResult(request, result, data)
        val uri = data?.data
        if (result == Activity.RESULT_OK && uri != null) {
            files.keep(uri)
            picked?.invoke(uri.toString())
        }
        picked = null
        return true
    }

    /** Fills the screen sideways and keeps it on while there's a movie. */
    fun watch(on: Boolean) = activity.runOnUiThread {
        if (on == watching) return@runOnUiThread
        watching = on
        activity.requestedOrientation = if (on) {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
        val window = activity.window
        val awake = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) window.addFlags(awake) else window.clearFlags(awake)
        if (Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.run {
                systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                if (on) hide(WindowInsets.Type.systemBars()) else show(WindowInsets.Type.systemBars())
            }
        }
    }

    /**
     * Nobody watches without the others, so the movie stops for all when the app leaves the
     * screen. A download waits until it's back.
     */
    fun shown(on: Boolean) {
        // Choosing a file covers the app as well, for a moment.
        if (on || picked == null) Native.send("movie", """{"do":"screen","shown":$on}""")
    }

    /** Says when it's another one, and whether it's one that's paid by how much is used. */
    private fun followConnection(app: Context) {
        if (following) return
        following = true
        val network = app.getSystemService(ConnectivityManager::class.java)
        network.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            // The room's connection was on the last one.
            override fun onAvailable(which: Network) =
                Native.send("movie", """{"do":"newNetwork"}""")

            override fun onCapabilitiesChanged(which: Network, can: NetworkCapabilities) {
                val metered = !can.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                Native.send("movie", """{"do":"connection","metered":$metered}""")
            }
        })
    }

    private companion object {
        const val PICK = 71
        var following = false
    }
}
