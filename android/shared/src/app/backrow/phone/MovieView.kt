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

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) =
        Native.surfaceSize(width, height)

    override fun surfaceDestroyed(holder: SurfaceHolder) = Native.surface(null)
}
