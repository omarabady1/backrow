package app.backrow.compose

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
