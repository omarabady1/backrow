package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject

data class Person(
    val id: String,
    val name: String,
    val me: Boolean,
    val host: Boolean,
    /** Connected. The room keeps the seat of someone who was cut off for a while. */
    val here: Boolean,
    /** Pressed play since the movie stopped. */
    val ready: Boolean,
    /** How they're doing, in a word or two. */
    val state: String,
    /** The room waits for them. */
    val holdsUp: Boolean,
    /** How their download is doing, or whose copy they watch. */
    val detail: String?,
)

/** What was last done to the movie, and by whom. */
data class Deed(
    val number: Long,
    val line: String,
    /** It's still so, as with a pause. Others are only news for a moment. */
    val lasts: Boolean,
)

/** Who the movie waits for, and why. [remove] is someone who may not come back. */
data class Waits(val title: String, val why: String, val remove: String?)

/** How a party ended for this person. */
data class Closed(val reason: String, val movie: String?, val people: Int, val messages: Int)

data class Room(
    val id: String,
    /** The digits friends type, once the room server gave them. */
    val code: String?,
    /** The room server gave none, so there's only the link. */
    val hasNoCode: Boolean,
    /** The invite link, which opens the room on the website or in the app on a PC. */
    val link: String,
    val online: Boolean,
    val host: Boolean,
    val people: List<Person>,
    /** Stopped, and goes on once everyone has pressed play. */
    val asksEveryone: Boolean,
    /** The movie waits, and goes on by itself. */
    val waits: Waits?,
    val canRemove: Boolean,
    val deed: Deed?,
    val driftMs: Int?,
) {
    val me get() = people.find { it.me }
    val here get() = people.count { it.here }
    val hasCompany get() = people.size > 1
}

/**
 * An invite link that was opened outside the app. Either the person is asked whether to leave the
 * friends who are here for it, or it goes on the ticket, for someone new to add their name.
 */
data class Invited(
    val link: String,
    val asks: Boolean,
    /** What the ticket shows for it, once the room server has said. */
    val code: String?,
    /** There's none to be had, but the link still works. */
    val hasNoCode: Boolean,
)

/** The room, as `view/party.rs` has it. */
data class PartyNow(
    /** The person's name for friends, as they last gave it. */
    val name: String = "",
    /** Asking the room server for a room, or which one a code is for. */
    val entering: Boolean = false,
    val room: Room? = null,
    val closed: Closed? = null,
    val invited: Invited? = null,
)

object Party {
    private val area = Area("party") { json ->
        PartyNow(
            name = json?.getString("name").orEmpty(),
            entering = json?.getBoolean("entering") == true,
            room = json?.optJSONObject("room")?.let(::readRoom),
            closed = json?.optJSONObject("closed")?.run {
                Closed(getString("reason"), text("movie"), getInt("people"), getInt("messages"))
            },
            invited = json?.optJSONObject("invited")?.run {
                val hasNoCode = getBoolean("has_no_code")
                Invited(getString("link"), getBoolean("asks"), text("code"), hasNoCode)
            },
        )
    }
    val now = area.now

    fun start(name: String) = area.send("start", "name" to name)
    fun join(name: String, invite: String) = area.send("join", "name" to name, "invite" to invite)

    /** An invite link was opened outside the app. */
    fun invited(link: String) = area.send("invited", "link" to link)

    /** An invite link was pasted on the ticket. */
    fun pasteLink(link: String) = area.send("pasteLink", "link" to link)
    fun joinInvited() = area.send("joinInvited")
    fun forgetInvited() = area.send("forgetInvited")
    fun notReady() = area.send("notReady")

    /** Back to the start, for everyone. */
    fun stop() = area.send("stop")
    fun remove(id: String) = area.send("remove", "id" to id)
    fun end() = area.send("end")
    fun forgetClosed() = area.send("forgetClosed")

    private fun readRoom(room: JSONObject) = Room(
        id = room.getString("id"),
        code = room.text("code"),
        hasNoCode = room.getBoolean("has_no_code"),
        link = room.getString("link"),
        online = room.getBoolean("online"),
        host = room.getBoolean("host"),
        people = room.list("people") {
            Person(
                id = it.getString("id"),
                name = it.getString("name"),
                me = it.getBoolean("me"),
                host = it.getBoolean("host"),
                here = it.getBoolean("here"),
                ready = it.getBoolean("ready"),
                state = it.getString("state"),
                holdsUp = it.getBoolean("holds_up"),
                detail = it.text("detail"),
            )
        },
        asksEveryone = room.getBoolean("asks_everyone"),
        waits = room.optJSONObject("waits")?.run {
            Waits(getString("title"), getString("why"), text("remove"))
        },
        canRemove = room.getBoolean("can_remove"),
        deed = room.optJSONObject("deed")?.run {
            Deed(getLong("number"), getString("line"), getBoolean("lasts"))
        },
        driftMs = room.int("drift_ms"),
    )
}

