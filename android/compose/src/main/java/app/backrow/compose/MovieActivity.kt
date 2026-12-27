package app.backrow.compose

import android.app.PictureInPictureUiState
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.annotation.RequiresApi
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.backrow.phone.Stage
import app.backrow.phone.Updates
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

class MovieActivity : ComponentActivity() {
    private val stage = Stage(this)
    private val floating = Floating(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        stage.prepare()
        super.onCreate(savedInstanceState)
        // Light words in the phone's own bars, whatever its theme: the app is always dark.
        val bars = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        Areas.listen()
        val problem = stage.start()
        stage.onPicking = { floating.isPicking = it }
        Fill.start(this)
        Updates.start(this)
        setContent { BackRow(stage, floating, problem) }
        lifecycleScope.launch {
            // Each time the app is back on screen too, because Android may have ended it meanwhile.
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                Downloads.now.map { it.goesOn }.distinctUntilChanged().collect { goesOn ->
                    if (goesOn) DownloadService.start(this@MovieActivity)
                }
            }
        }
        // Made again, or opened from the list of apps, it still has the link of the last time.
        val again = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (savedInstanceState == null && !again) openedBy(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openedBy(intent)
    }

    /** The website opens the app with `backrow://r/CODE#t=TOKEN`. */
    private fun openedBy(intent: Intent) {
        when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString?.let(Party::invited)
            DownloadService.SHOW -> Downloads.open()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!stage.onResult(requestCode, resultCode, data)) {
            @Suppress("DEPRECATION")
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    override fun onStart() {
        super.onStart()
        DownloadService.isShown = true
        stage.shown(true)
    }

    override fun onResume() {
        super.onResume()
        stage.folder.shown()
        Updates.shown()
        floating.changed(isInPictureInPictureMode)
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        floating.leaving()
    }

    @RequiresApi(31)
    override fun onPictureInPictureUiStateChanged(state: PictureInPictureUiState) {
        super.onPictureInPictureUiStateChanged(state)
        // Before the window begins to get small, so that the controls aren't in it.
        if (Build.VERSION.SDK_INT >= 35 && state.isTransitioningToPip) floating.changed(true)
    }

    override fun onPictureInPictureModeChanged(isIn: Boolean, config: Configuration) {
        super.onPictureInPictureModeChanged(isIn, config)
        floating.changed(isIn)
    }

    override fun onStop() {
        DownloadService.isShown = false
        stage.shown(false)
        super.onStop()
    }

    override fun onDestroy() {
        stage.end()
        super.onDestroy()
    }
}
