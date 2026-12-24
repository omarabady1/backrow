package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** The room, as `view/party.rs` has it. */
data class PartyNow(
    /** Asking the room server for a room or a code. */
    val entering: Boolean = false,
    val room: Room? = null,
)

data class Room(
    val code: String?,
    val online: Boolean,
    val host: Boolean,
    val people: List<Person>,
    /** Stopped, and goes on once everyone has pressed play. */
    val asksEveryone: Boolean,
    val waiting: Boolean,
    val driftMs: Int?,
)

data class Person(
    val name: String,
    val me: Boolean,
    val host: Boolean,
    /** Pressed play since the movie stopped. */
    val ready: Boolean,
    /** Why the room waits for them, if it does. */
    val trouble: String?,
)

object Party {
    private val area = Area("party") { json ->
        PartyNow(
            entering = json?.getBoolean("entering") == true,
            room = json?.optJSONObject("room")?.let(::readRoom),
        )
    }
    val now = area.now

    fun start(name: String) = area.send("start", "name" to name)
    fun join(name: String, invite: String) = area.send("join", "name" to name, "invite" to invite)

    private fun readRoom(room: JSONObject) = Room(
        code = room.text("code"),
        online = room.getBoolean("online"),
        host = room.getBoolean("host"),
        people = room.list("people") {
            Person(
                name = it.getString("name"),
                me = it.getBoolean("me"),
                host = it.getBoolean("host"),
                ready = it.getBoolean("ready"),
                trouble = it.text("trouble"),
            )
        },
        asksEveryone = room.getBoolean("asks_everyone"),
        waiting = room.getBoolean("waiting"),
        driftMs = room.int("drift_ms"),
    )
}

/** Going into a friend's party. */
@Composable
fun JoinParty(close: () -> Unit) = Column(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .safeDrawingPadding()
        .verticalScroll(rememberScrollState())
        .padding(Side, 16.dp)
        .widthIn(max = 480.dp),
    Arrangement.spacedBy(12.dp),
) {
    val movie by Movies.now.collectAsState()
    val party by Party.now.collectAsState()
    var name by rememberSaveable { mutableStateOf(Settings.now.value.name) }
    var invite by rememberSaveable { mutableStateOf("") }
    val join = { Party.join(name, invite) }
    Loud("Join a party", 40)
    NoticeLine(movie)
    Block {
        Field("Your name", name, "What friends call you") { name = it }
        Field(
            "Your friend's 8-digit code",
            invite,
            "0000 0000",
            KeyboardOptions(keyboardType = KeyboardType.Number),
            join,
        ) { invite = it }
        WideButton(if (party.entering) "One moment…" else "Join them", Paint.Pink, press = join)
        WideButton("Not now", Paint.Dark, press = close)
    }
}
