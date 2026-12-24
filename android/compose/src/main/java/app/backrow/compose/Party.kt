package app.backrow.compose

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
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

/** A chat message. */
data class Said(
    val id: Long,
    /** The id of who wrote it, who may be gone since. */
    val who: String,
    val name: String,
    val text: String,
    /** The movie's time when it was sent. */
    val at: Double,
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

data class PartyState(
    /** Asking the room server for a room, or which one a code is for. */
    val entering: Boolean = false,
    val room: Room? = null,
    val closed: Closed? = null,
)

/** The room, as `view/party.rs` has it. */
object Party {
    private val partyFlow = MutableStateFlow(PartyState())
    private val chatFlow = MutableStateFlow(emptyList<Said>())
    val state: StateFlow<PartyState> = partyFlow
    val chat: StateFlow<List<Said>> = chatFlow

    fun start(name: String) = send("start", "name" to name)
    fun join(name: String, invite: String) = send("join", "name" to name, "invite" to invite)
    fun leave() = send("leave")
    fun notReady() = send("notReady")
    fun chat(text: String) = send("chat", "text" to text)
    fun stop() = send("stop")
    fun remove(id: String) = send("remove", "id" to id)
    fun end() = send("end")
    fun forgetClosed() = send("forgetClosed")

    /** Takes in what the Rust part says of the room. */
    fun read(json: String) {
        partyFlow.value = JSONObject(json).run {
            PartyState(
                entering = getBoolean("entering"),
                room = optJSONObject("room")?.let(::readRoom),
                closed = optJSONObject("closed")?.run {
                    Closed(getString("reason"), text("movie"), getInt("people"), getInt("messages"))
                },
            )
        }
    }

    fun readChat(json: String) {
        chatFlow.value = JSONArray(json).map {
            Said(
                id = it.getLong("id"),
                who = it.getString("who"),
                name = it.getString("name"),
                text = it.getString("text"),
                at = it.getDouble("at"),
            )
        }
    }

    private fun readRoom(room: JSONObject) = Room(
        id = room.getString("id"),
        code = room.text("code"),
        online = room.getBoolean("online"),
        host = room.getBoolean("host"),
        people = room.getJSONArray("people").map {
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
        driftMs = if (room.isNull("drift_ms")) null else room.getInt("drift_ms"),
    )
}
