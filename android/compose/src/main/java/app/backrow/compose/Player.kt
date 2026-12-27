package app.backrow.compose

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage
import kotlin.math.abs
import kotlinx.coroutines.delay

/** The controls go this long after the last touch, while the movie plays. */
private const val HIDE_AFTER_MS = 4000L
private const val JUMP_SEC = 10.0

/** How far up subtitles go while the controls show: just over the seek bar, and not behind the big
 *  button in the middle. They keep a little space of their own besides. */
private const val CONTROLS_TAKE = 72f

/** What a window is that a phone is held upright in, or that shares the screen with another. */
private val NARROW = 440.dp

/** What's over the movie. */
@Composable
fun Player(s: Movie, room: Room?, panels: Panels, stage: Stage) {
    var controls by remember { mutableStateOf(true) }
    var touches by remember { mutableIntStateOf(0) }
    var tracksOpen by remember { mutableStateOf(false) }
    var scrub by remember { mutableStateOf<Double?>(null) }
    // Who the movie waits for is said among the controls, so they stay until it goes on.
    val busy = !s.playing || room?.waits != null || tracksOpen || scrub != null
    LaunchedEffect(busy, touches, controls) {
        if (busy) {
            controls = true
        } else {
            delay(HIDE_AFTER_MS)
            controls = false
        }
    }
    // They'd be in the way of seeing how the subtitles look, and the keyboard leaves no room.
    val showing = controls && !tracksOpen && !isTyping()
    val height = LocalConfiguration.current.screenHeightDp
    LaunchedEffect(showing, height) {
        Subtitles.lift(if (showing) (CONTROLS_TAKE / height).coerceAtMost(0.3f) else 0f)
    }
    /** A press on the controls keeps them there a while longer. */
    val touched = { touches += 1 }
    Box(
        Modifier
            .fillMaxSize()
            .pinchToFill()
            .clickable(remember { MutableInteractionSource() }, indication = null) {
                // A touch shows the controls, and another puts them away.
                if (tracksOpen) tracksOpen = false else controls = busy || !controls
                touched()
            },
    ) {
        AnimatedVisibility(showing, enter = appears(), exit = fadesAway()) {
            Box(
                Modifier
                    .fillMaxSize()
                    // Darkens the movie, so that white words are read over anything.
                    .background(Ink.night.copy(alpha = 0.45f))
                    .safeDrawingPadding()
                    .padding(24.dp, 12.dp)
                    .padding(end = panels.takes()),
            ) {
                TopBar(s, room, panels)
                Middle(s, room, panels, touched)
                BottomBar(scrub, { scrub = it }, touched) { tracksOpen = !tracksOpen }
            }
        }
        AnimatedVisibility(
            !showing && s.buffering,
            Modifier.align(Alignment.Center),
            appears(),
            fadesAway(),
        ) { Words("Loading…", 17, Ink.text, 500) }
        SkipButtons(controls = showing, covered = tracksOpen, panels)
        if (room != null) PartyOver(room, panels, controls = showing)
        AnimatedVisibility(
            tracksOpen,
            Modifier.align(Alignment.CenterEnd),
            FromTheSide,
            ToTheSide,
        ) { SubtitleMenu({ stage.pick(Subtitles::add) }) { tracksOpen = false } }
        FlashLine(shows = !tracksOpen)
    }
}

/** "In sync · +12 ms" */
private fun syncLine(s: Movie, room: Room): String = when {
    !room.online -> "Reconnecting…"
    room.driftMs != null -> {
        val drift = "%+d ms".format(room.driftMs)
        if (abs(room.driftMs) < 300) "In sync · $drift" else "Catching up · $drift"
    }
    room.waits != null -> "Waiting"
    s.playing -> "Starting…"
    else -> "Connected"
}

@Composable
fun RoundButton(
    path: String,
    label: String,
    size: Dp,
    drawing: Dp,
    fill: Color = Color.Transparent,
    color: Color = Ink.text,
    filled: Boolean = false,
    modifier: Modifier = Modifier,
    press: () -> Unit,
) = Box(
    modifier
        .size(size)
        .clip(CircleShape)
        .background(fill)
        .clickable(role = Role.Button, onClickLabel = label, onClick = press)
        .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
) { Drawing(path, drawing, color, filled) }

