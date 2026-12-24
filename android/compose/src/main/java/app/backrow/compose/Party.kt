package app.backrow.compose

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import org.json.JSONObject

data class Person(
    val id: String,
    val name: String,
    val me: Boolean,
    val host: Boolean,
    /** Connected. The room keeps the seat of someone who was cut off for a while. */
    val here: Boolean,
    /** Pressed play since the movie stopped. */
    val ready: Boolean,
    /** How they're doing, in a word or two. */
    val state: String,
    /** The room waits for them. */
    val holdsUp: Boolean,
    /** How their download is doing, or whose copy they watch. */
    val detail: String?,
)

/** What was last done to the movie, and by whom. */
data class Deed(
    val number: Long,
    val line: String,
    /** It's still so, as with a pause. Others are only news for a moment. */
    val lasts: Boolean,
)

/** How a party ended for this person. */
data class Closed(val reason: String, val movie: String?, val people: Int, val messages: Int)

data class Room(
    val id: String,
    /** The digits friends type, once the room server gave them. */
    val code: String?,
    val online: Boolean,
    val host: Boolean,
    val people: List<Person>,
    /** Stopped, and goes on once everyone has pressed play. */
    val asksEveryone: Boolean,
    val waiting: Boolean,
    val canRemove: Boolean,
    val deed: Deed?,
    val driftMs: Int?,
) {
    val me get() = people.find { it.me }
    val here get() = people.count { it.here }
    val hasCompany get() = people.size > 1
}

/** The room, as `view/party.rs` has it. */
data class PartyNow(
    /** The person's name for friends, as they last gave it. */
    val name: String = "",
    /** Asking the room server for a room, or which one a code is for. */
    val entering: Boolean = false,
    val room: Room? = null,
    val closed: Closed? = null,
)

object Party {
    private val area = Area("party") { json ->
        PartyNow(
            name = json?.getString("name").orEmpty(),
            entering = json?.getBoolean("entering") == true,
            room = json?.optJSONObject("room")?.let(::readRoom),
            closed = json?.optJSONObject("closed")?.run {
                Closed(getString("reason"), text("movie"), getInt("people"), getInt("messages"))
            },
        )
    }
    val now = area.now

    fun start(name: String) = area.send("start", "name" to name)
    fun join(name: String, invite: String) = area.send("join", "name" to name, "invite" to invite)
    fun notReady() = area.send("notReady")

    /** Back to the start, for everyone. */
    fun stop() = area.send("stop")
    fun remove(id: String) = area.send("remove", "id" to id)
    fun end() = area.send("end")
    fun forgetClosed() = area.send("forgetClosed")

    private fun readRoom(room: JSONObject) = Room(
        id = room.getString("id"),
        code = room.text("code"),
        online = room.getBoolean("online"),
        host = room.getBoolean("host"),
        people = room.list("people") {
            Person(
                id = it.getString("id"),
                name = it.getString("name"),
                me = it.getBoolean("me"),
                host = it.getBoolean("host"),
                here = it.getBoolean("here"),
                ready = it.getBoolean("ready"),
                state = it.getString("state"),
                holdsUp = it.getBoolean("holds_up"),
                detail = it.text("detail"),
            )
        },
        asksEveryone = room.getBoolean("asks_everyone"),
        waiting = room.getBoolean("waiting"),
        canRemove = room.getBoolean("can_remove"),
        deed = room.optJSONObject("deed")?.run {
            Deed(getLong("number"), getString("line"), getBoolean("lasts"))
        },
        driftMs = room.int("drift_ms"),
    )
}

/** Where a friend's code is typed. It closes once the party is there. */
@Composable
fun JoinParty(close: () -> Unit) {
    val party by Party.now.collectAsState()
    val movie by Movies.now.collectAsState()
    var name by rememberSaveable { mutableStateOf(party.name) }
    var code by rememberSaveable { mutableStateOf("") }
    val join = { if (code.isNotBlank() && !party.entering) Party.join(name, code) }
    LaunchedEffect(party.room?.id) { if (party.room != null) close() }
    Sheet("Join a party", close) {
        NoticeLine(movie)
        Field("Your name", name, "What friends call you") { name = it }
        Field(
            "Your friend's 8-digit code",
            code,
            "0000 0000",
            KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go),
            join,
        ) { code = it }
        WideButton(if (party.entering) "One moment…" else "Join them", Paint.Pink, press = join)
    }
}
