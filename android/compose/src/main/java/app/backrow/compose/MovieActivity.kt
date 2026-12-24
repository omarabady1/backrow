package app.backrow.compose

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.backrow.phone.Stage
import app.backrow.phone.Updates

class MovieActivity : ComponentActivity() {
    private val stage = Stage(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        stage.prepare()
        super.onCreate(savedInstanceState)
        // Light words in the phone's own bars, whatever its theme: the app is always dark.
        val bars = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        Areas.listen()
        val problem = stage.start()
        Updates.start(this)
        setContent { BackRow(stage, problem) }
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
        stage.shown(true)
    }

    override fun onResume() {
        super.onResume()
        stage.folder.shown()
        Updates.shown()
    }

    override fun onStop() {
        stage.shown(false)
        super.onStop()
    }
}
