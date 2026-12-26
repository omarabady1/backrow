package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What's downloaded, or on its way, as `view/downloads.rs` has it. */
data class DownloadsPage(
    /** What the person asked to download, the last one first. */
    val asked: List<Asked> = emptyList(),
    /** What parties downloaded. */
    val parties: List<Kept> = emptyList(),
    /** How much room they take together. */
    val total: String = "",
) {
    /** Something still has to arrive, now or once there's Wi-Fi. */
    val goesOn get() = asked.any { it.goesOn }
}

/** A movie or episode the person asked to download. */
data class Asked(
    /** The title's or episode's kind and id: "movie/tt0056923". */
    val key: String,
    val name: String,
    val poster: String?,
    /** How much of it is here, 0 to 1. */
    val part: Float,
    /** "43% · 1.8 GB of 4.1 GB", or "4.1 GB" once it's whole. */
    val amount: String,
    /** "27.2 Mbps, 12 min left" */
    val line: String,
    /** All of it is here. */
    val done: Boolean,
    /** Something arrives. */
    val moves: Boolean,
    /** It only goes on when the person says so: it's paused, or it stopped. */
    val rests: Boolean,
    /** What went wrong is in [line]. */
    val failed: Boolean,
    val canPlay: Boolean,
    /** It would use mobile data, and nobody has said that's fine. */
    val waitsForWifi: Boolean,
    /** It's about to play. */
    val opening: Boolean,
) {
    val goesOn get() = !done && !rests
}

/** Something to delete or cancel, once the person is sure. */
data class Deletion(val name: String, val done: Boolean, val act: () -> Unit)

object Downloads {
    private val area = Area("downloads") { json ->
        if (json == null) return@Area DownloadsPage()
        DownloadsPage(
            asked = json.list("asked", Asked::key) {
                Asked(
                    key = it.getString("key"),
                    name = it.getString("name"),
                    poster = it.text("poster"),
                    part = it.getDouble("part").toFloat(),
                    amount = it.getString("amount"),
                    line = it.getString("line"),
                    done = it.getBoolean("done"),
                    moves = it.getBoolean("moves"),
                    rests = it.getBoolean("rests"),
                    failed = it.getBoolean("failed"),
                    canPlay = it.getBoolean("can_play"),
                    waitsForWifi = it.getBoolean("waits_for_wifi"),
                    opening = it.getBoolean("opening"),
                )
            },
            parties = json.list("parties", Kept::id) { it.kept() },
            total = json.getString("total"),
        )
    }
    val now = area.now

    private val open = MutableStateFlow(false)

    /** Whether the page is open. */
    val isOpen = open.asStateFlow()
    private val asks = MutableStateFlow<Deletion?>(null)
    val deleting = asks.asStateFlow()

    fun open() {
        open.value = true
    }

    fun close() {
        open.value = false
    }

    fun play(key: String) = area.send("play", "key" to key)
    fun pause(key: String, paused: Boolean) = area.send("pause", "key" to key, "paused" to paused)
    fun pauseAll() = area.send("pauseAll")

    /** Looks for another source to download it from. */
    fun another(key: String) = area.send("another", "key" to key)
    fun useMobileData() = area.send("useMobileData")

    /** Cancels it, or takes it off the phone. It asks first when there's something to lose. */
    fun delete(one: Asked) {
        val act = { area.send("delete", "key" to one.key) }
        if (one.part > 0f || one.done) asks.value = Deletion(one.name, one.done, act) else act()
    }

    fun delete(movie: Kept) {
        asks.value = Deletion(movie.name, true) { Settings.delete(movie.id) }
    }

    fun answer(yes: Boolean) {
        val asked = asks.value
        asks.value = null
        if (yes) asked?.act?.invoke()
    }
}

/** The way to the page, with a dot while something arrives. */
@Composable
fun DownloadsButton() = Box {
    val page by Downloads.now.collectAsState()
    val moves = page.asked.any { it.moves }
    val label = if (moves) "Downloads, one is on its way" else "Downloads"
    RoundButton(Icon.DOWNLOAD, label, 48.dp, 24.dp, press = Downloads::open)
    Ticked(moves, Modifier.align(Alignment.TopEnd).padding(9.dp)) {
        Box(
            Modifier
                .size(9.dp)
                .clip(CircleShape)
                .background(Ink.accent),
        )
    }
}