@Composable
private fun BoxScope.TopBar(s: Movie, room: Room?, panels: Panels) = BoxWithConstraints(
    Modifier.align(Alignment.TopCenter),
) {
    // In a narrow window the buttons take the whole line, and what's playing has the next one.
    val narrow = maxWidth < NARROW
    val about = @Composable { modifier: Modifier ->
        Column(modifier) {
            Words(s.title.orEmpty(), 17, Ink.text, 500, oneLine = true)
            Words(s.how, 12, Ink.faint, 500, oneLine = true)
            room?.let { Words(syncLine(s, it), 13, weight = 500) }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            Arrangement.spacedBy(if (narrow) 4.dp else 12.dp),
            Alignment.CenterVertically,
        ) {
            RoundButton(Icon.LEFT, "Leave", 48.dp, 24.dp, Color.White.copy(alpha = 0.22f)) {
                panels.leave()
            }
            if (narrow) Spacer(Modifier.weight(1f)) else about(Modifier.weight(1f))
            // The panel has the room these take while it's open.
            if (panels.side == null) {
                if (s.hasEpisodes) {
                    RoundButton(Icon.EPISODES, "Episodes", 48.dp, 24.dp, press = Movies::episodes)
                }
                if (s.hasSources) {
                    RoundButton(Icon.SWAP, "Change source", 48.dp, 24.dp, press = Movies::changeSource)
                }
                if (room != null) PartyButtons(room, panels)
            }
        }
        if (narrow) about(Modifier.fillMaxWidth())
        NoticeLine(s)
        if (room != null) News(room, panels)
    }
}

@Composable
private fun BoxScope.Middle(s: Movie, room: Room?, panels: Panels, touched: () -> Unit) {
    val line = if (s.failed) "This can't be played." else s.finding ?: "Opening…"
    Comes(line.takeIf { !s.loaded }, Modifier.align(Alignment.Center), appears(), fadesAway()) {
        Column(
            verticalArrangement = Arrangement.spacedBy(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Words(it, 17, Ink.text, 500)
            if (s.failed && s.hasSources) {
                Pill("Choose another source", Paint.Pink, press = Movies::changeSource)
            }
        }
    }
    val waits = room?.waits.takeIf { s.loaded }
    // There's nothing to press then but the way on without them.
    Comes(waits, Modifier.align(Alignment.Center), rises(24.dp), sinks(24.dp)) {
        WaitsFor(it, room, panels)
    }
    val hasButtons = s.loaded && waits == null
    AnimatedVisibility(hasButtons, Modifier.align(Alignment.Center), appears(), fadesAway()) {
        Buttons(s, room, panels, touched)
    }
}

/** Playing, and the ways through the movie and between episodes. */
@Composable
private fun Buttons(s: Movie, room: Room?, panels: Panels, touched: () -> Unit) {
    val asks = room?.takeIf { it.asksEveryone }
    val ready = asks?.me?.ready == true
    Column(
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        BoxWithConstraints {
            val around = 2 + listOf(s.hasBefore, s.hasAfter).count { it }
            // Closer together, and then smaller, where there isn't room for all of them.
            val size = if (maxWidth < 76.dp + 56.dp * around) 46.dp else 56.dp
            val apart = ((maxWidth - 76.dp - size * around) / around).coerceIn(0.dp, 36.dp)
            Row(
                horizontalArrangement = Arrangement.spacedBy(apart),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (s.hasBefore) {
                    RoundButton(Icon.PREVIOUS, "Previous episode", size, 28.dp, press = Movies::before)
                }
                RoundButton(Icon.BACK, "Back 10 seconds", size, 30.dp) {
                    touched()
                    Movies.jump(-JUMP_SEC)
                }
                val (label, face) = when {
                    s.playing -> "Pause" to Icon.PAUSE
                    ready -> "You're ready. Waiting for the others" to Icon.CHECK
                    else -> "Play" to Icon.PLAY
                }
                RoundButton(
                    face,
                    label,
                    76.dp,
                    36.dp,
                    if (ready) Ink.pink else Ink.text,
                    Ink.page,
                    !ready,
                ) {
                    touched()
                    if (ready) Party.notReady() else Movies.togglePlay()
                }
                RoundButton(Icon.FORWARD, "Forward 10 seconds", size, 30.dp) {
                    touched()
                    Movies.jump(JUMP_SEC)
                }
                if (s.hasAfter) {
                    RoundButton(Icon.NEXT, "Next episode", size, 28.dp, press = Movies::after)
                }
            }
        }
        // The movie goes on once everyone has pressed play: this says who has.
        Comes(asks, enter = appears(), exit = fadesAway()) { WhoIsReady(it, panels) }
    }
}

fun clockFace(seconds: Double): String {
    val s = seconds.coerceAtLeast(0.0).toInt()
    val (h, m) = s / 3600 to s / 60 % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, s % 60) else "%d:%02d".format(m, s % 60)
}

