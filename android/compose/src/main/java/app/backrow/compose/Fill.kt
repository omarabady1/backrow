package app.backrow.compose

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import kotlin.math.abs

private const val OUT = "M9 4H4v5M15 4h5v5M9 20H4v-5M15 20h5v-5"
private const val IN = "M4 9h5V4M20 9h-5V4M4 15h5v5M20 15h-5v5"

/** A screen that's this little off the movie's shape is as good as filled. */
private const val SAME = 0.02

/** Two fingers have to go this far apart, or together. */
private const val PINCH = 1.15f

/**
 * Whether the movie fills the screen, which cuts off what doesn't fit, or shows as a whole, with
 * black beside it. It's this phone's own, and stays for the next movies.
 */
object Fill {
    private var kept: SharedPreferences? = null
    var on by mutableStateOf(false)
        private set

    fun start(context: Context) {
        kept = context.getSharedPreferences("player", Context.MODE_PRIVATE)
            .also { on = it.getBoolean(KEY, false) }
    }

    fun turn(to: Boolean) {
        on = to
        kept?.edit()?.putBoolean(KEY, to)?.apply()
    }

    private const val KEY = "fills the screen"
}

/** The screen's width by its height. */
@Composable
private fun screen(): Double {
    val size = LocalWindowInfo.current.containerSize
    return if (size.height > 0) size.width.toDouble() / size.height else 0.0
}

/** Whether there's black beside the movie to fill. Held upright there'd be little left of it. */
@Composable
private fun canFill(): Boolean {
    val movie by Movies.now.collectAsState()
    val shape = movie.shape ?: return false
    val screen = screen()
    return movie.loaded && screen > 1 && abs(screen / shape - 1) > SAME
}

/** Has the player do what was picked, on the screen there is. */
@Composable
fun FillFollows(movie: Movie) {
    val screen = screen()
    val fills = Fill.on && screen > 1
    LaunchedEffect(fills, movie.shape, screen) {
        // What's cut off below is where subtitles are.
        val shows = (movie.shape ?: screen) / screen
        Movies.fill(if (fills) ((1 - shows) / 2).coerceAtLeast(0.0) else null)
    }
}

@Composable
fun FillButton(touched: () -> Unit) {
    if (!canFill()) return
    val (label, face) = if (Fill.on) "Show the whole picture" to IN else "Fill the screen" to OUT
    RoundButton(face, label, 48.dp, 22.dp) {
        touched()
        Fill.turn(!Fill.on)
    }
}

/** Two fingers that go apart on the movie fill the screen, and together they show all of it. */
@Composable
fun Modifier.pinchToFill(): Modifier {
    if (!canFill()) return this
    return pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            var zoom = 1f
            do {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                if (event.changes.count { it.pressed } > 1) {
                    zoom *= event.calculateZoom()
                    // It isn't a touch that shows the controls, or puts them away.
                    for (change in event.changes) change.consume()
                    if (zoom > PINCH && !Fill.on) Fill.turn(true)
                    if (zoom < 1 / PINCH && Fill.on) Fill.turn(false)
                }
            } while (event.changes.any { it.pressed })
        }
    }
}
