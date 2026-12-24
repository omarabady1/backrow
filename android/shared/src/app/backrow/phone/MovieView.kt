package app.backrow.phone

import android.content.Context
import android.view.SurfaceHolder
import android.view.SurfaceView

/** Where mpv draws the movie and its subtitles. It lies under everything else. */
class MovieView(context: Context) : SurfaceView(context), SurfaceHolder.Callback {
    init {
        holder.addCallback(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Native.surface(holder.surface)

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        Native.surfaceSize(width, height)
        // A movie that's stopped is drawn once then, on a surface that may still have the old
        // size: the same size again draws it anew.
        for (after in REDRAWS_MS) postDelayed({ Native.surfaceSize(width, height) }, after)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) = Native.surface(null)

    private companion object {
        val REDRAWS_MS = longArrayOf(100, 600)
    }
}