/** Wide enough for the ticket's stub to be beside its main part, on a phone that's held so. */
private const val SideBySide = 520

/** With letters this much larger than usual, the button goes under the code. */
private const val LARGE_LETTERS = 1.2f

/** The narrowest place the ticket is made for, and the same with its stub beside it. */
private val TallTicket = 360.dp
private val WideTicket = 740.dp

/**
 * Joining friends: a ticket over the page, which their code and your name go on. Once this person
 * [isIn], it's torn, over whatever is there by then.
 */
@Composable
fun JoinOver(isIn: Boolean, close: () -> Unit) {
    val opening = rememberOpening()
    LaunchedEffect(isIn) {
        if (!isIn) return@LaunchedEffect
        opening.tear()
        Party.forgetInvited()
        close()
    }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val leave: () -> Unit = {
        focus.clearFocus()
        // What was wrong with a code isn't about the page.
        if (Movies.now.value.notice != null) Movies.forgetNotice()
        scope.launch {
            opening.leave()
            Party.forgetInvited()
            close()
        }
    }
    LaunchedEffect(Unit) { if (Movies.now.value.notice != null) Movies.forgetNotice() }
    BackHandler(!isIn, leave)
    val phone = LocalConfiguration.current
    val isSideways = phone.screenWidthDp > phone.screenHeightDp
    // The movie turns the phone, and the torn ticket doesn't change its shape for that.
    val beside = remember(isIn, phone.takeIf { !isIn }) {
        isSideways && phone.screenWidthDp >= SideBySide
    }
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .drawBehind { drawRect(Ink.night, alpha = 0.8f * opening.dimmed) }
            .then(if (isIn) Modifier else Modifier.solid(leave))
            .imePadding(),
    ) {
        // Smaller where there's no room for it, rather than cut short.
        val size = (maxWidth / if (beside) WideTicket else TallTicket).coerceAtMost(1f)
        val density = LocalDensity.current
        val smaller = Density(density.density * size, density.fontScale)
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .heightIn(min = maxHeight)
                .fillMaxWidth()
                .safeDrawingPadding()
                .padding(16.dp, if (beside) 14.dp else 24.dp),
            Arrangement.spacedBy(32.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            // The same way round in every language, since the rest of the app is.
            CompositionLocalProvider(
                LocalLayoutDirection provides LayoutDirection.Ltr,
                LocalDensity provides smaller,
            ) {
                Box(Modifier.onPlaced { opening.top = it.positionInRoot().y }) {
                    Ticket(beside, opening)
                }
            }
            if (!beside) {
                RoundButton(
                    Icon.CLOSE,
                    "Close",
                    52.dp,
                    22.dp,
                    Ink.raised,
                    modifier = Modifier.graphicsLayer { alpha = opening.dimmed },
                    press = leave,
                )
            }
        }
    }
}

