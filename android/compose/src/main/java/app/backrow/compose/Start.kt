package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.backrow.phone.MovieView
import app.backrow.phone.Stage
import kotlinx.coroutines.flow.MutableSharedFlow

/** The words under a tab have to be short for all of them to fit. [says] is the whole of it. */
private enum class Tab(val label: String, val icon: String, val says: String = label) {
    Home("Home", Icon.HOME),
    Search("Search", Icon.SEARCH),
    MyList("My List", Icon.LIST),
    Join("Join", Icon.PEOPLE, "Join a party"),
    Addons("Addons", Icon.ADDONS),
    Settings("Settings", Icon.SETTINGS),
}

@Composable
fun BackRow(stage: Stage, floating: Floating, problem: String) {
    val movie by Movies.now.collectAsState()
    val party by Party.now.collectAsState()
    val sources by Sources.now.collectAsState()
    val assets = LocalContext.current.assets
    // Where every list was scrolled to outlives the movie.
    val places = rememberSaveableStateHolder()
    var tab by rememberSaveable { mutableStateOf(Tab.Home) }
    var joining by rememberSaveable { mutableStateOf(false) }
    // When Android closes the app in the middle of a movie, it opens at Home the next time, where
    // the movie is the first thing to carry on with.
    var watching by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) { if (watching && !movie.isOpen) tab = Tab.Home }
    LaunchedEffect(movie.isOpen) { watching = movie.isOpen }
    // Someone new says their name first, on the ticket.
    LaunchedEffect(party.invited?.link) {
        if (party.invited?.asks != false) return@LaunchedEffect
        Browse.close()
        Addons.close()
        Sources.close()
        joining = true
    }
    CompositionLocalProvider(LocalLetters provides remember { Letters(assets) }) {
        // Turning the phone for the movie would hide how the ticket is torn, so that comes first.
        val watches = movie.isOpen && !joining
        LaunchedEffect(watches) { stage.watch(watches) }
        LaunchedEffect(movie.isOpen, movie.title, movie.playing) {
            stage.hear(movie.title?.takeIf { movie.isOpen }, movie.playing)
        }
        // Paused alone with nothing left to download, the phone may turn its screen off as usual.
        val download by Movies.download.collectAsState()
        val goesOn = movie.playing || !movie.loaded || download?.run { !done && !paused } == true
        val awake = movie.isOpen && (goesOn || party.room?.hasCompany == true)
        LaunchedEffect(awake) { stage.awake(awake) }
        floating.Follow(movie, party.room)
        FillFollows(movie)
        val panels = rememberPanels(party.room)
        BackHandler(movie.isOpen || party.room != null) { panels.leave() }
        Box(Modifier.fillMaxSize()) {
            // Always there, so mpv keeps its screen from one movie to the next.
            var screen by remember { mutableStateOf<MovieView?>(null) }
            AndroidView({ MovieView(it).also { screen = it } }, Modifier.fillMaxSize())
            LaunchedEffect(movie.loaded) { if (movie.loaded) screen?.drawAgain() }
            // Its first picture may come while the phone still turns, and would be drawn out of
            // shape. So it's dark until the movie is open, and then the movie fades in.
            AnimatedVisibility(
                movie.isOpen && !movie.loaded,
                enter = EnterTransition.None,
                exit = fadesAway(GENTLY),
            ) { Box(Modifier.fillMaxSize().background(Color.Black)) }
            val room = party.room
            room?.let { panels.Follow(it) }
            // The rest is for the whole window, and is as it was when that's back.
            val floats by Floating.now.collectAsState()
            if (floats) {
                FloatingWords(movie, party)
                return@Box
            }
            when {
                movie.isOpen -> Player(movie, room, panels, stage)
                room != null -> WaitingRoom(movie, room, panels, stage)
            }
            // It fades away over the movie, and comes back over it.
            AnimatedVisibility(
                !movie.isOpen && room == null,
                enter = appears(GENTLY),
                exit = fadesAway(GOES_GENTLY),
            ) {
                places.SaveableStateProvider("browsing") {
                    Browsing(tab, problem, stage) { if (it == Tab.Join) joining = true else tab = it }
                }
            }
            if (joining) JoinOver(isIn = party.room?.online == true) { joining = false }
            PartyLayer(party, panels) { stage.pick(Movies::open) }
            val panel by Browse.panel.collectAsState()
            ComesOver(panel) { EpisodePanel(it) }
            ComesOver(sources) { SourcesOver(it, stage, Addons::open) }
            Questions(movie)
        }
    }
}

