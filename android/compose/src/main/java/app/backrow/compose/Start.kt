package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.backrow.phone.MovieView
import app.backrow.phone.Stage

@Composable
fun BackRow(stage: Stage, problem: String) {
    val movie by Movies.now.collectAsState()
    val party by Party.now.collectAsState()
    val assets = LocalContext.current.assets
    CompositionLocalProvider(LocalLetters provides remember { Letters(assets) }) {
        LaunchedEffect(movie.isOpen) { stage.watch(movie.isOpen) }
        val panels = rememberPanels(party.room)
        BackHandler(movie.isOpen || party.room != null) { panels.leave() }
        Box(Modifier.fillMaxSize()) {
            // Always there, so mpv keeps its screen from one movie to the next.
            AndroidView(::MovieView, Modifier.fillMaxSize())
            party.room?.let { panels.Follow(it) }
            if (movie.isOpen) {
                Player(movie, party.room, panels)
            } else {
                Page(movie, party, panels, problem, stage)
            }
            PartyLayer(party, panels) { stage.pick(Movies::open) }
        }
    }
}

/** Before the movie: joining or starting a party, and picking what to play. */
@Composable
private fun Page(
    s: Movie,
    party: PartyNow,
    panels: Panels,
    problem: String,
    stage: Stage,
) = Box(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .safeDrawingPadding(),
    contentAlignment = Alignment.TopCenter,
) {
    Column(
        Modifier
            .verticalScroll(rememberScrollState())
            .padding(20.dp, 28.dp)
            .widthIn(max = 480.dp)
            .fillMaxWidth(),
        Arrangement.spacedBy(18.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Mark()
            Loud("Back Row", 30, Modifier.weight(1f))
            Words("Test version", 14)
        }
        if (problem.isNotEmpty()) Words("The player couldn't start: $problem", 15, Ink.warning)
        NoticeLine(s)
        val room = party.room
        if (room == null) Beginning(party, stage) else WaitingRoom(s, room, panels, stage)
    }
}

/** What went wrong or changed, until it's pressed away. */
@Composable
fun NoticeLine(s: Movie) {
    val notice = s.notice ?: return
    Words(
        notice,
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
private fun Beginning(s: PartyNow, stage: Stage) {
    var name by rememberSaveable { mutableStateOf("") }
    var invite by rememberSaveable { mutableStateOf("") }
    val join = { Party.join(name, invite) }
    Block {
        Loud("Watch together", 30)
        Field("Your name", name, "What friends call you") { name = it }
        Field(
            "Your friend's 8-digit code",
            invite,
            "0000 0000",
            KeyboardOptions(keyboardType = KeyboardType.Number),
            join,
        ) { invite = it }
        WideButton(if (s.entering) "One moment…" else "Join them", Paint.Pink, press = join)
        WideButton("Start a party", Paint.Dark) { Party.start(name) }
    }
    Block {
        Loud("Try it alone", 30)
        OwnMovie("Choose a movie on this phone", stage)
    }
}

@Composable
private fun WaitingRoom(s: Movie, room: Room, panels: Panels, stage: Stage) {
    Block {
        Words("Friends join with this code, on a PC too", 15)
        Loud(room.code ?: "•••• ••••", 52)
    }
    Block {
        Words(if (room.online) "Who's here" else "Connecting…", 15)
        PeopleList(room, panels)
    }
    if (room.hasCompany) {
        Block { ChatPart(panels, Modifier.height(260.dp)) }
    }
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
    WideButton("Leave", Paint.Dark) { panels.leave() }
}
