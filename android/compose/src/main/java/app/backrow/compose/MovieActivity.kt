package app.backrow.compose

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.backrow.phone.Stage

class MovieActivity : ComponentActivity() {
    private val stage = Stage(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        stage.prepare("backrow_phone")
        super.onCreate(savedInstanceState)
        // Light words in the phone's own bars, whatever its theme: the app is always dark.
        val bars = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        val problem = Party.start()
        setContent { BackRow(stage, problem) }
    }

    @Deprecated("Deprecated in Java")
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