@Composable
private fun Ticket(beside: Boolean, opening: Opening) {
    val party by Party.now.collectAsState()
    val movie by Movies.now.collectAsState()
    var name by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        mutableStateOf(TextFieldValue(party.name))
    }
    var code by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        mutableStateOf(TextFieldValue())
    }
    // The ticket has the code of an invite link on it, and never the link.
    val invited = party.invited?.takeIf { !it.asks }
    LaunchedEffect(invited) {
        if (invited == null) return@LaunchedEffect
        val digits = spaced(invited.code.orEmpty())
        code = TextFieldValue(digits, TextRange(digits.length))
    }
    val focus = LocalFocusManager.current
    val entering = party.entering || party.room != null
    val nameField = remember { FocusRequester() }
    var nameless by rememberSaveable { mutableStateOf(false) }
    val join = {
        focus.clearFocus()
        if ((code.text.isNotBlank() || invited != null) && !entering) {
            nameless = name.text.isBlank()
            if (nameless) nameField.requestFocus() else Party.join(name.text, code.text.trim())
        }
    }
    // A small phone on its side.
    val tight = beside && LocalConfiguration.current.screenWidthDp < 720
    val main = @Composable { modifier: Modifier ->
        Row(
            modifier
                // A touch on the paper isn't one beside it.
                .solid()
                .paper(Part.Main, beside)
                .padding(24.dp, 26.dp),
            Arrangement.spacedBy(20.dp),
        ) {
            if (beside) AdmitOne()
            Column(if (beside) Modifier.fillMaxHeight() else Modifier) {
                TicketTop(code.text)
                Loud(
                    "Someone sent\nyou a code?",
                    40,
                    Modifier.padding(top = 14.dp, bottom = 18.dp),
                    Ink.page,
                )
                if (beside) Spacer(Modifier.weight(1f))
                TicketDetails(tight)
            }
        }
    }
    val stub = @Composable { modifier: Modifier ->
        Column(
            modifier
                .solid()
                .then(opening.stub(beside))
                .paper(Part.Stub, beside)
                .padding(24.dp, 26.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            Label("8 digits from your friend, or their link")
            val large = LocalDensity.current.fontScale > LARGE_LETTERS
            Beside(!large) { grow ->
                OnTicket(
                    "Invite code",
                    code,
                    if (invited?.hasNoCode == true) "Your invite" else "0000 0000",
                    if (tight) 16 else 22,
                    58,
                    grow,
                    KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go),
                    join,
                ) { typed ->
                    // What was wrong with the last one says nothing about this one.
                    if (typed.text != code.text && movie.notice != null) Movies.forgetNotice()
                    val link = inviteLink(typed.text)
                    if (link == null && invited != null && typed.text != code.text) {
                        Party.forgetInvited()
                    }
                    val spaced = typedCode(typed.text, typed.selection.end)
                    code = when {
                        link != null -> TextFieldValue().also { Party.pasteLink(link) }
                        spaced == null || !typed.selection.collapsed -> typed
                        else -> TextFieldValue(spaced.first, TextRange(spaced.second))
                    }
                }
                Box(
                    (if (large) Modifier.fillMaxWidth() else Modifier)
                        .height(58.dp)
                        .clip(Corner)
                        .background(Ink.page)
                        .clickable(role = Role.Button, onClick = join)
                        .padding(horizontal = 16.dp),
                    Alignment.Center,
                ) { Words(if (entering) "Joining…" else "Join them", 15, Ink.text, 700) }
            }
            movie.notice?.let { Problem(it) }
            Label("Your name", Modifier.padding(top = 6.dp))
            OnTicket(
                "Your name",
                name,
                "What friends call you",
                16,
                48,
                Modifier.fillMaxWidth().focusRequester(nameField),
                KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Done),
                focus::clearFocus,
            ) { typed ->
                if (typed.text != name.text) nameless = false
                name = typed
            }
            // The PC app's words.
            if (nameless) Problem("Write your name first, so your friends know it's you.")
            Spacer(if (beside) Modifier.weight(1f) else Modifier.height(4.dp))
            Barcode(code.text, opening)
        }
    }
    // A little askew, as if put down in a hurry.
    val whole = opening.whole(beside, if (beside) -1.2f else -0.7f)
    if (beside) {
        Row(
            whole
                .widthIn(max = 1000.dp)
                .height(IntrinsicSize.Min),
        ) {
            main(Modifier.weight(0.54f).fillMaxHeight())
            stub(Modifier.weight(0.46f).fillMaxHeight())
        }
    } else {
        Column(whole.widthIn(max = 480.dp)) {
            main(Modifier.fillMaxWidth())
            stub(Modifier.fillMaxWidth())
        }
    }
}

/** Beside each other, or under each other. The first one is told to take the room there is. */
@Composable
private fun Beside(beside: Boolean, content: @Composable (grow: Modifier) -> Unit) = if (beside) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { content(Modifier.weight(1f)) }
} else {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) { content(Modifier.fillMaxWidth()) }
}

/** What's wrong with a field, under it. */
@Composable
private fun Problem(line: String) = Words(
    line,
    14,
    InkDeep,
    600,
    Modifier.semantics { liveRegion = LiveRegionMode.Polite },
)

@Composable
private fun Label(line: String, modifier: Modifier = Modifier) =
    Words(line, 14, Ink.page, 700, modifier.clearAndSetSemantics {})
