package app.backrow.compose

import android.content.ClipData
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val COPIED_SHOWS_MS = 1600L

/**
 * The two ways to get friends in, each copied with a press: the code they type, and the link they
 * open. The code's place is there while the room server is still asked for it. Not [spelled] where
 * it's written already.
 */
@Composable
fun Invite(room: Room, spelled: Boolean = true) = Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    if (!room.hasNoCode) {
        val label = if (spelled) "Code ${room.code ?: "•••• ••••"}" else "Copy code"
        CopyButton(label, "Copy the code", room.code, Paint.Pink)
    }
    val paint = if (room.hasNoCode) Paint.Pink else Paint.Dark
    CopyButton("Copy link", "Copy the invite link", room.link, paint)
}

@Composable
private fun CopyButton(label: String, does: String, text: String?, paint: Paint) {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copied) {
        delay(COPIED_SHOWS_MS)
        copied = false
    }
    Box(
        Modifier
            .height(48.dp)
            .clip(Corner)
            .background(paint.fill)
            .clickable(text != null, does, Role.Button) {
                scope.launch {
                    clipboard.setClipEntry(ClipData.newPlainText("BackRow", text).toClipEntry())
                    copied = true
                }
            }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        // Keeps its width, so that nothing moves.
        val done = changing(if (copied) 1f else 0f)
        val shown = Modifier.alpha(1f - done)
        Words(label, 14, paint.words, 700, shown, oneLine = true, clock = true)
        if (done > 0f) Words("Copied", 14, paint.words, 700, Modifier.alpha(done), oneLine = true)
    }
}
