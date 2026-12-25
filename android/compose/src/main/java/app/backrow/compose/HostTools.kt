package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp

/** Something to read or answer, over everything else. In [Comes] it moves by itself. */
@Composable
fun Sheet(title: String, close: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    BackHandler(onBack = close)
    Box(
        Modifier
            .fillMaxSize()
            .comes(appears(), fadesAway())
            .background(Ink.night.copy(alpha = 0.7f))
            .clickable(remember { MutableInteractionSource() }, indication = null, onClick = close)
            .safeDrawingPadding()
            .padding(16.dp, 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier
                .comes(rises(48.dp), sinks(48.dp))
                .widthIn(max = 480.dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Ink.page)
                .clickable(remember { MutableInteractionSource() }, indication = null) {}
                .verticalScroll(rememberScrollState())
                .padding(24.dp, 20.dp),
            Arrangement.spacedBy(14.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Loud(title, 28, Modifier.weight(1f))
                RoundButton(Icon.CLOSE, "Close", 44.dp, 20.dp, press = close)
            }
            content()
        }
    }
}

@Composable
private fun Tool(name: String, what: String, button: String, press: () -> Unit) = Row(
    horizontalArrangement = Arrangement.spacedBy(16.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Words(name, 16, Ink.text, 700)
        Words(what, 14)
    }
    WideButton(button, Paint.Dark, Modifier, press)
}

/** What only the host does: another movie, back to its start, and the end of the party. */
@Composable
fun HostTools(panels: Panels, pickFile: () -> Unit) {
    val close = { panels.hostTools = false }
    var link by remember { mutableStateOf("") }
    Sheet("Host tools", close) {
        Field(
            "Load another movie, for everyone",
            link,
            "https://…",
            KeyboardOptions(keyboardType = KeyboardType.Uri),
            button = {
                WideButton("Load", Paint.Pink, Modifier) {
                    if (link.isNotBlank()) {
                        Movies.find(link)
                        close()
                    }
                }
            },
        ) { link = it }
        WideButton("Choose a movie on this phone", Paint.Dark) {
            pickFile()
            close()
        }
        Tool("Stop the movie", "It goes back to the start, for everyone.", "Stop") {
            Party.stop()
            close()
        }
        Tool("End the party", "Everyone leaves the room, and nobody can come back.", "End party") {
            close()
            panels.question = PartyQuestion.End
        }
    }
}

@Composable
fun QuestionCard(question: PartyQuestion, room: Room?, close: () -> Unit) {
    class Asked(val title: String, val what: String, val yes: String, val no: String, val act: () -> Unit)
    val asked = when (question) {
        PartyQuestion.Leave -> Asked(
            "Leave the party?",
            if (room?.host == true) {
                "The party stays open for the others. To close it for everyone, end it in Host tools."
            } else {
                "The others stay, and you can come back with the same code."
            },
            "Leave",
            "Stay",
            Movies::leave,
        )
        PartyQuestion.End -> Asked(
            "End the party for everyone?",
            "Nobody can come back to this room. You can start the movie again in a new one.",
            "End party",
            "Cancel",
            Party::end,
        )
        PartyQuestion.JoinOther -> Asked(
            "Leave this party for another?",
            "You opened an invite to a different party. Everyone here stays, and you can come back " +
                "with the same code.",
            "Join it",
            "Stay",
            Party::joinInvited,
        )
        is PartyQuestion.Remove -> Asked(
            "Remove ${question.person.name} from the party?",
            "They leave the room now.",
            "Remove",
            "Cancel",
        ) { Party.remove(question.person.id) }
    }
    Sheet(asked.title, close) {
        Words(asked.what, 15)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            WideButton(asked.yes, Paint.Pink, Modifier.weight(1f)) {
                asked.act()
                close()
            }
            WideButton(asked.no, Paint.Dark, Modifier.weight(1f), close)
        }
    }
}

/** What to say when a party is over for this person: `farewell` in `player_panels.rs`. */
@Composable
fun Goodbye(closed: Closed) {
    val (title, what) = when (closed.reason) {
        "ended" -> "That's a wrap" to "The party is over. Thanks for watching from the back row."
        "kicked" -> "You've left the party" to "The host removed you from this room."
        "full" -> "Every seat is taken" to
            "This room is full. Ask the host to make space, then join again."
        "badInvite" -> "This ticket doesn't work" to
            "The invite isn't valid, or the party has already ended. Ask the host for a fresh one."
        "replaced" -> "You're watching somewhere else" to
            "This room is open in another window, so this one stepped aside."
        "gone" -> "This party has closed" to "The host ended it, or nobody was in it for a week."
        else -> "The party has closed" to "The room closed the connection."
    }
    Sheet(title, Party::forgetClosed) {
        Words(what, 15)
        if (closed.reason == "ended") {
            fun count(n: Int, one: String, many: String) = if (n == 1) "1 $one" else "$n $many"
            closed.movie?.let { Fact("Tonight's screening", it) }
            Fact("In the row", count(closed.people, "person", "people"))
            Fact("Chat", count(closed.messages, "message", "messages"))
        }
        WideButton("Close", Paint.Pink, press = Party::forgetClosed)
    }
}

@Composable
private fun Fact(name: String, value: String) = Row(
    horizontalArrangement = Arrangement.spacedBy(16.dp),
) {
    Words(name, 15, Ink.faint, modifier = Modifier.weight(1f))
    Words(value, 15, Ink.text, modifier = Modifier.weight(1.6f))
}