/** Everything there is while no movie or party is open. */
@Composable
private fun Browsing(tab: Tab, problem: String, stage: Stage, show: (Tab) -> Unit) {
    SharedTransitionLayout { Titles(tab, problem, stage, show) }
    // Over a poster that's still on its way.
    val downloads by Downloads.isOpen.collectAsState()
    ComesOver(Unit.takeIf { downloads }) { DownloadsScreen() }
    val addons by Addons.now.collectAsState()
    ComesOver(addons) { AddonsScreen(it) }
}

/** The tabs' pages, and a title's page over them. */
@Composable
private fun SharedTransitionScope.Titles(
    tab: Tab,
    problem: String,
    stage: Stage,
    show: (Tab) -> Unit,
) {
    val later = rememberCoroutineScope()
    val flight = remember { Flight(this, later) }
    val title by Browse.title.collectAsState()
    // Before the posters and the page look at it.
    flight.isOpen = title != null
    CompositionLocalProvider(LocalFlight provides flight) {
        Box(
            Modifier
                .fillMaxSize()
                .background(Ink.page)
                .imePadding()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
        ) {
            Pages(tab, problem, stage, show)
            // It leaves the way it came: down, while the cover goes back to its row.
            ComesOver(title, enter = appears(), exit = sinks(90.dp)) {
                key(it.id) { TitleScreen(it, stage) }
            }
        }
    }
}

/** The tabs, and the page of the one that's picked. */
@Composable
private fun Pages(tab: Tab, problem: String, stage: Stage, show: (Tab) -> Unit) {
    val title by Browse.title.collectAsState()
    val tabs = rememberSaveableStateHolder()
    val toTop = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    BackHandler(tab != Tab.Home) { show(Tab.Home) }
    val focus = LocalFocusManager.current
    // The search's keyboard doesn't stay over what was found.
    LaunchedEffect(title != null) { if (title != null) focus.clearFocus() }
    val flight = LocalFlight.current
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val hasTabs = !typing
    Column(Modifier.fillMaxSize()) {
        // The tabs keep clear of the phone's own bar, so what's above them needn't.
        val below = if (hasTabs) WindowInsets.navigationBars else WindowInsets(0)
        Box(
            Modifier
                .weight(1f)
                .onGloballyPositioned { flight.floor = it.boundsInRoot().bottom }
                .consumeWindowInsets(below),
        ) {
            val comes = when (tab) {
                Tab.Settings -> rises(48.dp)
                else -> appears()
            }
            AnimatedContent(tab, transitionSpec = { comes togetherWith fadesAway() using null }) {
                tabs.SaveableStateProvider(it) {
                    when (it) {
                        Tab.Search -> SearchScreen(stage)
                        Tab.MyList -> MyListScreen()
                        Tab.Settings -> SettingsScreen(stage.folder)
                        else -> HomeScreen(toTop, Addons::open)
                    }
                }
            }
        }
        if (problem.isNotEmpty()) Note("The player couldn't start: $problem")
        if (hasTabs) {
            Tabs(tab) {
                when (it) {
                    // These come over whatever is there.
                    Tab.Addons -> Addons.open()
                    // Pressed again, it goes back to the first list, and up to where that begins.
                    Tab.Home -> if (tab == it) {
                        Browse.show("Home")
                        toTop.tryEmit(Unit)
                    } else {
                        show(it)
                    }
                    else -> show(it)
                }
            }
        }
    }
    val asks by stage.folder.needsPermission.collectAsState()
    Comes(Unit.takeIf { asks }) {
        Ask(
            "Let BackRow save there?",
            "Android keeps apps out of that folder. On the next screen, turn on access to files for " +
                "BackRow, and then come back.",
            "Open the phone's settings",
            "Not now",
            stage.folder::forget,
            accept = stage.folder::allow,
        )
    }
}

@Composable
private fun Tabs(now: Tab, pick: (Tab) -> Unit) = BoxWithConstraints(
    Modifier
        .fillMaxWidth()
        .background(Ink.waiting)
        .navigationBarsPadding()
        .height(62.dp),
) {
    val room = maxWidth / Tab.entries.size - 4.dp
    val size = fitting(TabLabels, 11, room, LocalLetters.current.plain, 600)
    Row {
        for (tab in Tab.entries) {
            val color = changing(if (tab == now) Ink.text else Ink.faint)
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .selectable(tab == now, role = Role.Tab) { pick(tab) }
                    .semantics { contentDescription = tab.says },
                Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                Drawing(tab.icon, 24.dp, color)
                Words(tab.label, size, color, 600, Modifier.clearAndSetSemantics {}, oneLine = true)
            }
        }
    }
}

private val TabLabels = Tab.entries.map { it.label }

