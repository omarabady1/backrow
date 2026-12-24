package app.backrow.compose

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.abs

/** The controls go this long after the last touch, while the movie plays. */
private const val HIDE_AFTER_MS = 4000L
private const val JUMP_SEC = 10.0

/** What's over the movie. */
@Composable
fun Player(s: Snapshot) {
    var controls by remember { mutableStateOf(true) }
    var touches by remember { mutableIntStateOf(0) }
    var tracksOpen by remember { mutableStateOf(false) }
    var scrub by remember { mutableStateOf<Double?>(null) }
    val busy = !s.playing || tracksOpen || scrub != null
    LaunchedEffect(busy, touches, controls) {
        if (busy) {
            controls = true
        } else {
            delay(HIDE_AFTER_MS)
            controls = false
        }
    }
    /** A press on the controls keeps them there a while longer. */
    val touched = { touches += 1 }
    Box(
        Modifier
            .fillMaxSize()
            .clickable(remember { MutableInteractionSource() }, indication = null) {
                // A touch shows the controls, and another puts them away.
                if (tracksOpen) tracksOpen = false else controls = busy || !controls
                touched()
            },
    ) {
        AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
            Box(
                Modifier
                    .fillMaxSize()
                    // Darkens the movie, so that white words are read over anything.
                    .background(Ink.night.copy(alpha = 0.45f))
                    .safeDrawingPadding()
                    .padding(24.dp, 12.dp),
            ) {
                TopBar(s)
                Middle(s, touched)
                BottomBar(s, scrub, { scrub = it }, touched) { tracksOpen = !tracksOpen }
            }
        }
        if (!controls && s.buffering) {
            Words("Loading…", 17, Ink.text, 500, Modifier.align(Alignment.Center))
        }
        if (tracksOpen) Tracks(s) { tracksOpen = false }
    }
}

/** "In sync · +12 ms" */
private fun syncLine(s: Snapshot, room: Room): String = when {
    !room.online -> "Reconnecting…"
    room.driftMs != null -> {
        val drift = "%+d ms".format(room.driftMs)
        if (abs(room.driftMs) < 300) "In sync · $drift" else "Catching up · $drift"
    }
    room.waiting -> "Waiting for someone's copy"
    s.playing -> "Starting…"
    else -> "Connected"
}

@Composable
private fun RoundButton(
    path: String,
    label: String,
    size: Dp,
    drawing: Dp,
    fill: Color = Color.Transparent,
    color: Color = Ink.text,
    filled: Boolean = false,
    press: () -> Unit,
) = Box(
    Modifier
        .size(size)
        .clip(CircleShape)
        .background(fill)
        .clickable(role = Role.Button, onClickLabel = label, onClick = press)
        .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
) { Drawing(path, drawing, color, filled) }

@Composable
private fun BoxScope.TopBar(s: Snapshot) = Column(
    Modifier.align(Alignment.TopCenter),
    Arrangement.spacedBy(8.dp),
) {
    Row(
        Modifier.fillMaxWidth(),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        RoundButton(Icon.LEFT, "Leave", 48.dp, 24.dp, Color.White.copy(alpha = 0.22f)) {
            Party.leave()
        }
        Column(Modifier.weight(1f)) {
            Words(s.title.orEmpty(), 17, Ink.text, 500, oneLine = true)
            Words(s.how, 12, Ink.faint, 500, oneLine = true)
            s.room?.let { Words(syncLine(s, it), 13, weight = 500) }
        }
        s.room?.let {
            Column(horizontalAlignment = Alignment.End) {
                Words("Code ${it.code ?: "•••• ••••"}", 15, Ink.text, 500)
                Words("${it.people.size} here", 13, weight = 500)
            }
        }
    }
    NoticeLine(s)
}

@Composable
private fun BoxScope.Middle(s: Snapshot, touched: () -> Unit) {
    if (s.loading) {
        return Words("Opening…", 17, Ink.text, 500, Modifier.align(Alignment.Center))
    }
    val asks = s.room?.takeIf { it.asksEveryone }
    val ready = asks?.people?.any { it.me && it.ready } == true
    Column(
        Modifier.align(Alignment.Center),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterHorizontally,
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(44.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RoundButton(Icon.BACK, "Back 10 seconds", 56.dp, 30.dp) {
                touched()
                Party.jump(-JUMP_SEC)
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
                Party.togglePlay()
            }
            RoundButton(Icon.FORWARD, "Forward 10 seconds", 56.dp, 30.dp) {
                touched()
                Party.jump(JUMP_SEC)
            }
        }
        // The movie goes on once everyone has pressed play: this says who has.
        if (asks != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (person in asks.people) {
                    val state = person.trouble ?: if (person.ready) "ready" else "not yet"
                    Words(
                        "${person.name}: $state",
                        14,
                        if (person.ready) Ink.page else Ink.text,
                        500,
                        Modifier
                            .clip(Corner)
                            .background(if (person.ready) Ink.pink else Ink.raised)
                            .padding(12.dp, 6.dp),
                    )
                }
            }
        }
    }
}

private fun clock(seconds: Double): String {
    val s = seconds.coerceAtLeast(0.0).toInt()
    val (h, m) = s / 3600 to s / 60 % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, s % 60) else "%d:%02d".format(m, s % 60)
}

@Composable
private fun BoxScope.BottomBar(
    s: Snapshot,
    scrub: Double?,
    setScrub: (Double?) -> Unit,
    touched: () -> Unit,
    toggleTracks: () -> Unit,
) = Column(Modifier.align(Alignment.BottomCenter)) {
    val shown = scrub ?: s.time
    SeekBar(shown, s.duration, setScrub) {
        touched()
        Party.seek(it)
    }
    Row(
        Modifier.fillMaxWidth(),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        Words(clock(shown), 16, Ink.text, 700, clock = true)
        Words("/", 16)
        Words(clock(s.duration), 16, clock = true)
        Spacer(Modifier.weight(1f))
        RoundButton(Icon.TRACKS, "Subtitles", 48.dp, 24.dp, press = toggleTracks)
    }
}

@Composable
private fun SeekBar(
    at: Double,
    length: Double,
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
        drawCircle(Ink.accent, knob / 2, here)
    }
}

@Composable
private fun BoxScope.Tracks(s: Snapshot, close: () -> Unit) = Column(
    Modifier
        .align(Alignment.BottomEnd)
        .safeDrawingPadding()
        .padding(end = 24.dp, bottom = 70.dp)
        .width(270.dp)
        .clip(RoundedCornerShape(12.dp))
        .background(Ink.page.copy(alpha = 0.93f))
        .padding(8.dp),
) {
    val none = Track(0, "No subtitles", s.subtitles.none { it.on })
    for (track in listOf(none) + s.subtitles) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(48.dp)
                .clip(Corner)
                .background(if (track.on) Ink.accent else Color.Transparent)
                .clickable(role = Role.RadioButton) {
                    Party.subtitle(track.id.takeIf { it > 0 })
                    close()
                }
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Words(track.label, 16, Ink.text, 500) }
    }
}