@Composable
fun DownloadsScreen() = FullPage("Downloads", Downloads::close) {
    BackHandler(onBack = Downloads::close)
    val page by Downloads.now.collectAsState()
    val settings by Settings.now.collectAsState()
    val movie by Movies.now.collectAsState()
    NoticeLine(movie)
    settings.problem?.let { Words(it, 15, Ink.warning, 500) }
    if (page.asked.isEmpty() && page.parties.isEmpty()) {
        Block { Words("Nothing downloaded yet. Press Download on a movie's page to have it here.", 15) }
        return@FullPage
    }
    Words("${page.total} on this phone", 15)
    if (page.asked.any { it.waitsForWifi }) WaitsForWifi()
    for (one in page.asked) key(one.key) { AskedBlock(one) }
    if (page.parties.isNotEmpty()) {
        Loud("From your parties", 30, Modifier.padding(top = 14.dp))
        for (movie in page.parties) key(movie.id) { PartyBlock(movie) }
    }
}

@Composable
private fun WaitsForWifi() = Block {
    Words("You're not on Wi-Fi, so downloads wait.", 15, Ink.text, 600)
    Pill("Use mobile data", Paint.Pink, press = Downloads::useMobileData)
}

/** How far a download is. It's darker while nothing arrives. */
@Composable
private fun Progress(one: Asked, tall: Dp, modifier: Modifier = Modifier) {
    val part by animateFloatAsState(one.part, settles(TRAVELS), label = "part")
    val round = Modifier.clip(CircleShape)
    Box(
        modifier
            .fillMaxWidth()
            .height(tall)
            .then(round)
            .background(Ink.raised)
            .semantics { progressBarRangeInfo = ProgressBarRangeInfo(one.part, 0f..1f) },
    ) {
        Box(
            Modifier
                .fillMaxWidth(part.coerceIn(0f, 1f))
                .fillMaxHeight()
                .then(round)
                .background(changing(if (one.moves) Ink.accent else Ink.accent.copy(alpha = 0.5f))),
        )
    }
}

/** What it's doing. What went wrong stands out. */
@Composable
private fun Doing(one: Asked, modifier: Modifier = Modifier) =
    Words(one.line, 13, if (one.failed) Ink.warning else Ink.muted, 500, modifier)

@Composable
private fun DownloadedMark(more: String = "") = Row(
    horizontalArrangement = Arrangement.spacedBy(6.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Drawing(Icon.CHECK, 18.dp, Ink.pink)
    Words("Downloaded", 14, Ink.pink, 700)
    if (more.isNotEmpty()) Words(more, 14)
}

/** Pause or resume, or try again, and cancel. */
@Composable
private fun Controls(one: Asked) {
    val label = when {
        one.failed -> "Try again"
        one.rests -> "Resume"
        else -> "Pause"
    }
    Pill(label) { Downloads.pause(one.key, !one.rests) }
    Pill("Cancel") { Downloads.delete(one) }
}

@Composable
private fun AskedBlock(one: Asked) = Row(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(Ink.waiting)
        .animateContentSize(settles(TRAVELS))
        .padding(16.dp),
    Arrangement.spacedBy(16.dp),
) {
    Picture(
        one.poster,
        Modifier
            .width(76.dp)
            .aspectRatio(2f / 3)
            .clip(Corner),
        fill = Ink.raised,
    )
    Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
        Words(one.name, 16, Ink.text, 700)
        if (one.done && !one.failed) {
            DownloadedMark(one.amount)
        } else {
            Doing(one)
        }
        if (!one.done) {
            Words(one.amount, 14, Ink.text, 700, clock = true)
            Progress(one, 5.dp)
        }
        FlowRow(
            Modifier.padding(top = 4.dp),
            Arrangement.spacedBy(8.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            if (one.canPlay) {
                Pill(if (one.opening) "Opening…" else "Play", Paint.Red) { Downloads.play(one.key) }
            } else {
                Pill("Another source") { Downloads.another(one.key) }
            }
            if (one.done) Pill("Delete") { Downloads.delete(one) } else Controls(one)
        }
    }
}

/** A movie that a party downloaded. One that waits for an answer is pink. */
@Composable
private fun PartyBlock(movie: Kept) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(if (movie.asks) Ink.pink else Ink.waiting)
        .padding(20.dp),
    Arrangement.spacedBy(12.dp),
) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Words(movie.name, 16, if (movie.asks) Ink.page else Ink.text, 700)
        Words(movie.line, 14, if (movie.asks) Ink.page else Ink.muted)
    }
    if (movie.inUse) return@Column
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (movie.asks) Pill("Keep it", Paint.Red) { Settings.keep(movie.id) }
        Pill("Delete") { Downloads.delete(movie) }
    }
}

