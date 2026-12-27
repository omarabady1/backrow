package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** What was put aside for later: the way to do that on a title's page, and the row on Home. */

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

@Composable
fun MyListRow(all: List<Card>) = Column(Modifier.padding(top = 10.dp)) {
    val list = rememberLazyListState()
    // The row holds on to the poster it shows first, and a new one would be out of sight before it.
    val first = all.first().key
    var before by rememberSaveable { mutableStateOf(first) }
    LaunchedEffect(first) {
        if (first != before) {
            before = first
            list.scrollToItem(0)
        }
    }
    Heading("My List")
    LazyRow(
        state = list,
        contentPadding = PaddingValues(horizontal = Edge),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(all, { it.key }) { Poster(it, softly().width(PosterWide), "my-list ${it.key}") }
    }
}
