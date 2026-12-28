package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** What was put aside for later: the way to do that on a title's page, and the screen with all of it. */

/**
 * Puts the title on My List, or takes it off. The words stay as they are, so nothing beside it moves;
 * a tick says that it's there.
 */
@Composable
fun ListButton(title: Title) = Row(
    Modifier
        .height(52.dp)
        .clip(Corner)
        .background(Ink.raised)
        .clickable(role = Role.Button) { Browse.list(!title.listed) }
        .semantics {
            contentDescription = if (title.listed) "Remove from My List" else "Add to My List"
        }
        .padding(horizontal = 16.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterVertically,
) {
    val color = changing(if (title.listed) Ink.pink else Ink.text)
    Drawing(if (title.listed) Icon.CHECK else Icon.PLUS, 20.dp, color)
    // Very large letters leave no room for it beside Play.
    if (LocalDensity.current.fontScale < 1.6f) {
        Words("My List", 15, color, 700, Modifier.clearAndSetSemantics {}, oneLine = true)
    }
}

/** Everything that was put aside for later, newest first. */
@Composable
fun MyListScreen() {
    val list by Browse.myList.collectAsState()
    LazyVerticalGrid(
        GridCells.Adaptive(104.dp),
        Modifier
            .fillMaxSize()
            .background(Ink.page)
            .windowInsetsPadding(WindowInsets.statusBars),
        contentPadding = PaddingValues(Edge, 16.dp, Edge, 28.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item("name", { GridItemSpan(maxLineSpan) }) { Loud("My List", 40) }
        list.nothing?.let { item("nothing", { GridItemSpan(maxLineSpan) }) { Words(it, 16) } }
        items(list.titles, { it.key }) { Poster(it, Modifier.fillMaxWidth(), "my-list ${it.key}") }
    }
}
