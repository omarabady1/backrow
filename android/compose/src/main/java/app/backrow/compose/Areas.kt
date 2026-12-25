package app.backrow.compose

import app.backrow.phone.Native
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject

/**
 * One part of what the app shows, as the file for it in `android/engine/src/view` has it. [read]
 * gets nothing when there's nothing to show.
 */
class Area<T>(private val name: String, private val read: (JSONObject?) -> T) {
    private val state = MutableStateFlow(read(null))
    val now: StateFlow<T> = state

    init {
        Areas.add(name, this)
    }

    internal fun take(json: String) {
        val shows = read(if (json == "null") null else JSONObject(json))
        Areas.ifLatest(name, json) { state.value = shows }
    }

    /** Tells the Rust part what the person did. */
    fun send(what: String, vararg with: Pair<String, Any?>) = Areas.send(name, what, *with)

    /** Sends back, as it is, a command that came along with what the area shows. */
    fun sendBack(command: String) = Native.send(name, command)
}

object Areas {
    private val latest = HashMap<String, String>()
    private val areas = HashMap<String, Area<*>>()

    fun listen() {
        Native.onChange = ::take
    }

    /**
     * Comes on a thread of the Rust part's, so reading JSON never holds up the screen. An area's
     * `read` belongs to an object like `Subtitles`, and waits until that is set up. It may be
     * adding its next area right then, so nothing is read while this is locked: both would wait
     * for each other forever.
     */
    private fun take(name: String, json: String) {
        val area = synchronized(this) {
            latest[name] = json
            areas[name]
        }
        area?.take(json)
    }

    internal fun add(name: String, area: Area<*>) {
        val json = synchronized(this) {
            areas[name] = area
            latest[name]
        }
        json?.let(area::take)
    }

    /** What was read may be old by now, when both threads read for the same area. */
    internal fun ifLatest(name: String, json: String, then: () -> Unit) = synchronized(this) {
        if (latest[name] === json) then()
    }

    fun send(name: String, what: String, vararg with: Pair<String, Any?>) {
        val command = JSONObject().put("do", what)
        for ((key, value) in with) command.put(key, value ?: JSONObject.NULL)
        Native.send(name, command.toString())
    }
}

fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)

fun JSONObject.int(name: String): Int? = if (isNull(name)) null else getInt(name)

fun <T> JSONArray.map(read: (JSONObject) -> T): List<T> = List(length()) { read(getJSONObject(it)) }

fun <T> JSONObject.list(name: String, read: (JSONObject) -> T): List<T> =
    optJSONArray(name)?.map(read) ?: emptyList()

/** A list on screen can't have two of one key, and an addon may well send something twice. */
fun <T> JSONObject.list(name: String, key: (T) -> Any, read: (JSONObject) -> T): List<T> =
    list(name, read).distinctBy(key)

fun JSONObject.words(name: String): List<String> =
    optJSONArray(name)?.let { all -> List(all.length()) { all.getString(it) } } ?: emptyList()
