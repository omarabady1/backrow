package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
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
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest

private val Categories = listOf("Home", "Movies", "Shows", "Anime", "My List")
private val PosterWide = 118.dp

/** The first screen: what to carry on with, and the addons' lists. */
@Composable
fun HomeScreen(toTop: Flow<Unit>, openAddons: () -> Unit) {
    val home by Browse.home.collectAsState()
    val movie by Movies.now.collectAsState()
    BackHandler(home.category != "Home") { Browse.show("Home") }
    // Each of them stays where it was scrolled to.
    val lists = Categories.associateWith { key(it) { rememberLazyListState() } }
    LaunchedEffect(toTop) { toTop.collectLatest { lists.getValue(Categories[0]).animateScrollToItem(0) } }
    Lists(home, movie, lists[home.category] ?: lists.getValue(Categories[0]), openAddons)
}

@Composable
private fun Lists(home: Home, movie: Movie, list: LazyListState, openAddons: () -> Unit) = BoxWithConstraints {
    val columns = columns(maxWidth)
    LazyColumn(
        Modifier
            .fillMaxSize()
            .background(Ink.page),
        list,
        contentPadding = PaddingValues(bottom = 28.dp),
    ) {
        item("top", "top") { Top(home) }
        item("update") { Box(Modifier.animateContentSize(settles(TRAVELS)).padding(horizontal = Edge)) { UpdateLine() } }
        if (movie.notice != null) {
            item("notice") { Box(softly().padding(Edge, 8.dp)) { NoticeLine(movie) } }
        }
        if (home.watching.isNotEmpty()) {
            item("watching", "watching") { Box(softly()) { Watching(home.watching) } }
        }
        itemsIndexed(home.myList.chunked(columns), { i, _ -> "my-list $i" }, { _, _ -> "my-list" }) { _, line ->
            MyListLine(line, columns)
        }
        items(home.rows, { it.key }, { "row" }) { Box(softly()) { Shelf(it) } }
        when {
            home.loading -> item("loading") { Note("Loading…", Modifier.rising(0.dp, 400)) }
            home.failed.isNotEmpty() -> item("failed") {
                Note("Couldn't reach ${home.failed.joinToString(" and ")}.", button = "Try again") {
                    Browse.again()
                }
            }
            home.nothing != null && home.category == "My List" -> item("nothing") { Note(home.nothing) }
            home.nothing != null -> item("nothing") {
                Note(home.nothing.orEmpty(), button = "Open addons", press = openAddons)
            }
        }
    }
}

@Composable
fun Note(
    line: String,
    modifier: Modifier = Modifier,
    button: String? = null,
    press: () -> Unit = {},
) = Column(
    modifier.padding(Edge, 18.dp),
    Arrangement.spacedBy(12.dp),
) {
    Words(line, 16)
    if (button != null) Pill(button, Paint.Pink, press = press)
}

/** The name of the app, the lists, and a title to begin with. */
@Composable
private fun Top(home: Home) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val featured = home.featured
    val flight = LocalFlight.current
    val wide = maxWidth > 600.dp
    // On a phone on its side, the name and the button are there without scrolling.
    val short = LocalConfiguration.current.screenHeightDp.dp < SHORT
    val tall = when {
        short -> 290.dp
        wide -> 380.dp
        else -> 460.dp
    }
    // Each of the lists has its own, and they go over into each other.
    val turns: AnimatedContentTransitionScope<*>.() -> ContentTransform = {
        appears(TRAVELS) togetherWith fadesAway(TRAVELS) using null
    }
    AnimatedContent(featured, transitionSpec = turns, contentKey = { it?.card?.id }) {
        if (it != null) Backdrop(it.background, Modifier.height(tall))
    }
    Column(Modifier.windowInsetsPadding(WindowInsets.statusBars)) {
        Row(
            Modifier.padding(Edge, if (short) 4.dp else 8.dp, 8.dp, if (short) 4.dp else 8.dp),
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            Mark()
            Loud("Back Row", 26)
            Box(Modifier.weight(1f)) { if (short) Categories(home, PaddingValues(start = 10.dp)) }
            DownloadsButton()
        }
        if (!short) Categories(home, PaddingValues(horizontal = Edge))
        val clear = when {
            short -> 0.dp
            wide -> 70.dp
            else -> 150.dp
        }
        AnimatedContent(featured, transitionSpec = turns, contentKey = { it?.card?.id }) {
            if (it == null) return@AnimatedContent
            Column(
                Modifier
                    .padding(top = clear)
                    .padding(Edge, 12.dp)
                    .widthIn(max = 520.dp),
                Arrangement.spacedBy(12.dp),
            ) {
                Named(it.card.name, if (it.card.name.length > 22) 34 else 46, most = 3)
                it.description?.let { Words(it, 15, most = 2) }
                Pill("Watch it", Paint.Pink) { flight.open(it.card) }
            }
        }
    }
}

@Composable
private fun Categories(home: Home, edge: PaddingValues) =
    // As close as it takes for all of them to be in sight on most phones.
    Choices(Categories, { it }, { it == home.category }, edge, 12.dp, 6.dp) { Browse.show(it) }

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
            Column(softly().width(230.dp), Arrangement.spacedBy(6.dp)) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .aspectRatio(16f / 9)
                        .clip(Corner)
                        .clickable(role = Role.Button) { Browse.carryOn(one.key) }
                        .semantics { contentDescription = "Carry on with ${one.name}. ${one.line}" },
                ) {
                    Picture(one.picture ?: one.wide, Modifier.fillMaxSize(), or = one.wide) {
                        Named(one.name, 20, Modifier.padding(12.dp), most = 2)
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
            return@Column Note("Couldn't load this list.", button = "Try again") { Browse.more(row.key) }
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
                itemsIndexed(now.titles) { i, card ->
                    Poster(card, Modifier.width(PosterWide), "${row.key} $i")
                }
                if (now.failed) {
                    item { Note("Couldn't load more.", button = "Try again") { Browse.more(row.key) } }
                }
            }
        }
    }
}

/** A title in a list, or a place for one that's on its way. [place] is its own among all lists. */
@Composable
fun Poster(card: Card?, modifier: Modifier, place: String = "") {
    val flight = LocalFlight.current
    val touches = remember { MutableInteractionSource() }
    val held by touches.collectIsPressedAsState()
    val grown by animateFloatAsState(if (held) 1.04f else 1f, settles(COMES), label = "held")
    Column(
        modifier
            .clip(Corner)
            .clickable(touches, LocalIndication.current, card != null, role = Role.Button) {
                card?.let { flight.open(it, place) }
            },
        Arrangement.spacedBy(6.dp),
    ) {
        Box(
            flight.leaves(Modifier, place)
                .fillMaxWidth()
                .aspectRatio(2f / 3)
                .clip(Corner),
        ) {
            Picture(
                card?.poster,
                Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        scaleX = grown
                        scaleY = grown
                    },
            ) {
                // Its name in place of the poster it doesn't have.
                card?.let {
                    BoxWithConstraints(Modifier.padding(10.dp)) {
                        val words = remember(it.name) { it.name.split(' ') }
                        val size = fitting(words, 14, maxWidth, LocalLetters.current.plain, 600)
                        Words(it.name, size, Ink.text, 600, align = TextAlign.Center)
                    }
                }
            }
        }
        Words(card?.name.orEmpty(), 13, Ink.text, 500, oneLine = true)
        Words(card?.year.orEmpty(), 12, Ink.faint, oneLine = true)
    }
}
