package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** Something said in the chosen subtitles, and when it comes up now. */
data class SubtitleLine(val own: Double, val at: String, val text: String)

/** What can be pressed as it's heard, while the page with that is open. */
object SubtitleLines {
    val all = Area("lines") { json ->
        json?.list("all") {
            SubtitleLine(it.getDouble("own"), it.getString("at"), it.getString("text"))
        } ?: emptyList()
    }.now

    /** Which of them the movie is at, or was at last. */
    val said = Area("saidNow") { json -> json?.getInt("line") }.now
}

/** The lines of the subtitles: pressing one as it's heard moves them all to where that belongs. */
@Composable
fun ColumnScope.LinesPage(menu: SubtitleLists) {
    val lines by SubtitleLines.all.collectAsState()
    val said by SubtitleLines.said.collectAsState()
    DisposableEffect(Unit) {
        Subtitles.list(true)
        onDispose { Subtitles.list(false) }
    }
    Words(
        "Press a line as you hear it, and the subtitles move there. For more time, pause first.",
        13,
        modifier = Modifier.padding(4.dp, 0.dp, 4.dp, 8.dp),
    )
    Box(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .clip(Corner)
            .background(Ink.waiting),
    ) {
        if (lines.isEmpty()) {
            val none = if (menu.canPress) "Loading…" else "These subtitles can't be moved like this."
            Words(none, 13, modifier = Modifier.padding(14.dp))
        } else {
            LineList(lines, (said ?: 0).coerceAtMost(lines.lastIndex))
        }
    }
    Column(Modifier.padding(top = 8.dp)) {
        TimingSetting(menu)
        Comes(menu.timed, enter = opens(), exit = closes()) { Words(it, 13) }
    }
}

/** Whether all of this line is in sight. */
private fun LazyListState.shows(line: Int): Boolean {
    val info = layoutInfo
    val it = info.visibleItemsInfo.find { it.index == line } ?: return false
    return it.offset >= info.viewportStartOffset && it.offset + it.size <= info.viewportEndOffset
}

@Composable
private fun LineList(lines: List<SubtitleLine>, said: Int) {
    // Begins at what's said now, with the line before it in sight.
    val list = rememberLazyListState((said - 1).coerceAtLeast(0))
    var followed by remember { mutableIntStateOf(said) }
    LaunchedEffect(said) {
        // The list holds still under the finger, and only moves on once the movie leaves it.
        val leaves = list.shows(followed) && !list.shows(said)
        followed = said
        if (leaves) list.animateScrollToItem((said - 1).coerceAtLeast(0))
    }
    val isAway by remember(said) {
        derivedStateOf { list.layoutInfo.visibleItemsInfo.isNotEmpty() && !list.shows(said) }
    }
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list) {
            itemsIndexed(lines, { _, line -> line.own }) { i, line -> LineRow(line, i == said) }
        }
        Comes(
            Unit.takeIf { isAway },
            Modifier.align(Alignment.BottomCenter).padding(8.dp),
            appears(),
            fadesAway(),
        ) {
            Box(
                Modifier
                    .heightIn(min = 40.dp)
                    .clip(Corner)
                    .background(Ink.accent)
                    .clickable(role = Role.Button) {
                        scope.launch { list.animateScrollToItem((said - 1).coerceAtLeast(0)) }
                    }
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.Center,
            ) { Words("Back to now", 14, Ink.text, 700) }
        }
    }
}

@Composable
private fun LineRow(line: SubtitleLine, isSaid: Boolean) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 52.dp)
        .clip(Corner)
        .background(if (isSaid) Ink.pink else Ink.waiting)
        .clickable(role = Role.Button) { Subtitles.hear(line) }
        .padding(12.dp, 6.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    val narrow = (54 * LocalDensity.current.fontScale).dp
    val soft = if (isSaid) Ink.accent else Ink.muted
    Words(line.at, 12, soft, modifier = Modifier.width(narrow), oneLine = true, clock = true)
    Words(
        line.text,
        15,
        if (isSaid) Ink.page else Ink.text,
        if (isSaid) 700 else 500,
        Modifier.weight(1f),
        most = 3,
    )
}
