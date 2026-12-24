package app.backrow.compose

import app.backrow.phone.Native
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject

data class Track(val id: Int, val label: String, val on: Boolean)

data class Person(
    val name: String,
    val me: Boolean,
    val host: Boolean,
    /** Pressed play since the movie stopped. */
    val ready: Boolean,
    /** Why the room waits for them, if it does. */
    val trouble: String?,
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

/** Everything the screen shows, as `Snapshot` in `engine.rs` has it. */
data class Snapshot(
    val title: String? = null,
    val loaded: Boolean = false,
    val loading: Boolean = false,
    val playing: Boolean = false,
    val buffering: Boolean = false,
    val time: Double = 0.0,
    val duration: Double = 0.0,
    val subtitles: List<Track> = emptyList(),
    val how: String = "",
    val notice: String? = null,
    val entering: Boolean = false,
    val needsFile: String? = null,
    val room: Room? = null,
) {
    val hasMovie get() = loaded || loading
}

/** The Rust part, as the screens see it. */
object Party {
    private val state = MutableStateFlow(Snapshot())
    val snapshot: StateFlow<Snapshot> = state

    /** What went wrong, or nothing. */
    fun start(): String {
        Native.onChange = { state.value = read(Native.snapshot()) }
        return Native.start()
    }

    fun start(name: String) = send("start", "name" to name)
    fun join(name: String, invite: String) = send("join", "name" to name, "invite" to invite)
    fun leave() = send("leave")
    fun link(address: String) = send("link", "address" to address)
    fun togglePlay() = send("togglePlay")
    fun seek(to: Double) = send("seek", "to" to to)
    fun jump(by: Double) = send("jump", "by" to by)
    fun subtitle(id: Int?) = send("subtitle", "id" to (id ?: JSONObject.NULL))
    fun forgetNotice() = send("forgetNotice")

    private fun send(what: String, vararg with: Pair<String, Any>) {
        val command = JSONObject().put("do", what)
        for ((name, value) in with) command.put(name, value)
        Native.send(command.toString())
    }

    private fun read(json: String): Snapshot = JSONObject(json).run {
        Snapshot(
            title = text("title"),
            loaded = getBoolean("loaded"),
            loading = getBoolean("loading"),
            playing = getBoolean("playing"),
            buffering = getBoolean("buffering"),
            time = getDouble("time"),
            duration = getDouble("duration"),
            subtitles = getJSONArray("subtitles").map {
                Track(it.getInt("id"), it.getString("label"), it.getBoolean("on"))
            },
            how = getString("how"),
            notice = text("notice"),
            entering = getBoolean("entering"),
            needsFile = text("needs_file"),
            room = optJSONObject("room")?.let(::readRoom),
        )
    }

    private fun readRoom(room: JSONObject) = Room(
        code = room.text("code"),
        online = room.getBoolean("online"),
        host = room.getBoolean("host"),
        people = room.getJSONArray("people").map {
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
        driftMs = if (room.isNull("drift_ms")) null else room.getInt("drift_ms"),
    )

    private fun JSONObject.text(name: String) = if (isNull(name)) null else getString(name)

    private fun <T> JSONArray.map(read: (JSONObject) -> T) =
        List(length()) { read(getJSONObject(it)) }
}
