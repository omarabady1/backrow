package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/** With the chat closed, a new message shows over the movie this long. */
private const val MESSAGE_SHOWS_MS = 3400L

/** What someone else did to the movie shows this long. */
private const val DEED_SHOWS_MS = 4000L

/** How wide the panel at the side is. */
val SIDE_WIDTH = 330.dp

enum class Side { People, Chat }

/** What's asked before something that can't be taken back. */
sealed interface PartyQuestion {
    data object Leave : PartyQuestion
    data object End : PartyQuestion
    data object JoinOther : PartyQuestion
    data class Remove(val person: Person) : PartyQuestion
}

/** What's open of the party, over the movie or before it. */
@Stable
class Panels {
    var side by mutableStateOf<Side?>(null)
    var hostTools by mutableStateOf(false)
    var question by mutableStateOf<PartyQuestion?>(null)

    /** What's being written. It stays when the chat closes. */
    var draft by mutableStateOf("")

    /** A message that just came, while the chat is closed. */
    var heard by mutableStateOf<Said?>(null)

    /** What was just done to the movie. */
    var news by mutableStateOf<Deed?>(null)

    /** How much of the screen the panel at the side takes, while it comes and goes too. */
    @Composable
    fun takes(): Dp {
        val seconds = if (side == null) GOES_GENTLY else GENTLY
        val now by animateDpAsState(if (side == null) 0.dp else SIDE_WIDTH, settles(seconds), label = "side")
        // A spring may end a hair under it.
        return now.coerceAtLeast(0.dp)
    }

    private var readTo by mutableLongStateOf(-1)
    private var heardTo = -1L
    private var toldOf: Long? = null

    /** Leaves, or asks first when friends are here. */
    fun leave() {
        if (Party.now.value.room?.hasCompany == true) question = PartyQuestion.Leave else Movies.leave()
    }

    /** Whether someone wrote something that hasn't been on screen. */
    fun hasUnread(room: Room, chat: List<Said>) =
        side != Side.Chat && chat.any { it.id > readTo && it.who != room.me?.id }

    /** Shows what comes in for a moment. */
    @Composable
    fun Follow(room: Room) {
        val chat by Chat.now.collectAsState()
        val newest = chat.lastOrNull()
        val reads = side == Side.Chat
        LaunchedEffect(newest?.id, reads, room.online) {
            heard = null
            if (!room.online) return@LaunchedEffect
            val last = newest?.id ?: 0
            // What was said before this person came isn't news.
            val isNews = heardTo in 0..<last
            heardTo = last
            if (reads || readTo < 0) readTo = last
            if (isNews && !reads && newest?.who != room.me?.id) {
                heard = newest
                delay(MESSAGE_SHOWS_MS)
                heard = null
            }
        }
        LaunchedEffect(room.deed?.number) {
            val before = toldOf
            toldOf = room.deed?.number
            news = room.deed.takeIf { before != null && room.hasCompany }
            delay(DEED_SHOWS_MS)
            news = null
        }
    }
}

/** The panels of the room that's open, new ones for each. */
@Composable
fun rememberPanels(room: Room?): Panels = remember(room?.id) { Panels() }

/** The questions, tools and goodbyes, over everything else. */
@Composable
fun PartyLayer(party: PartyNow, panels: Panels, pickFile: () -> Unit) {
    val room = party.room
    BackHandler(panels.side != null) { panels.side = null }
    Comes(Unit.takeIf { room != null && panels.hostTools }) { HostTools(panels, pickFile) }
    Comes(panels.question) { QuestionCard(it, room) { panels.question = null } }
    Comes(party.invited?.takeIf { it.asks }) {
        QuestionCard(PartyQuestion.JoinOther, room, Party::forgetInvited)
    }
    Comes(party.closed) { Goodbye(it) }
}

/** Narrower than this, the bar over the movie hasn't room for everything. */
private const val SMALL_BAR = 720

/** The party's own buttons over the movie. */
@Composable
fun PartyButtons(room: Room, panels: Panels) {
    val chat by Chat.now.collectAsState()
    if (!room.hasCompany) Invite(room)
    // Alone on a small phone, the invite takes the room of the one seat. The list is beside the chat.
    val small = LocalConfiguration.current.screenWidthDp < SMALL_BAR
    if (room.hasCompany || !small) Faces(room) { panels.side = Side.People }
    if (room.host) {
        RoundButton(Icon.SETTINGS, "Host tools", 48.dp, 24.dp) { panels.hostTools = true }
    }
    Box {
        val unread = panels.hasUnread(room, chat)
        RoundButton(Icon.CHAT, if (unread) "Chat, new messages" else "Chat", 48.dp, 24.dp) {
            panels.side = Side.Chat
        }
        Ticked(unread, Modifier.align(Alignment.TopEnd).padding(8.dp)) {
            Box(
                Modifier
                    .size(10.dp)
                    .clip(CircleShape)
                    .background(Ink.accent),
            )
        }
    }
}

