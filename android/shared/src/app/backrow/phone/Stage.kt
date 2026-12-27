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
import android.system.Os
import android.view.View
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
    private val sound = Sound(activity)
    val folder = MovieFolder(activity)

    private var picked: ((String) -> Unit)? = null
        set(value) {
            field = value
            onPicking(value != null)
        }

    /** Told when the person goes to choose a file, and when they're back. */
    var onPicking: (Boolean) -> Unit = {}

    /** Before anything else of the app. */
    fun prepare() {
        val app = activity.applicationContext
        Native.load()
        Native.files = files
        // Another service that knows which parts of a movie to skip.
        activity.testing("skips")?.let { Os.setenv("BACKROW_SKIPS", it, true) }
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

    /** The movie that's open, or nothing, for the phone's own sound and buttons. */
    fun hear(title: String?, playing: Boolean) = sound.follow(title, playing)

    /** The activity is over. */
    fun end() = sound.end()

    /** Keeps the screen on while something goes on that the person waits for. */
    fun awake(on: Boolean) {
        val awake = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) activity.window.addFlags(awake) else activity.window.clearFlags(awake)
    }

    /** Fills the screen sideways while there's a movie. */
    fun watch(on: Boolean) = activity.runOnUiThread {
        if (on == watching) return@runOnUiThread
        watching = on
        activity.requestedOrientation = if (on) {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
        val window = activity.window
        if (Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.run {
                systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                if (on) hide(WindowInsets.Type.systemBars()) else show(WindowInsets.Type.systemBars())
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.run {
                val hidden = View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                systemUiVisibility = if (on) {
                    systemUiVisibility or hidden
                } else {
                    systemUiVisibility and hidden.inv()
                }
            }
        }
    }

    /**
     * Nobody watches without the others, so the movie stops for all when the app leaves the
     * screen. A download waits until it's back. In the small window it's still on screen.
     */
    fun shown(on: Boolean) {
        // Choosing a file covers the app as well, for a moment.
        if (on || picked == null) Native.send("movie", """{"do":"screen","shown":$on}""")
    }

    /**
     * Says when it's another one, whether it's one that's paid by how much is used, and when it's
     * back after it was gone.
     */
    private fun followConnection(app: Context) {
        if (following) return
        following = true
        val network = app.getSystemService(ConnectivityManager::class.java)
        network.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            private var online = false

            override fun onLost(which: Network) {
                online = false
            }

            // The room's connection was on the last one.
            override fun onAvailable(which: Network) =
                Native.send("movie", """{"do":"newNetwork"}""")

            override fun onCapabilitiesChanged(which: Network, can: NetworkCapabilities) {
                val metered = !can.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                Native.send("movie", """{"do":"connection","metered":$metered}""")
                val works = can.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                if (works && !online) Native.send("browse", """{"do":"again"}""")
                online = works
            }
        })
    }

    private companion object {
        const val PICK = 71
        var following = false
    }
}
