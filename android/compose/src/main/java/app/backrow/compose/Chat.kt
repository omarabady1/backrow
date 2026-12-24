package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp

/** A chat message. */
data class Said(
    val id: Long,
    /** The id of who wrote it, who may be gone since. */
    val who: String,
    val name: String,
    val text: String,
    /** The movie's time when it was sent. */
    val at: Double,
)

object Chat {
    private val area = Area("chat") { json ->
        json?.list("said") {
            Said(
                id = it.getLong("id"),
                who = it.getString("who"),
                name = it.getString("name"),
                text = it.getString("text"),
                at = it.getDouble("at"),
            )
        } ?: emptyList()
    }

    /** What was said, the oldest first. */
    val now = area.now

    fun send(text: String) = area.send("send", "text" to text)
}

/** `MAX_CHAT_LENGTH` in `protocol.rs`. */
private const val MOST_LETTERS = 500
private val Bubble = RoundedCornerShape(12.dp, 12.dp, 12.dp, 2.dp)
private val Stamp = Color(0xFFFFB3A8)

/** Whether the keyboard is on screen. */
@Composable
fun isTyping(): Boolean = WindowInsets.ime.getBottom(LocalDensity.current) > 0

/** What was said, and a field for more. */
@Composable
fun ChatPart(room: Room, panels: Panels, modifier: Modifier) {
    val chat by Chat.now.collectAsState()
    // The next message gets the movie's time.
    val clock by Movies.clock.collectAsState()
    val send = {
        // Cut off, it stays here until it can be sent.
        if (room.online) {
            Chat.send(panels.draft)
            panels.draft = ""
        }
    }
    Column(modifier, Arrangement.spacedBy(8.dp)) {
        if (chat.isEmpty()) {
            Words(
                "No messages yet. Everything you send is stamped with the scene it's about.",
                14,
                Ink.faint,
                modifier = Modifier.weight(1f),
            )
        } else {
            Messages(chat, Modifier.weight(1f))
        }
        Entry(
            "Message",
            panels.draft,
            if (room.online) "Message at ${clockFace(clock.time)}" else "Connecting again…",
            KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Send,
            ),
            done = send,
            button = {
                Box(
                    Modifier
                        .clip(Corner)
                        .background(changing(Ink.pink.copy(alpha = if (room.online) 1f else 0.4f)))
                        .clickable(onClick = send)
                        .padding(14.dp, 14.dp),
                ) { Words("Send", 14, Ink.page, 700) }
            },
        ) { panels.draft = it.take(MOST_LETTERS) }
    }
}

@Composable
private fun Messages(chat: List<Said>, modifier: Modifier) {
    val list = rememberLazyListState()
    // The newest is at the bottom, and stays in view unless someone is reading further up.
    LaunchedEffect(chat.last().id) {
        if (list.firstVisibleItemIndex <= 1) list.animateScrollToItem(0)
    }
    LazyColumn(modifier.fillMaxWidth(), list, reverseLayout = true) {
        items(chat.size, { chat[chat.lastIndex - it].id }) {
            val at = chat.lastIndex - it
            // The next ones by the same person go without their name.
            val named = at == 0 || chat[at - 1].who != chat[at].who
            Message(
                chat[at],
                named,
                // A new one fades in while the others make room for it.
                Modifier
                    .animateItem(settles(COMES), settles(COMES), settles(GOES))
                    .padding(top = if (named) 9.dp else 5.dp),
            )
        }
    }
}

@Composable
private fun Message(said: Said, named: Boolean, modifier: Modifier = Modifier) = Column(
    modifier,
    Arrangement.spacedBy(4.dp),
) {
    if (named) Words(said.name, 13, weight = 700, oneLine = true)
    Row(
        Modifier
            .clip(Bubble)
            .background(Ink.raised),
        verticalAlignment = Alignment.Top,
    ) {
        Box(
            Modifier
                .clip(Bubble)
                .clickable(onClickLabel = "Take everyone to this moment") { Movies.seek(said.at) }
                .padding(start = 13.dp, top = 10.dp, end = 7.dp, bottom = 10.dp),
        ) { Words(clockFace(said.at), 14, Stamp, 700, clock = true) }
        Words(
            said.text,
            15,
            Ink.text,
            modifier = Modifier.padding(top = 9.dp, end = 13.dp, bottom = 9.dp),
        )
    }
}

/** With the chat closed, a new message shows for a moment. Pressing it opens the chat. */
@Composable
fun Heard(said: Said, open: () -> Unit) = Box(
    Modifier
        .widthIn(max = SIDE_WIDTH)
        .clip(RoundedCornerShape(12.dp))
        .background(Ink.page.copy(alpha = 0.93f))
        .clickable(onClickLabel = "Open the chat", onClick = open)
        .padding(14.dp, 10.dp),
) { Message(said, named = true) }
