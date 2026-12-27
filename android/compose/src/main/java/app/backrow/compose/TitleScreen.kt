package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage
import kotlin.math.min

/** Everything about a movie or show, and the way to watch it. */
@Composable
fun TitleScreen(title: Title, stage: Stage) = BoxWithConstraints(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .solid(),
) {
    // After a movie both pages come back at once, and Back is for the one on top.
    val covered by Downloads.isOpen.collectAsState()
    BackHandler(!covered) { Browse.close() }
    val wide = maxWidth > 600.dp
    // A phone on its side: what it's about, and the way to play it, are there without scrolling.
    val short = maxHeight < SHORT
    // What's there from the start waits for the cover, and what comes later has waited enough.
    val after = if (remember { title.ready }) 200L else 0L
    val downloads by Downloads.now.collectAsState()
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        item("top") {
            Box(Modifier.fillMaxWidth()) {
                val tall = when {
                    short -> 240.dp
                    wide -> 340.dp
                    else -> 320.dp
                }
                Backdrop(title.background, Modifier.height(tall))
                Column(
                    Modifier
                        .align(Alignment.TopCenter)
                        .page(),
                ) {
                    val clear = when {
                        short -> 72.dp
                        wide -> 150.dp
                        else -> 190.dp
                    }
                    Spacer(Modifier.height(clear))
                    Head(title, stage, if (wide && !short) 150.dp else if (short) 96.dp else 112.dp)
                }
            }
        }
        // Most of it comes a moment after the page.
        item("about") { key(title.description != null || title.ready) { About(title, after) } }
        title.episodes?.let { all ->
            item("seasons") {
                Column(softly().page().padding(top = 22.dp, bottom = 6.dp), Arrangement.spacedBy(12.dp)) {
                    Loud("Episodes", 30)
                    if (all.seasons.size > 1) Seasons(all, Browse::season)
                }
            }
            items(all.episodes, { it.id }) {
                val one = downloads.asked.find { one -> one.key == title.key(it.id) }
                EpisodeLine(
                    it,
                    softly().page(),
                    beside = { EpisodeDownload(it, one) },
                    under = { EpisodeProgress(one) },
                ) { Browse.play(it.id) }
            }
        }
        title.from?.let {
            item("from") {
                Words(
                    "Details from $it. Watch alone, or invite friends at any point.",
                    13,
                    Ink.faint,
                    modifier = Modifier
                        .rising(64.dp, after)
                        .page()
                        .padding(top = 20.dp),
                )
            }
        }
    }
    Box(Modifier.statusBarsPadding().padding(Edge, 10.dp)) {
        RoundButton(Icon.LEFT, "Back", 48.dp, 24.dp, Ink.page.copy(alpha = 0.75f)) { Browse.close() }
    }
}

private fun Modifier.page() = widthIn(max = 760.dp)
    .fillMaxWidth()
    .padding(horizontal = Edge)

@Composable
private fun Head(title: Title, stage: Stage, cover: Dp) = Column(
    verticalArrangement = Arrangement.spacedBy(16.dp),
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        // The cover comes up from the poster that was pressed, and the rest rises after it.
        Picture(
            title.poster,
            LocalFlight.current.arrives(Modifier)
                .width(cover)
                .aspectRatio(2f / 3)
                .clip(Corner),
        )
        Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
            val size = when {
                title.name.length > 30 -> 26
                title.name.length > 16 -> 32
                else -> 42
            }
            Named(title.name, size, Modifier.rising(48.dp, 60), most = 4)
            Column(
                // The name moves up for what's added to it.
                Modifier
                    .rising(48.dp, 110)
                    .fillMaxWidth()
                    .animateContentSize(settles(COMES)),
                Arrangement.spacedBy(8.dp),
            ) {
                if (title.facts.isNotEmpty()) Words(title.facts, 14, weight = 500)
                title.rating?.let { Words("IMDb $it", 14, Ink.text, 600) }
            }
        }
    }
    Column(Modifier.rising(48.dp, 160), Arrangement.spacedBy(16.dp)) {
        if (title.problem != null) {
            Words(title.problem, 15, Ink.warning, 500)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                WideButton("Try again", Paint.Pink, Modifier.weight(1f), Browse::again)
                ListButton(title)
            }
        } else {
            val strength by animateFloatAsState(
                if (title.ready) 1f else 0.5f,
                settles(COMES),
                label = "ready",
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                WideButton(title.play, Paint.Red, Modifier.weight(1f).alpha(strength)) {
                    if (title.ready) Browse.play()
                }
                ListButton(title)
            }
            if (title.ready) TitleDownload(title)
        }
        WideButton("Use a file on your phone", Paint.Dark) {
            stage.pick { Movies.open(it, forTitle = true) }
        }
    }
}

@Composable
private fun About(title: Title, after: Long) = Column(
    Modifier
        .rising(64.dp, after)
        .page()
        .padding(top = 18.dp),
    Arrangement.spacedBy(12.dp),
) {
    title.description?.let { Words(it, 16) }
    if (title.directors.isNotEmpty()) People("Directed by", title.directors)
    if (title.cast.isNotEmpty()) People("With", title.cast)
}

@Composable
private fun People(what: String, names: List<String>) = Column {
    Words(what, 13, Ink.faint)
    Words(names.joinToString(", "), 15, Ink.text, 500)
}

@Composable
fun Seasons(all: Episodes, pick: (Int) -> Unit) =
    Choices(all.seasons, { it.name }, { it.number == all.season }) { pick(it.number) }

/** An episode to play. The one that's [playing] stands out. */
@Composable
fun EpisodeLine(
    episode: Episode,
    modifier: Modifier = Modifier,
    playing: Boolean = false,
    /** What's at its end, and under it. */
    beside: @Composable () -> Unit = {},
    under: @Composable () -> Unit = {},
    press: () -> Unit,
) = Column(
    modifier
        .padding(vertical = 5.dp)
        .fillMaxWidth()
        .clip(Corner)
        .background(changing(if (playing) Ink.accent else Ink.waiting))
        .clickable(role = Role.Button, onClickLabel = "Play", onClick = press)
        .animateContentSize(settles(TRAVELS))
        .padding(10.dp),
) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        About(episode, playing)
        beside()
    }
    under()
}

@Composable
private fun RowScope.About(episode: Episode, playing: Boolean) {
    Picture(
        episode.picture,
        Modifier
            // Less in a narrow place, for the words beside it.
            .layout { picture, room ->
                val wide = min(124.dp.roundToPx(), room.maxWidth / 3)
                val placed = picture.measure(Constraints.fixedWidth(wide))
                layout(placed.width, placed.height) { placed.place(0, 0) }
            }
            .aspectRatio(16f / 9)
            .clip(Corner),
        fill = Ink.raised,
    ) { Loud("${episode.number}", 24) }
    Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
        Words("${episode.number}. ${episode.name}", 15, Ink.text, 600, most = 2)
        val day = episode.released?.let { if (episode.toCome) "Comes out $it" else it }
        val line = listOfNotNull("Playing now".takeIf { playing }, day).joinToString(" · ")
        if (line.isNotEmpty()) Words(line, 13, if (playing) Ink.text else Ink.faint)
        episode.overview?.let { Words(it, 13, if (playing) Ink.text else Ink.muted, most = 2) }
    }
}
