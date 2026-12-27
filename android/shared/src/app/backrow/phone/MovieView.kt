package app.backrow.phone

import android.app.Activity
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
        tellSize(width, height)
        drawAgain()
    }

    private fun tellSize(width: Int, height: Int) {
        val floats = (context as? Activity)?.isInPictureInPictureMode == true
        Native.surfaceSize(width, height, floats)
    }

    /**
     * A movie that's stopped is drawn once after the phone turned and once when it's opened, and the
     * surface may still have its old size then. The same size again draws it anew.
     */
    fun drawAgain() {
        for (after in REDRAWS_MS) {
            postDelayed({
                val size = holder.surfaceFrame
                if (holder.surface?.isValid == true) tellSize(size.width(), size.height())
            }, after)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) = Native.surface(null)

    private companion object {
        val REDRAWS_MS = longArrayOf(100, 600, 1500)
    }
}
