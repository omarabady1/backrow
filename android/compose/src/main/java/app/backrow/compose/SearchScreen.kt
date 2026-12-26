package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage

@Composable
fun SearchScreen(stage: Stage) {
    val found by Browse.search.collectAsState()
    var typed by rememberSaveable { mutableStateOf(Browse.search.value?.query.orEmpty()) }
    val field = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    val change = { words: String ->
        typed = words
        Browse.search(words)
    }
    // Only the first time, or the keyboard comes up after every movie that was opened here.
    var came by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (typed.isEmpty() && !came) field.requestFocus()
        came = true
    }
    BackHandler(typed.isNotEmpty()) { change("") }
    Column(
        Modifier
            .fillMaxSize()
            .background(Ink.page)
            .windowInsetsPadding(WindowInsets.statusBars),
    ) {
        Column(Modifier.padding(Edge, 14.dp)) {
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
        val last = remember { Last<Search>() }
        if (typed.isBlank()) {
            last.what = null
            return@Column OwnMovie(stage)
        }
        // What the last letters found stays until the next ones have.
        val now = found?.takeIf { it.query == typed.trim() && it.groups != null } ?: last.what
        last.what = now
        val groups = now?.groups ?: return@Column Note("Searching…", Modifier.rising(0.dp, 300))
        if (groups.isEmpty()) {
            if (now.failed.isEmpty()) return@Column Note("Nothing found for “${now.query}”.")
            val why = "Couldn't reach ${now.failed.joinToString(" and ")}, so there's nothing to show."
            return@Column Note(why, button = "Try again", press = Browse::again)
        }
        LazyVerticalGrid(
            GridCells.Adaptive(104.dp),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(Edge, 0.dp, Edge, 28.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            for (group in groups) {
                item(span = { GridItemSpan(maxLineSpan) }) { Words(group.name, 19, Ink.text, 700) }
                itemsIndexed(group.titles) { i, card ->
                    Poster(card, Modifier.fillMaxWidth(), "search ${group.name} $i")
                }
            }
            if (now.failed.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Words("Couldn't reach ${now.failed.joinToString(" and ")}.", 14, Ink.faint)
                }
            }
        }
    }
}

/** The ways to a movie that isn't in any list, while nothing is searched for. */
@Composable
private fun OwnMovie(stage: Stage) {
    val movie by Movies.now.collectAsState()
    var pasting by rememberSaveable { mutableStateOf(false) }
    // Just now: coming back to the page doesn't bring the keyboard.
    var pressed by remember { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    Column(
        Modifier
            .verticalScroll(rememberScrollState())
            .padding(Edge, 6.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        Words("Or play a movie of your own", 15, Ink.text, 600)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Pill("Open a file") {
                // Or the keyboard comes back with the app, and stays over the movie.
                focus.clearFocus()
                stage.pick(Movies::open)
            }
            Pill("Paste a link", if (pasting) Paint.Pink else Paint.Dark) {
                pasting = !pasting
                pressed = pasting
                if (!pasting) focus.clearFocus()
            }
        }
        AnimatedVisibility(pasting, enter = opens(), exit = closes()) {
            var link by rememberSaveable { mutableStateOf("") }
            val open = { Movies.find(link) }
            val field = remember { FocusRequester() }
            LaunchedEffect(Unit) { if (pressed) field.requestFocus() }
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Field(
                    "A magnet link, or an https:// link to a video",
                    link,
                    "Paste it here",
                    KeyboardOptions(keyboardType = KeyboardType.Uri),
                    done = open,
                    button = {
                        Pill(if (movie.tryingLink) "Trying…" else "Open", Paint.Pink, press = open)
                    },
                    modifier = Modifier.focusRequester(field),
                ) { link = it }
                Words("Only watch what you have the rights to.", 13, Ink.faint)
            }
        }
        // Why the link or file didn't open.
        NoticeLine(movie)
    }
}
