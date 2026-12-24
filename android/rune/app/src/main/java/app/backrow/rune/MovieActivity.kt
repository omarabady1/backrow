package app.backrow.rune

import android.content.Intent
import android.os.Bundle
import android.view.ViewGroup
import android.widget.FrameLayout
import app.backrow.phone.MovieView
import app.backrow.phone.Stage
import dev.rune.RuneActivity

/** The whole app is in Rust (`android/rune`). This puts the movie under what Rune draws. */
class MovieActivity : RuneActivity() {
    private val stage = Stage(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        stage.prepare("backrow_rune")
        super.onCreate(savedInstanceState)
        (runeView.parent as? ViewGroup)?.removeView(runeView)
        // Both are surfaces beneath the window; this one is the upper.
        runeView.setZOrderMediaOverlay(true)
        val layers = FrameLayout(this)
        layers.addView(MovieView(this))
        layers.addView(runeView)
        setContentView(layers)
        runeView.requestFocus()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!stage.onResult(requestCode, resultCode, data)) {
            @Suppress("DEPRECATION")
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    override fun onStop() {
        stage.hidden()
        super.onStop()
    }
}
