package app.backrow.phone

import android.app.Activity
import android.content.Intent
import android.content.pm.ActivityInfo
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.provider.Settings
import android.system.Os
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread

/** What both test apps need of their activity: choosing a movie, and the screen while watching. */
class Stage(private val activity: Activity) {
    private var watching = false

    /** Before anything else of the app. */
    fun prepare(library: String) {
        testing("env")?.split(';')?.forEach {
            Os.setenv(it.substringBefore('='), it.substringAfter('='), true)
        }
        Native.load(library)
        Native.stage = this
        Native.prepare(activity.applicationContext, activity.filesDir.path, testing("server") ?: SERVER)
    }

    /** What a computer asked for with `am start --es`, if the phone is set up for that. */
    private fun testing(name: String): String? =
        activity.intent.getStringExtra(name)?.takeIf {
            Settings.Global.getInt(activity.contentResolver, Settings.Global.ADB_ENABLED, 0) == 1
        }

    fun pickMovie() = activity.runOnUiThread {
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            // Android doesn't know every movie file for one, MKV among them.
            .setType("*/*")
        @Suppress("DEPRECATION")
        activity.startActivityForResult(pick, PICK)
    }

    /** Whether the result was this one's. */
    fun onResult(request: Int, result: Int, data: Intent?): Boolean {
        if (request != PICK) return false
        val uri = data?.data
        if (result == Activity.RESULT_OK && uri != null) open(uri)
        return true
    }

    private fun open(uri: Uri) = thread {
        var name = "Movie"
        var size = 0L
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        activity.contentResolver.query(uri, columns, null, null, null)?.use {
            if (it.moveToFirst()) {
                name = it.getString(0) ?: name
                size = it.getLong(1)
            }
        }
        try {
            // mpv reads the open file, and closes it.
            val file = activity.contentResolver.openFileDescriptor(uri, "r") ?: return@thread
            Native.open("fdclose://${file.detachFd()}", name, size)
        } catch (e: IOException) {
            Native.open(uri.toString(), name, size)
        } catch (e: SecurityException) {
            Native.open(uri.toString(), name, size)
        }
    }

    /** The movie that comes with the app: 1080p HEVC with AC-3 sound and Arabic subtitles. */
    fun playSample() {
        thread {
            val sample = File(activity.cacheDir, "Sample.mkv")
            val packed = activity.assets.openFd("sample.mkv").use { it.length }
            if (sample.length() != packed) {
                activity.assets.open("sample.mkv").use { from ->
                    sample.outputStream().use { from.copyTo(it) }
                }
            }
            Native.open(sample.path, sample.name, sample.length())
        }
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

    /** The app left the screen: nobody watches without the others, so the movie stops for all. */
    fun hidden() = Native.send("""{"do":"hidden"}""")

    private companion object {
        const val SERVER = "https://backrow.abadyapps.workers.dev"
        const val PICK = 71
    }
}
