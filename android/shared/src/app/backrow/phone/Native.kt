package app.backrow.phone

import android.content.Context
import android.view.Surface

/**
 * The part both test apps share, written in Rust (`android/engine`): mpv playing the movie, the room,
 * and staying in step with it. The names here are the names there.
 */
object Native {
    /** The activity on screen, for what only it can do. */
    @Volatile
    var stage: Stage? = null

    /** Called from any thread when [snapshot] has something new. */
    @Volatile
    var onChange: (() -> Unit)? = null

    /** Loads mpv and then [library], the app's own. */
    fun load(library: String) {
        System.loadLibrary("mpv")
        System.loadLibrary(library)
    }

    external fun prepare(context: Context, data: String, server: String)

    /** Starts the engine for a screen written in Kotlin. Gives what went wrong, or nothing. */
    external fun start(): String

    /** What to show, as JSON. */
    external fun snapshot(): String

    /** What the person did, as JSON. */
    external fun send(command: String)

    external fun open(address: String, name: String, size: Long)

    external fun surface(surface: Surface?)

    external fun surfaceSize(width: Int, height: Int)

    // Called by the Rust part, from any thread.

    fun changed() {
        onChange?.invoke()
    }

    fun pickMovie() {
        stage?.pickMovie()
    }

    fun playSample() {
        stage?.playSample()
    }

    fun watch() {
        stage?.watch(true)
    }

    fun unwatch() {
        stage?.watch(false)
    }
}
