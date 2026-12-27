package app.backrow.compose

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** Just over the seek bar and what's under it. */
private val OVER_CONTROLS = 104.dp

/** What there is to press over the movie, as `view/skips.rs` has it. */
sealed interface Offer {
    /** [fresh] when it has only just come up, so it shows without the controls too. */
    data class Skip(val label: String, val fresh: Boolean) : Offer

    /** The next episode, and how soon it starts. Nothing if it doesn't by itself. */
    data class Next(val title: String, val seconds: Int?) : Offer
}

object Skips {
    private val area = Area("skips") { json ->
        when (json?.getString("what")) {
            "skip" -> Offer.Skip(json.getString("label"), json.getBoolean("fresh"))
            "next" -> Offer.Next(json.getString("title"), json.int("seconds"))
            else -> null
        }
    }
    val now = area.now

    fun skip() = area.send("skip")
    fun playNext() = area.send("playNext")
    fun stay() = area.send("stay")

    /** A menu is open over the movie, or isn't anymore. The next episode waits for that. */
    fun hold(on: Boolean) = area.send("hold", "on" to on)
}

/** In the lower right corner: a way past the opening, recap or credits, and the next episode, which
 *  starts by itself. [covered] when something else has that corner. */
@Composable
fun BoxScope.SkipButtons(controls: Boolean, covered: Boolean, panels: Panels) {
    DisposableEffect(covered) {
        if (covered) Skips.hold(true)
        onDispose { if (covered) Skips.hold(false) }
    }
    val now by Skips.now.collectAsState()
    val offer = now.takeIf { !covered && ((it as? Offer.Skip)?.fresh != false || controls) }
    val up by animateDpAsState(if (controls) OVER_CONTROLS else 12.dp, settles(TRAVELS), "skips")
    Comes(
        offer,
        Modifier
            .align(Alignment.BottomEnd)
            .safeDrawingPadding()
            .padding(24.dp, 12.dp)
            .padding(end = panels.takes(), bottom = up),
        rises(24.dp),
        sinks(24.dp),
    ) {
        when (it) {
            is Offer.Skip -> Pill(it.label, Paint.Pink, press = Skips::skip)
            is Offer.Next -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val label = it.seconds?.let { left -> "Next episode in $left" } ?: "Next episode"
                val which = Modifier.semantics { contentDescription = "$label: ${it.title}" }
                Pill(label, Paint.Pink, which, press = Skips::playNext)
                Pill("Not now", press = Skips::stay)
            }
        }
    }
}
