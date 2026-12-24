package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/** The subtitles, as `view/subtitles.rs` has them. */
object Subtitles {
    private val area = Area("subtitles") { json ->
        json?.list("tracks") {
            Track(it.getInt("stream"), it.getString("name"), it.getBoolean("on"))
        } ?: emptyList()
    }

    /** The movie's own. */
    val now = area.now

    /** One of the movie's own, or none. */
    fun choose(stream: Int?) = area.send("choose", "stream" to stream)
}

/** Over the player, from the button with the same name. */
@Composable
fun BoxScope.SubtitleMenu(close: () -> Unit) = Column(
    Modifier
        .align(Alignment.BottomEnd)
        .safeDrawingPadding()
        .padding(end = 24.dp, bottom = 70.dp)
        .width(270.dp)
        .clip(RoundedCornerShape(12.dp))
        .background(Ink.page.copy(alpha = 0.93f))
        .padding(8.dp),
) {
    val tracks by Subtitles.now.collectAsState()
    val none = Track(-1, "No subtitles", tracks.none { it.on })
    for (track in listOf(none) + tracks) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(48.dp)
                .clip(Corner)
                .background(if (track.on) Ink.accent else Color.Transparent)
                .clickable(role = Role.RadioButton) {
                    Subtitles.choose(track.id.takeIf { it >= 0 })
                    close()
                }
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Words(track.label, 16, Ink.text, 500) }
    }
}