/** What the app has to know before it goes on, over whatever is open. */
@Composable
private fun Questions(movie: Movie) {
    val home by Browse.home.collectAsState()
    val settings by Settings.now.collectAsState()
    val download by Movies.download.collectAsState()
    var waits by remember(movie.title) { mutableStateOf(false) }
    val data = download?.waitsForWifi
    val torrent = movie.torrent
    val ended = settings.ended
    val deleting by Downloads.deleting.collectAsState()
    val deletion = deleting
    val question: (@Composable () -> Unit)? = when {
        deletion != null -> asking { DeletionCard(deletion) }
        data != null && !waits -> asking {
            Ask(
                "Use mobile data?",
                "You're not on Wi-Fi, and $data of this movie still has to be downloaded.",
                "Download it now",
                "Wait for Wi-Fi",
                { waits = true },
                accept = Movies::allowDownload,
            )
        }
        torrent != null -> asking { TorrentCard(torrent) }
        home.startAgain != null -> asking {
            Ask(
                "Start it again?",
                "The party for ${home.startAgain} has ended. Only start it again if you have the " +
                    "rights to share and watch it.",
                "I have the rights. Start it",
                "Not now",
                { Browse.answer(false) },
            ) { Browse.answer(true) }
        }
        ended != null && !movie.isOpen -> asking {
            Ask(
                "Keep this movie?",
                "${ended.name} · ${ended.line}. You can also decide later, in Downloads.",
                "Keep it",
                "Decide later",
                Settings::forgetEnded,
                "Delete it now" to {
                    Settings.delete(ended.id)
                    Settings.forgetEnded()
                },
            ) { Settings.keep(ended.id) }
        }
        else -> null
    }
    Comes(question) { it() }
}

private fun asking(card: @Composable () -> Unit) = card

/** A torrent that's being opened: finding people who have it, and then which video of it to play. */
@Composable
private fun TorrentCard(torrent: PastedTorrent) = Over(Movies::forgetTorrent) {
    Named(torrent.name, 24, most = 3)
    val videos = torrent.videos
    when {
        videos == null -> Words("Finding people sharing it…", 16)
        videos.isEmpty() -> Words("There's no movie in it that BackRow can play.", 16)
        else -> for (video in videos) {
            WideButton("${video.name} · ${video.size}", Paint.Dark) { Movies.playTorrent(video.index) }
        }
    }
    WideButton("Cancel", Paint.Dark, press = Movies::forgetTorrent)
}

/** What went wrong or changed, until it's pressed away. */
@Composable
fun NoticeLine(s: Movie) = Comes(s.notice, enter = opens(), exit = closes()) {
    Words(
        it,
        15,
        Ink.warning,
        500,
        Modifier
            .clip(Corner)
            .background(Ink.raised)
            .clickable { Movies.forgetNotice() }
            .padding(14.dp, 10.dp),
    )
}

/** The way to a movie that's on the phone. */
@Composable
private fun OwnMovie(label: String, stage: Stage) =
    WideButton(label, Paint.Red) { stage.pick(Movies::open) }

@Composable
private fun WaitingRoom(s: Movie, room: Room, panels: Panels, stage: Stage) = Column(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .rising(48.dp)
        .safeDrawingPadding()
        .verticalScroll(rememberScrollState())
        .padding(Edge, 28.dp)
        // In the middle of a wide screen.
        .wrapContentWidth()
        .widthIn(max = 560.dp),
    Arrangement.spacedBy(14.dp),
) {
    NoticeLine(s)
    if (room.people.isEmpty()) {
        Block {
            Loud("Finding your seat", 30)
            Words("Connecting to the party…", 16)
        }
        WideButton("Leave", Paint.Dark) { panels.leave() }
        return@Column
    }
    // First, since everyone waits for it.
    Block {
        if (s.needsFile != null) {
            Loud("Open your copy", 30)
            Words(s.needsFile, 16)
            Words(
                "A movie file isn't sent to anyone. " +
                    "Everyone opens a copy of their own.",
                15,
            )
            OwnMovie("Choose it on this phone", stage)
        } else if (room.host) {
            var link by rememberSaveable { mutableStateOf("") }
            Loud("Pick the movie", 30)
            OwnMovie("Choose a movie on this phone", stage)
            Field(
                "Or paste a link to the file",
                link,
                "https://…",
                KeyboardOptions(keyboardType = KeyboardType.Uri),
                button = {
                    WideButton("Open", Paint.Pink, Modifier) { Movies.find(link) }
                },
            ) { link = it }
        } else {
            Words("Waiting for the host to pick a movie.", 16)
        }
    }
    Block {
        Words("Friends join with this code, on a PC too", 15)
        Loud(room.code ?: "•••• ••••", 52)
        Invite(room, spelled = false)
    }
    Block {
        Words(if (room.online) "Who's here" else "Connecting again…", 15)
        PeopleList(room, panels)
    }
    if (room.hasCompany) {
        Block { ChatPart(room, panels, Modifier.height(260.dp)) }
    }
    WideButton("Leave", Paint.Dark) { panels.leave() }
}