/** What's under a title's Play button: the way to download it, how far that is, or that it's here. */
@Composable
fun TitleDownload(title: Title) {
    val page by Downloads.now.collectAsState()
    val one = page.asked.find { it.key == title.key(title.next) }
    when {
        one == null || (one.done && one.failed) -> IconButton(title.download) {
            if (title.ready) Browse.download()
        }
        one.done -> Row(
            Modifier
                .fillMaxWidth()
                .height(48.dp)
                .clip(Corner)
                .clickable(onClickLabel = "Show downloads", role = Role.Button, onClick = Downloads::open),
            Arrangement.Center,
            Alignment.CenterVertically,
        ) { DownloadedMark(one.amount) }
        else -> Column(
            Modifier
                .fillMaxWidth()
                .clip(Corner)
                .background(Ink.waiting)
                .padding(16.dp),
            Arrangement.spacedBy(10.dp),
        ) {
            Words(one.amount, 15, Ink.text, 700, clock = true)
            Progress(one, 6.dp)
            Doing(one)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (one.waitsForWifi) Pill("Use mobile data", Paint.Pink, press = Downloads::useMobileData)
                Controls(one)
            }
        }
    }
}

/** A wide dark button with the drawing for downloads. */
@Composable
private fun IconButton(label: String, press: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .height(52.dp)
        .clip(Corner)
        .background(Ink.raised)
        .clickable(role = Role.Button, onClick = press),
    Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    Alignment.CenterVertically,
) {
    Drawing(Icon.DOWNLOAD, 20.dp, Ink.text)
    Words(label, 15, Ink.text, 700)
}

/** The way to download an episode, in its row. Nothing once it's on its way. */
@Composable
fun EpisodeDownload(episode: Episode, one: Asked?) {
    if (one != null && !(one.done && one.failed)) return
    RoundButton(Icon.DOWNLOAD, "Download episode ${episode.number}", 44.dp, 22.dp) {
        Browse.download(episode.id)
    }
}

/** How far an episode's download is, under its row. */
@Composable
fun EpisodeProgress(one: Asked?) {
    if (one == null || (one.done && one.failed)) return
    if (one.done) {
        Box(Modifier.padding(top = 8.dp)) { DownloadedMark(one.amount) }
        return
    }
    Row(
        Modifier.padding(top = 4.dp),
        Arrangement.spacedBy(4.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 6.dp), Arrangement.spacedBy(6.dp)) {
            Words("${(one.part * 100).toInt()}% · ${one.line}", 13, if (one.failed) Ink.warning else Ink.text, 600)
            Progress(one, 4.dp)
        }
        RoundButton(
            if (one.rests) Icon.PLAY else Icon.PAUSE,
            if (one.rests) "Resume the download" else "Pause the download",
            44.dp,
            20.dp,
        ) { Downloads.pause(one.key, !one.rests) }
        RoundButton(Icon.CLOSE, "Cancel the download", 44.dp, 20.dp) { Downloads.delete(one) }
    }
}

/** Whether they're sure, before something goes. */
@Composable
fun DeletionCard(it: Deletion) = if (it.done) {
    Ask(
        "Delete this movie?",
        "${it.name} is taken off this phone. To watch it again, it's downloaded again.",
        "Delete it",
        "Keep it here",
        { Downloads.answer(false) },
    ) { Downloads.answer(true) }
} else {
    Ask(
        "Cancel this download?",
        "${it.name}. What's here of it is deleted.",
        "Cancel the download",
        "Keep downloading",
        { Downloads.answer(false) },
    ) { Downloads.answer(true) }
}
