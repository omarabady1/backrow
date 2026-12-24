package app.backrow.phone

import android.content.Context
import android.view.Surface

/**
 * The part of the app written in Rust (`android/engine`): mpv playing the movie, the room,
 * and staying in step with it. The names here are the names there.
 */
object Native {
    /** Called from any thread when [snapshot] has something new. */
    @Volatile
    var onChange: (() -> Unit)? = null

    fun load() {
        System.loadLibrary("mpv")
        System.loadLibrary("backrow_phone")
    }

    external fun prepare(context: Context, data: String, server: String)

    /** Starts the engine. Gives what went wrong, or nothing. */
    external fun start(): String

    /** What to show, as JSON. */
    external fun snapshot(): String

    /** What the person did, as JSON. */
    external fun send(command: String)

    external fun open(address: String, name: String, size: Long)

    external fun surface(surface: Surface?)

    external fun surfaceSize(width: Int, height: Int)

    /** Called by the Rust part, from any thread. */
    fun changed() {
        onChange?.invoke()
    }
}
