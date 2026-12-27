package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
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

/** A line of the screen, with room for so many posters. */
@Composable
fun MyListLine(line: List<Card>, columns: Int) = Row(
    Modifier.padding(horizontal = Edge, vertical = 7.dp),
    Arrangement.spacedBy(12.dp),
) {
    for (card in line) key(card.key) { Poster(card, Modifier.weight(1f), "my-list ${card.key}") }
    repeat(columns - line.size) { Spacer(Modifier.weight(1f)) }
}

/** How many posters go side by side on a screen this wide. */
fun columns(wide: Dp) = ((wide - Edge * 2 + 12.dp) / (104.dp + 12.dp)).toInt().coerceAtLeast(1)
