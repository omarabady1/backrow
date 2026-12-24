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
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage

private val Categories = listOf("Home", "Movies", "Shows", "Anime")
private val PosterWide = 118.dp

/** The first screen: what to carry on with, and the addons' lists. */
@Composable
fun HomeScreen(stage: Stage, openAddons: () -> Unit) {
    val home by Browse.home.collectAsState()
    val movie by Movies.now.collectAsState()
    BackHandler(home.category != "Home") { Browse.show("Home") }
    // Each of the four stays where it was scrolled to.
    rememberSaveableStateHolder().SaveableStateProvider(home.category) {
        Lists(home, movie, stage, openAddons)
    }
}

@Composable
private fun Lists(home: Home, movie: Movie, stage: Stage, openAddons: () -> Unit) {
    LazyColumn(
        Modifier
            .fillMaxSize()
            .background(Ink.page),
        contentPadding = PaddingValues(bottom = 28.dp),
    ) {
        item("top", "top") { Top(home) }
        item("update") { Box(Modifier.padding(horizontal = Edge)) { UpdateLine() } }
        if (movie.notice != null) {
            item("notice") { Box(Modifier.padding(Edge, 8.dp)) { NoticeLine(movie) } }
        }
        if (home.watching.isNotEmpty()) {
            item("watching", "watching") { Watching(home.watching) }
        }
        if (home.category == "Home") item("own") { OwnMovie(stage, movie) }
        items(home.rows, { it.key }, { "row" }) { Shelf(it) }
        when {
            home.loading -> item("loading") { Note("Loading…") }
            home.failed.isNotEmpty() -> item("failed") {
                Note("Couldn't reach ${home.failed.joinToString(" and ")}.", "Try again") {
                    Browse.again()
                }
            }
            home.nothing != null -> item("nothing") {
                Note(home.nothing.orEmpty(), "Open addons", openAddons)
            }
        }
    }
}

@Composable
fun Note(line: String, button: String? = null, press: () -> Unit = {}) = Column(
    Modifier.padding(Edge, 18.dp),
    Arrangement.spacedBy(12.dp),
) {
    Words(line, 16)
    if (button != null) Pill(button, Paint.Pink, press = press)
}

/** The name of the app, the four lists, and a title to begin with. */
@Composable
private fun Top(home: Home) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val featured = home.featured
    val wide = maxWidth > 600.dp
    val tall = if (wide) 380.dp else 460.dp
    if (featured != null) {
        Backdrop(featured.background, Modifier.height(tall))
    }
    Column(Modifier.windowInsetsPadding(WindowInsets.statusBars)) {
        Row(
            Modifier.padding(Edge, 14.dp),
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            Mark()
            Loud("Back Row", 26)
        }
        Choices(Categories, { it }, { it == home.category }, PaddingValues(horizontal = Edge)) {
            Browse.show(it)
        }
        if (featured == null) return@Column
        Spacer(Modifier.height(if (wide) 70.dp else 150.dp))
        Column(
            Modifier
                .padding(Edge, 12.dp)
                .widthIn(max = 520.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            Loud(featured.card.name, if (featured.card.name.length > 22) 34 else 46, most = 3)
            featured.description?.let { Words(it, 15, most = 2) }
            Pill("Watch it", Paint.Pink) { Browse.open(featured.card) }
        }
    }
}

/** A wide picture that goes over into the page. */
@Composable
fun Backdrop(address: String?, modifier: Modifier) = Box(modifier.fillMaxWidth()) {
    Picture(address, Modifier.fillMaxSize(), Alignment.TopCenter, Ink.page)
    Box(
        Modifier
            .fillMaxSize()
            .background(
                Brush.verticalGradient(
                    0f to Ink.page.copy(alpha = 0.7f),
                    0.35f to Ink.page.copy(alpha = 0.2f),
                    1f to Ink.page,
                ),
            ),
    )
}