@Composable
private fun BoxScope.BottomBar(
    scrub: Double?,
    setScrub: (Double?) -> Unit,
    touched: () -> Unit,
    toggleTracks: () -> Unit,
) = BoxWithConstraints(Modifier.align(Alignment.BottomCenter)) {
    val narrow = maxWidth < NARROW
    Column {
        if (narrow) DownloadWords()
        val clock by Movies.clock.collectAsState()
        val shown = scrub ?: clock.time
        val chat by Chat.now.collectAsState()
        SeekBar(shown, clock.duration, chat, setScrub) {
            touched()
            Movies.seek(it)
        }
        Row(
            Modifier.fillMaxWidth(),
            Arrangement.spacedBy(6.dp),
            Alignment.CenterVertically,
        ) {
            Words(clockFace(shown), 16, Ink.text, 700, clock = true)
            Words("/", 16)
            Words(clockFace(clock.duration), 16, clock = true)
            Spacer(Modifier.weight(1f))
            if (!narrow) DownloadWords()
            PauseDownload(touched)
            FillButton(touched)
            RoundButton(Icon.TRACKS, "Subtitles", 48.dp, 24.dp, press = toggleTracks)
        }
    }
}

/** How far the torrent is. */
@Composable
private fun DownloadWords() {
    val download by Movies.download.collectAsState()
    val now = download ?: return
    if (now.waitsForWifi != null) {
        Pill("Waiting for Wi-Fi. Download now", press = Movies::allowDownload)
    } else {
        Words(now.line, 14, clock = true, oneLine = true)
    }
}

@Composable
private fun PauseDownload(touched: () -> Unit) {
    val download by Movies.download.collectAsState()
    val now = download ?: return
    if (now.done || now.waitsForWifi != null) return
    val (label, face) = if (now.paused) {
        "Go on with the download" to Icon.DOWNLOAD
    } else {
        "Pause the download" to Icon.PAUSE
    }
    RoundButton(face, label, 48.dp, 22.dp, filled = !now.paused) {
        touched()
        Movies.pauseDownload(!now.paused)
    }
}

@Composable
private fun SeekBar(
    at: Double,
    length: Double,
    chat: List<Said>,
    setScrub: (Double?) -> Unit,
    seek: (Double) -> Unit,
) {
    val total by rememberUpdatedState(length)
    val scrub by rememberUpdatedState(setScrub)
    val go by rememberUpdatedState(seek)
    val part = if (length > 0) (at / length).coerceIn(0.0, 1.0).toFloat() else 0f
    Canvas(
        Modifier
            .fillMaxWidth()
            // The line is thin, but a thumb finds it.
            .height(48.dp)
            .semantics {
                contentDescription = "Playback position"
                progressBarRangeInfo = ProgressBarRangeInfo(part, 0f..1f)
            }
            .pointerInput(Unit) {
                val knob = 20.dp.toPx()
                fun there(x: Float) =
                    ((x - knob / 2) / (size.width - knob)).coerceIn(0f, 1f) * total
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    var to = there(down.position.x)
                    scrub(to)
                    while (true) {
                        val change = awaitPointerEvent().changes.first()
                        change.consume()
                        if (!change.pressed) break
                        to = there(change.position.x)
                        scrub(to)
                    }
                    go(to)
                    scrub(null)
                }
            },
    ) {
        val knob = 20.dp.toPx()
        val thick = 6.dp.toPx()
        val middle = size.height / 2
        val (from, to) = knob / 2 to size.width - knob / 2
        val here = Offset(from + part * (to - from), middle)
        drawLine(
            Color.White.copy(alpha = 0.3f),
            Offset(from, middle),
            Offset(to, middle),
            thick,
            StrokeCap.Round,
        )
        drawLine(Ink.accent, Offset(from, middle), here, thick, StrokeCap.Round)
        // A tick for every moment someone wrote about.
        for (said in chat) {
            if (length <= 0 || said.at <= 0 || said.at > length) continue
            val x = from + (said.at / length).toFloat() * (to - from)
            val top = middle - thick * 1.5f
            drawLine(Ink.muted, Offset(x, top), Offset(x, top - thick), 2.dp.toPx())
        }
        drawCircle(Ink.accent, knob / 2, here)
    }
}
