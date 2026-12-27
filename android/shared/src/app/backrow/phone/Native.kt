package app.backrow.phone

import android.content.Context
import android.view.Surface

/**
 * The part of the app written in Rust (`android/engine`): everything but the screens. The names
 * here are the names there.
 */
object Native {
    /** Called from any thread when what an area shows changed: its name, and its JSON. */
    @Volatile
    var onChange: ((String, String) -> Unit)? = null

    /** Opens the files a person picked. */
    @Volatile
    var files: PickedFiles? = null

    fun load() {
        System.loadLibrary("mpv")
        System.loadLibrary("backrow_phone")
    }

    /**
     * Before anything else. [data] is a folder for settings, and [movies] one for downloads.
     * [server] is another room server for testing, or nothing.
     */
    external fun prepare(context: Context, data: String, movies: String, server: String)

    /** Starts it, or finds it running. Gives what went wrong, or nothing. */
    external fun start(): String

    /** What the person did in an area, as JSON. */
    external fun send(area: String, command: String)

    /** The picture at an addon's address, as the file it is. Waits for it. */
    external fun picture(address: String): ByteArray?

    external fun surface(surface: Surface?)

    /** [floats] is for the small window over other apps, where subtitles are larger. */
    external fun surfaceSize(width: Int, height: Int, floats: Boolean)

    // The rest is called by the Rust part, from any thread.

    fun changed(area: String, json: String) {
        onChange?.invoke(area, json)
    }

    /** Opens a picked file for the Rust part, which closes it. Gives -1 when it can't. */
    fun openFile(address: String): Int = files?.open(address) ?: -1

    fun fileName(address: String): String = files?.name(address) ?: "Movie"
}