@Composable
private fun Heading(line: String, about: String? = null) = Row(
    Modifier.padding(Edge, 10.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    Words(line, 19, Ink.text, 700)
    about?.let { Words(it, 13, Ink.faint) }
}

/** What was started and not finished. */
@Composable
private fun Watching(all: List<Started>) = Column(Modifier.padding(top = 10.dp)) {
    Heading("Continue watching")
    LazyRow(
        contentPadding = PaddingValues(horizontal = Edge),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(all, { it.key }) { one ->
            Column(Modifier.width(230.dp), Arrangement.spacedBy(6.dp)) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .aspectRatio(16f / 9)
                        .clip(Corner)
                        .clickable(role = Role.Button) { Browse.carryOn(one.key) }
                        .semantics { contentDescription = "Carry on with ${one.name}. ${one.line}" },
                ) {
                    Picture(one.picture ?: one.wide, Modifier.fillMaxSize(), or = one.wide) {
                        Loud(one.name, 20, Modifier.padding(12.dp), most = 2)
                    }
                    RoundButton(
                        Icon.CLOSE,
                        "Remove ${one.name} from this row",
                        44.dp,
                        18.dp,
                        modifier = Modifier.align(Alignment.TopEnd),
                    ) { Browse.forget(one.key) }
                    one.part?.let {
                        Box(
                            Modifier
                                .align(Alignment.BottomStart)
                                .fillMaxWidth()
                                .height(4.dp)
                                .background(Color.White.copy(alpha = 0.3f)),
                        ) {
                            Box(
                                Modifier
                                    .fillMaxWidth(it)
                                    .fillMaxHeight()
                                    .background(Ink.accent),
                            )
                        }
                    }
                }
                Words(one.name, 15, Ink.text, 600, oneLine = true)
                Words(one.line, 13, oneLine = true)
            }
        }
    }
}

/** The ways to a movie that isn't in any list. */
@Composable
private fun OwnMovie(stage: Stage, movie: Movie) {
    var pasting by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.padding(Edge, 16.dp), Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Pill("Open a file") { stage.pick(Movies::open) }
            Pill("Paste a link", if (pasting) Paint.Pink else Paint.Dark) { pasting = !pasting }
        }
        if (pasting) {
            var link by rememberSaveable { mutableStateOf("") }
            val open = { Movies.find(link) }
            Field(
                "A magnet link, or an https:// link to a video",
                link,
                "Paste it here",
                KeyboardOptions(keyboardType = KeyboardType.Uri),
                done = open,
                button = {
                    Pill(if (movie.tryingLink) "Trying…" else "Open", Paint.Pink, press = open)
                },
            ) { link = it }
            Words("Only watch what you have the rights to.", 13, Ink.faint)
        }
    }
}

/** A row of posters. It loads when it nears the screen, and brings more as it's scrolled. */
@Composable
private fun Shelf(row: Row) {
    val titles by Browse.titles(row.key).collectAsState()
    val now = titles
    LaunchedEffect(row.key) { if (now == null) Browse.more(row.key) }
    if (now?.empty == true) return
    val list = rememberLazyListState()
    LaunchedEffect(row.key, now?.titles?.size) {
        snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
            .collect { if (now != null && it > 0) Browse.rowShows(row.key, it) }
    }
    Column(Modifier.padding(top = 10.dp)) {
        Heading(row.title, row.addon)
        if (now?.failed == true && now.titles.isEmpty()) {
            return@Column Note("Couldn't load this list.", "Try again") { Browse.more(row.key) }
        }
        LazyRow(
            state = list,
            contentPadding = PaddingValues(horizontal = Edge),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (now == null || now.titles.isEmpty()) {
                items(6) { Poster(null, Modifier.width(PosterWide)) }
            } else {
                // An addon can list a title twice.
                itemsIndexed(now.titles) { _, card -> Poster(card, Modifier.width(PosterWide)) }
                if (now.failed) {
                    item { Note("Couldn't load more.", "Try again") { Browse.more(row.key) } }
                }
            }
        }
    }
}

/** A title in a list, or a place for one that's on its way. */
@Composable
fun Poster(card: Card?, modifier: Modifier) = Column(
    modifier
        .clip(Corner)
        .let {
            if (card == null) it else it.clickable(role = Role.Button) { Browse.open(card) }
        },
    Arrangement.spacedBy(6.dp),
) {
    Picture(
        card?.poster,
        Modifier
            .fillMaxWidth()
            .aspectRatio(2f / 3)
            .clip(Corner),
    ) {
        // Its name in place of the poster it doesn't have.
        card?.let { Words(it.name, 14, Ink.text, 600, Modifier.padding(10.dp), align = TextAlign.Center) }
    }
    Words(card?.name.orEmpty(), 13, Ink.text, 500, oneLine = true)
    Words(card?.year.orEmpty(), 12, Ink.faint, oneLine = true)
}
