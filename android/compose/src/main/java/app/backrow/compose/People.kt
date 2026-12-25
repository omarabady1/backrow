package app.backrow.compose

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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** This many seats show at the top. */
private const val MOST_SEATS = 3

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
    verticalAlignment = Alignment.CenterVertically,
) {
    val seats = everyone(room).filter { it.second != null }.take(MOST_SEATS)
    Arrivals(seats, { it.first.id }, widens(), narrows()) { (_, head) ->
        Seat(head, false, 26.dp, Modifier.padding(end = 4.dp))
    }
    Words("${room.here} here", 14, Ink.text, 700, Modifier.padding(start = 6.dp))
}

/** Everyone, with how they're doing. The host can remove people here. */
@Composable
fun PeopleList(room: Room, panels: Panels, modifier: Modifier = Modifier) = Column(modifier) {
    Arrivals(everyone(room), { it.first.id }, opens(), closes()) { (person, head) ->
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 60.dp)
                .alpha(changing(if (person.here) 1f else 0.6f)),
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
}

/** The panel at the side leaves a small phone no room for more than a line. It has a list itself. */
@Composable
private fun isTight(panels: Panels) = isLow() && panels.side != null

/** Who the movie waits for. It goes on by itself, or without them. */
@Composable
fun WaitsFor(waits: Waits, room: Room?, panels: Panels) = Column(
    Modifier
        .widthIn(max = 440.dp)
        .clip(RoundedCornerShape(12.dp))
        .background(Ink.page.copy(alpha = 0.93f))
        .padding(if (isLow()) 16.dp else 24.dp, if (isLow()) 12.dp else 18.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterHorizontally,
) {
    Loud(waits.title, if (isLow()) 22 else 26, most = 2, align = TextAlign.Center)
    Words(waits.why, if (isLow()) 14 else 15, align = TextAlign.Center)
    room?.people?.find { it.id == waits.remove && !isTight(panels) }?.let {
        WideButton("Remove ${it.name}", Paint.Dark, Modifier.padding(top = 4.dp)) {
            panels.question = PartyQuestion.Remove(it)
        }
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
    val gone = room.people.filter { !it.here }
    val how = when (gone.size) {
        0 -> "${room.people.count { it.ready }} of ${room.people.size} ready"
        1 -> "Waiting for ${gone[0].name} to come back"
        else -> "Waiting for ${gone.size} people to come back"
    }
    // Someone who can't come back holds everyone up, so the way out is right here.
    if (gone.isNotEmpty()) {
        Words(how, 14, Ink.text, 600)
        if (room.canRemove && !isTight(panels)) {
            WideButton("Remove ${gone[0].name}", Paint.Dark, Modifier) {
                panels.question = PartyQuestion.Remove(gone[0])
            }
        }
    }
    // Each has the space around it to itself, so that it comes and goes with them.
    if (!isTight(panels)) Row {
        Arrivals(everyone(room), { it.first.id }, widens(), narrows()) { (person, head) ->
            val state = when {
                !person.here -> "cut off"
                person.ready -> "ready"
                else -> "not ready yet"
            }
            Column(
                Modifier
                    .padding(horizontal = 5.dp)
                    .width(60.dp)
                    .clearAndSetSemantics { contentDescription = "${person.name}: $state" },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box {
                    val strength = changing(if (person.ready) 1f else 0.45f)
                    Seat(head, false, 46.dp, Modifier.alpha(strength))
                    Ticked(person.ready, Modifier.align(Alignment.BottomEnd).offset(4.dp, 2.dp)) {
                        Box(
                            Modifier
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
                    changing(if (person.ready) Ink.text else Ink.faint),
                    700,
                    oneLine = true,
                )
            }
        }
    }
    if (gone.isEmpty()) Words(how, 14, Ink.text, 600)
}
