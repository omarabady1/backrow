package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage

/** Everything about a movie or show, and the way to watch it. */
@Composable
fun TitleScreen(title: Title, stage: Stage) = BoxWithConstraints(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .solid(),
) {
    BackHandler { Browse.close() }
    val wide = maxWidth > 600.dp
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        item("top") {
            Box(Modifier.fillMaxWidth()) {
                Backdrop(title.background, Modifier.height(if (wide) 340.dp else 320.dp))
                Column(
                    Modifier
                        .align(Alignment.TopCenter)
                        .page(),
                ) {
                    Spacer(Modifier.height(if (wide) 150.dp else 190.dp))
                    Head(title, stage, wide)
                }
            }
        }
        item("about") { About(title) }
        title.episodes?.let { all ->
            item("seasons") {
                Column(Modifier.page().padding(top = 22.dp, bottom = 6.dp), Arrangement.spacedBy(12.dp)) {
                    Loud("Episodes", 30)
                    if (all.seasons.size > 1) Seasons(all, Browse::season)
                }
            }
            items(all.episodes, { it.id }) {
                EpisodeLine(it, Modifier.page()) { Browse.play(it.id) }
            }
        }
        title.from?.let {
            item("from") {
                Words(
                    "Details from $it. Watch alone, or invite friends at any point.",
                    13,
                    Ink.faint,
                    modifier = Modifier
                        .page()
                        .padding(top = 20.dp),
                )
            }
        }
    }
    Box(Modifier.statusBarsPadding().padding(Side, 10.dp)) {
        RoundButton(Icon.LEFT, "Back", 48.dp, 24.dp, Ink.page.copy(alpha = 0.75f)) { Browse.close() }
    }
}

private fun Modifier.page() = widthIn(max = 760.dp)
    .fillMaxWidth()
    .padding(horizontal = Side)

@Composable
private fun Head(title: Title, stage: Stage, wide: Boolean) = Column(
    verticalArrangement = Arrangement.spacedBy(16.dp),
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        Picture(
            title.poster,
            Modifier
                .width(if (wide) 150.dp else 112.dp)
                .aspectRatio(2f / 3)
                .clip(Corner),
        )
        Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
            val size = when {
                title.name.length > 30 -> 26
                title.name.length > 16 -> 32
                else -> 42
            }
            Loud(title.name, size, most = 4)
            if (title.facts.isNotEmpty()) Words(title.facts, 14, weight = 500)
            title.rating?.let { Words("IMDb $it", 14, Ink.text, 600) }
        }
    }
    if (title.problem != null) {
        Words(title.problem, 15, Ink.warning, 500)
    } else {
        WideButton(title.play, Paint.Red) { if (title.ready) Browse.play() }
    }
    WideButton("Use a file on your phone", Paint.Dark) {
        stage.pick { Movies.open(it, forTitle = true) }
    }
}

@Composable
private fun About(title: Title) = Column(
    Modifier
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
    press: () -> Unit,
) = Row(
    modifier
        .padding(vertical = 5.dp)
        .clip(Corner)
        .background(if (playing) Ink.accent else Ink.waiting)
        .clickable(role = Role.Button, onClickLabel = "Play", onClick = press)
        .padding(10.dp),
    Arrangement.spacedBy(14.dp),
) {
    Picture(
        episode.picture,
        Modifier
            .width(124.dp)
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