/** A phone this low, held sideways, has little room between the bars over the movie. */
private const val LOW = 400

@Composable
fun isLow() = LocalConfiguration.current.screenHeightDp < LOW

/** Who did what to the movie, in poster letters: for a moment, or as long as a pause lasts. */
@Composable
fun News(room: Room, panels: Panels) {
    val stays = room.deed.takeIf { room.hasCompany && it?.lasts == true }
    // The one it waits for is said in the middle already.
    val now = (panels.news ?: stays).takeIf { room.waits == null }
    Comes(now, enter = appears(), exit = fadesAway()) {
        // On a low phone it ends before the play button, which is lower only beside the panel.
        val most = if (isLow() && panels.side == null) 0.36f else 1f
        Loud(it.line, if (isLow()) 22 else 26, Modifier.fillMaxWidth(most), most = 1)
    }
}

/** What the party has over the movie, besides the controls. */
@Composable
fun BoxScope.PartyOver(room: Room, panels: Panels, controls: Boolean) {
    // With the controls, it's under the movie's title.
    Comes(panels.news?.takeIf { !controls }, enter = appears(), exit = fadesAway()) {
        Loud(it.line, 26, Modifier.safeDrawingPadding().padding(24.dp, 16.dp))
    }
    Comes(
        panels.heard,
        Modifier
            .align(Alignment.TopEnd)
            .safeDrawingPadding()
            .padding(end = 24.dp + panels.takes(), top = 72.dp),
        rises(24.dp, GENTLY),
        sinks(24.dp, GOES_GENTLY),
    ) { said ->
        Heard(said) { panels.side = Side.Chat }
    }
    Comes(panels.side, Modifier.align(Alignment.TopEnd), FromTheSide, ToTheSide) {
        SidePanel(it, room, panels)
    }
}

/** The people or the chat, at the side of the movie. The rest of the screen is still the movie's. */
@Composable
private fun SidePanel(side: Side, room: Room, panels: Panels) {
    val typing = isTyping()
    Column(
        Modifier
            .safeDrawingPadding()
            .padding(end = 12.dp, top = 10.dp, bottom = 10.dp)
            .width(SIDE_WIDTH)
            .fillMaxHeight()
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.page.copy(alpha = 0.93f))
            // The movie under it isn't there to press.
            .clickable(remember { MutableInteractionSource() }, indication = null) {}
            .padding(14.dp, 8.dp),
    ) {
        // The keyboard leaves room for little more than the last messages.
        if (!typing) SideHead(room, side, panels)
        when (side) {
            Side.People -> Column(
                Modifier
                    .weight(1f)
                    .verticalScroll(rememberScrollState()),
            ) {
                PeopleList(room, panels)
                Words(
                    if (room.hasCompany) {
                        "There's room for more. The code or the link lets them in."
                    } else {
                        "Just you so far. Send friends the code to fill the row."
                    },
                    14,
                    modifier = Modifier.padding(vertical = 8.dp),
                )
                Invite(room)
            }
            Side.Chat -> ChatPart(room, panels, Modifier.weight(1f))
        }
    }
}

@Composable
private fun SideHead(room: Room, side: Side, panels: Panels) = Row(
    Modifier
        .fillMaxWidth()
        .padding(bottom = 6.dp),
    Arrangement.spacedBy(6.dp),
    Alignment.CenterVertically,
) {
    @Composable
    fun Tab(label: String, to: Side) = Box(
        Modifier
            .height(44.dp)
            .clip(Corner)
            .background(changing(if (side == to) Ink.raised else Ink.raised.copy(alpha = 0f)))
            .clickable(role = Role.Tab) { panels.side = to }
            .semantics { selected = side == to }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) { Words(label, 15, changing(if (side == to) Ink.text else Ink.muted), 700) }
    Tab("Chat", Side.Chat)
    Tab("${room.here} here", Side.People)
    Spacer(Modifier.weight(1f))
    RoundButton(Icon.CLOSE, "Close", 44.dp, 20.dp) { panels.side = null }
}
