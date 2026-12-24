package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp

@Composable
fun SearchScreen() {
    val found by Browse.search.collectAsState()
    var typed by rememberSaveable { mutableStateOf(Browse.search.value?.query.orEmpty()) }
    val field = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    val change = { words: String ->
        typed = words
        Browse.search(words)
    }
    LaunchedEffect(Unit) { if (typed.isEmpty()) field.requestFocus() }
    BackHandler(typed.isNotEmpty()) { change("") }
    Column(
        Modifier
            .fillMaxSize()
            .background(Ink.page)
            .windowInsetsPadding(WindowInsets.statusBars),
    ) {
        Column(Modifier.padding(Side, 14.dp)) {
            Field(
                "Search movies and shows",
                typed,
                "A movie or show",
                KeyboardOptions(imeAction = ImeAction.Search),
                done = { focus.clearFocus() },
                button = {
                    if (typed.isNotEmpty()) {
                        RoundButton(Icon.CLOSE, "Clear search", 48.dp, 20.dp) { change("") }
                    }
                },
                modifier = Modifier.focusRequester(field),
                change = change,
            )
        }
        val now = found?.takeIf { it.query == typed.trim() }
        if (typed.isBlank()) return@Column
        val groups = now?.groups ?: return@Column Note("Searching…")
        if (groups.isEmpty()) {
            val why = if (now.failed.isEmpty()) {
                "Nothing found for “${now.query}”."
            } else {
                "Couldn't reach ${now.failed.joinToString(" and ")}, so there's nothing to show."
            }
            return@Column Note(why)
        }
        LazyVerticalGrid(
            GridCells.Adaptive(104.dp),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(Side, 0.dp, Side, 28.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            for (group in groups) {
                item(span = { GridItemSpan(maxLineSpan) }) { Words(group.name, 19, Ink.text, 700) }
                items(group.titles) { Poster(it, Modifier.fillMaxWidth()) }
            }
            if (now.failed.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Words("Couldn't reach ${now.failed.joinToString(" and ")}.", 14, Ink.faint)
                }
            }
        }
    }
}
