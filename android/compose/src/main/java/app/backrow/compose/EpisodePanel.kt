package app.backrow.compose

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** The show's episodes beside the movie, to go to another one for everyone. */
@Composable
fun EpisodePanel(panel: Panel) = SidePanel(Browse::closePanel) {
    Head(panel.show, "Close episodes", Browse::closePanel)
    if (panel.problem != null) return@SidePanel Note(panel.problem)
    val all = panel.list ?: return@SidePanel Note("Loading the episodes…")
    if (all.seasons.size > 1) {
        Box(Modifier.padding(Side, 4.dp)) { Seasons(all, Browse::panelSeason) }
    }
    val list = rememberLazyListState()
    // Begins at the one that's playing.
    LaunchedEffect(all.season) {
        list.scrollToItem(all.episodes.indexOfFirst { it.id == panel.current }.coerceAtLeast(0))
    }
    LazyColumn(state = list, contentPadding = PaddingValues(Side, 8.dp)) {
        items(all.episodes, { it.id }) { episode ->
            val playing = episode.id == panel.current
            EpisodeLine(episode, playing = playing) { if (!playing) Browse.playEpisode(episode.id) }
        }
    }
}
