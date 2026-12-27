package app.backrow.compose

/** The movie that's open, as `view/movie.rs` has it. */
data class Movie(
    val title: String? = null,
    val loaded: Boolean = false,
    val loading: Boolean = false,
    val failed: Boolean = false,
    val playing: Boolean = false,
    val buffering: Boolean = false,
    /** Its torrent waits for people who share it. This is what to say meanwhile. */
    val finding: String? = null,
    /** The room plays this one, and this phone needs a copy of its own. */
    val needsFile: String? = null,
    val notice: String? = null,
    val how: String = "",
    val hasEpisodes: Boolean = false,
    val hasBefore: Boolean = false,
    val hasAfter: Boolean = false,
    val hasSources: Boolean = false,
    /** The picture's width by its height, once it's known. */
    val shape: Double? = null,
    val torrent: PastedTorrent? = null,
    val tryingLink: Boolean = false,
) {
    /** The player is on screen, not browsing or the waiting room. */
    val isOpen get() = loaded || loading || finding != null
}

/** A torrent whose link was pasted. Its videos are nothing until someone has sent the list. */
data class PastedTorrent(val name: String, val videos: List<Video>?)

data class Video(val index: Int, val name: String, val size: String)

data class Clock(val time: Double = 0.0, val duration: Double = 0.0)

data class Download(
    val part: Float,
    val done: Boolean,
    val line: String,
    val paused: Boolean,
    /** How much it would take of the phone's mobile data, while nobody has said that's fine. */
    val waitsForWifi: String?,
    val limits: List<Limit>,
)

/** A download speed to pick. */
data class Limit(val kilobytes: Int, val name: String, val on: Boolean)

/** What the person does with the movie, and what there's to see of it. */
object Movies {
    private val area = Area("movie") { json ->
        if (json == null) return@Area Movie()
        Movie(
            title = json.text("title"),
            loaded = json.getBoolean("loaded"),
            loading = json.getBoolean("loading"),
            failed = json.getBoolean("failed"),
            playing = json.getBoolean("playing"),
            buffering = json.getBoolean("buffering"),
            finding = json.text("finding"),
            needsFile = json.text("needs_file"),
            notice = json.text("notice"),
            how = json.getString("how"),
            hasEpisodes = json.getBoolean("has_episodes"),
            hasBefore = json.getBoolean("has_before"),
            hasAfter = json.getBoolean("has_after"),
            hasSources = json.getBoolean("has_sources"),
            shape = if (json.isNull("shape")) null else json.getDouble("shape"),
            torrent = json.optJSONObject("torrent")?.let { torrent ->
                PastedTorrent(
                    torrent.getString("name"),
                    torrent.optJSONArray("videos")?.map {
                        Video(it.getInt("index"), it.getString("name"), it.getString("size"))
                    },
                )
            },
            tryingLink = json.getBoolean("trying_link"),
        )
    }
    val now = area.now

    /** Apart, since it changes all the time. */
    val clock = Area("clock") { json ->
        json?.let { Clock(it.getDouble("time"), it.getDouble("duration")) } ?: Clock()
    }.now

    /** Nothing, unless a torrent is open. */
    val download = Area("download") { json ->
        json?.let {
            Download(
                part = it.getDouble("part").toFloat(),
                done = it.getBoolean("done"),
                line = it.getString("line"),
                paused = it.getBoolean("paused"),
                waitsForWifi = it.text("waits_for_wifi"),
                limits = it.limits(),
            )
        }
    }.now

    /** A file on this phone. [forTitle] is for the title whose page is open. */
    fun open(address: String, forTitle: Boolean = false) =
        area.send("open", "address" to address, "forTitle" to forTitle)

    /** A magnet link, or a link to a video. */
    fun find(address: String) = area.send("find", "address" to address)
    fun playTorrent(index: Int) = area.send("playTorrent", "index" to index)
    fun forgetTorrent() = area.send("forgetTorrent")
    fun togglePlay() = area.send("togglePlay")
    fun play(on: Boolean) = area.send(if (on) "play" else "pause")
    fun seek(to: Double) = area.send("seek", "to" to to)
    fun jump(by: Double) = area.send("jump", "by" to by)
    fun leave() = area.send("leave")
    fun before() = area.send("before")
    fun after() = area.send("after")
    fun changeSource() = area.send("changeSource")
    fun episodes() = area.send("episodes")
    fun pauseDownload(paused: Boolean) = area.send("pauseDownload", "paused" to paused)
    fun allowDownload() = area.send("allowDownload")
    fun forgetNotice() = area.send("forgetNotice")

    /** Fills the screen with this part of the picture cut off below, or shows all of it. */
    fun fill(below: Double?) = area.send("fill", "below" to below)
}

fun org.json.JSONObject.limits() = list("limits") {
    Limit(it.getInt("kilobytes"), it.getString("name"), it.getBoolean("on"))
}
