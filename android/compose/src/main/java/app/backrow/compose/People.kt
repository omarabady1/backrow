package app.backrow.compose

import android.content.ClipData
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** This many seats show at the top. */
private const val MOST_SEATS = 3
private const val COPIED_SHOWS_MS = 1600L

/** Everyone in the room, each with the head they have here. An empty seat is of who's cut off. */
@Composable
private fun everyone(room: Room): List<Pair<Person, Int?>> = remember(room.people) {
    room.people.zip(heads(room.people.map { it.id })) { person, head ->
        person to head.takeIf { person.here }
    }
}

/** The seats of who's here. Pressing them opens the list. */
@Composable
fun Faces(room: Room, press: () -> Unit) = Row(
    Modifier
        .height(48.dp)
        .clip(Corner)
        .background(Ink.raised)
        .clickable(role = Role.Button, onClick = press)
        .padding(start = 10.dp, end = 14.dp),
    Arrangement.spacedBy(4.dp),
    Alignment.CenterVertically,
) {
    for ((_, head) in everyone(room).filter { it.second != null }.take(MOST_SEATS)) {
        Seat(head, false, 26.dp)
    }
    Words("${room.here} here", 14, Ink.text, 700, Modifier.padding(start = 6.dp))
}

/** The code friends type. Pressing it copies it. */
@Composable
fun CodeButton(code: String?) {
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
            .background(Ink.pink)
            .clickable(code != null, "Copy the code", Role.Button) {
                scope.launch {
                    clipboard.setClipEntry(ClipData.newPlainText("Code", code).toClipEntry())
                    copied = true
                }
            }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        // Keeps its width, so that nothing moves.
        val words = "Code ${code ?: "•••• ••••"}"
        Words(words, 14, Ink.page, 700, Modifier.alpha(if (copied) 0f else 1f), clock = true)
        if (copied) Words("Copied", 14, Ink.page, 700)
    }
}

/** Everyone, with how they're doing. The host can remove people here. */
@Composable
fun PeopleList(room: Room, panels: Panels, modifier: Modifier = Modifier) = Column(
    modifier.verticalScroll(rememberScrollState()),
) {
    for ((person, head) in everyone(room)) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 60.dp)
                .alpha(if (person.here) 1f else 0.6f),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Seat(head, person.holdsUp, 48.dp)
            Column(Modifier.weight(1f)) {
                Words(if (person.me) "You" else person.name, 15, Ink.text, 700, oneLine = true)
                val about = listOfNotNull(person.state, "Host".takeIf { person.host })
                Words(
                    about.joinToString(" · "),
                    13,
                    if (person.holdsUp) Ink.warning else Ink.muted,
                )
                person.detail?.let { Words(it, 12, Ink.faint) }
            }
            if (room.canRemove && !person.me) {
                RoundButton(Icon.CLOSE, "Remove ${person.name}", 48.dp, 16.dp, color = Ink.faint) {
                    panels.question = PartyQuestion.Remove(person)
                }
            }
        }
    }
    if (room.people.size == 1) {
        Words(
            "Just you so far. Send friends the code to fill the row.",
            14,
            modifier = Modifier.padding(vertical = 8.dp),
        )
        CodeButton(room.code)
    }
}

/** While the movie is stopped: who has pressed play, and who the others still wait for. */
@Composable
fun WhoIsReady(room: Room, panels: Panels) = Row(
    Modifier
        .clip(Corner)
        .background(Ink.page.copy(alpha = 0.93f))
        .horizontalScroll(rememberScrollState())
        .padding(14.dp, 8.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    for ((person, head) in everyone(room)) {
        val state = when {
            !person.here -> "cut off"
            person.ready -> "ready"
            else -> "not ready yet"
        }
        Column(
            Modifier
                .width(60.dp)
                .clearAndSetSemantics { contentDescription = "${person.name}: $state" },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box {
                Seat(head, false, 46.dp, Modifier.alpha(if (person.ready) 1f else 0.45f))
                if (person.ready) {
                    Box(
                        Modifier
                            .align(Alignment.BottomEnd)
                            .offset(4.dp, 2.dp)
                            .size(20.dp)
                            .clip(CircleShape)
                            .background(Ink.pink),
                        contentAlignment = Alignment.Center,
                    ) { Drawing(Icon.CHECK, 13.dp, Ink.page) }
                }
            }
            Words(
                if (person.me) "You" else person.name,
                12,
                if (person.ready) Ink.text else Ink.faint,
                700,
                oneLine = true,
            )
        }
    }
    val gone = room.people.filter { !it.here }
    val how = when (gone.size) {
        0 -> "${room.people.count { it.ready }} of ${room.people.size} ready"
        1 -> "Waiting for ${gone[0].name} to come back"
        else -> "Waiting for ${gone.size} people to come back"
    }
    Words(how, 14, Ink.text, 600)
    // Someone who can't come back holds everyone up, so the way out is right here.
    if (gone.isNotEmpty() && room.canRemove) {
        WideButton("Remove ${gone[0].name}", Paint.Dark, Modifier) {
            panels.question = PartyQuestion.Remove(gone[0])
        }
    }
}
