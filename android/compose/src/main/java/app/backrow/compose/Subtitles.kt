package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.json.JSONObject

private const val FLASH_SHOWS_MS = 3000L

data class SubtitleRow(
    val name: String,
    val about: String,
    val on: Boolean,
    val loading: Boolean,
    /** What to send back to pick it. */
    val pick: String,
)

data class SubtitleTab(
    val id: String,
    val name: String,
    val count: Int?,
    val rows: List<SubtitleRow>,
    val note: String?,
    val failed: Boolean,
)

data class SubtitleLook(val size: String, val position: String, val background: String)

/** A line that shows for a moment. A new one has another number. */
data class Flash(val number: Int, val text: String)

/** The subtitle menu, as `view/subtitles.rs` words it. */
data class SubtitleLists(
    val on: Boolean = false,
    val first: String = "",
    val tabs: List<SubtitleTab> = emptyList(),
    val problem: String? = null,
    val offset: String = "",
    val onTime: Boolean = true,
    val matches: Boolean = true,
    val timed: String? = null,
    val look: SubtitleLook = SubtitleLook("medium", "bottom", "none"),
)

object Subtitles {
    private val area = Area("subtitles") { json -> json?.let(::readMenu) ?: SubtitleLists() }
    val now = area.now
    val flash = Area("flash") { json ->
        json?.let { Flash(it.getInt("number"), it.getString("text")) }
    }.now

    /** The menu has opened. */
    fun find() = area.send("find")
    fun pick(row: SubtitleRow) = area.send(row.pick)
    fun turnOff() = area.send("pick", "choice" to JSONObject().put("kind", "off"))
    fun add(path: String) = area.send("add", "path" to path)
    fun shift(steps: Int) = area.send("shift", "steps" to steps)
    fun onTime() = area.send("onTime")
    fun match(on: Boolean) = area.send("match", "on" to on)
    fun lift(part: Float) = area.send("lift", "part" to part.toDouble())
    fun look(look: SubtitleLook) = area.send(
        "look",
        "look" to JSONObject()
            .put("size", look.size)
            .put("position", look.position)
            .put("background", look.background),
    )

    private fun readMenu(menu: JSONObject) = menu.run {
        SubtitleLists(
            on = getBoolean("on"),
            first = getString("first"),
            tabs = list("tabs", ::readTab),
            problem = text("problem"),
            offset = getString("offset"),
            onTime = getBoolean("on_time"),
            matches = getBoolean("matches"),
            timed = text("timed"),
            look = getJSONObject("look").run {
                SubtitleLook(getString("size"), getString("position"), getString("background"))
            },
        )
    }

    private fun readTab(tab: JSONObject) = SubtitleTab(
        id = tab.getString("id"),
        name = tab.getString("name"),
        count = tab.int("count"),
        rows = tab.list("rows") {
            SubtitleRow(
                name = it.getString("name"),
                about = it.getString("about"),
                on = it.getBoolean("on"),
                loading = it.getBoolean("loading"),
                pick = it.getJSONObject("pick").toString(),
            )
        },
        note = tab.text("note"),
        failed = tab.getBoolean("failed"),
    )
}

/** What the movie has, what's online, their timing and look, beside the movie. */
@Composable
fun BoxScope.SubtitleMenu(addFile: () -> Unit, close: () -> Unit) {
    val menu by Subtitles.now.collectAsState()
    var tab by remember { mutableStateOf(menu.first) }
    var settings by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { Subtitles.find() }
    BackHandler { if (settings) settings = false else close() }
    Column(
        Modifier
            .align(Alignment.CenterEnd)
            .safeDrawingPadding()
            .padding(12.dp)
            .width(400.dp)
            .fillMaxHeight()
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.page)
            // A touch between two rows isn't one on the movie.
            .clickable(remember { MutableInteractionSource() }, indication = null) {}
            .padding(12.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Loud(if (settings) "Timing and look" else "Subtitles", 22, Modifier.weight(1f))
            if (menu.on && !settings) QuietButton("Turn off", Subtitles::turnOff)
            QuietButton(if (settings) "Back to the list" else "Timing and look") {
                settings = !settings
            }
        }
        menu.problem?.let { Words(it, 13, Ink.warning) }
        if (settings) {
            Settings(menu)
        } else {
            Choices(menu.tabs.map { it.id to tabName(it) }, tab, 40) { tab = it }
            menu.tabs.find { it.id == tab }?.let { Rows(it, addFile) }
        }
    }
}

private fun tabName(tab: SubtitleTab) =
    if (tab.count == null) tab.name else "${tab.name}  ${tab.count}"

@Composable
private fun Rows(tab: SubtitleTab, addFile: () -> Unit) = LazyColumn(
    Modifier.fillMaxWidth(),
    verticalArrangement = Arrangement.spacedBy(4.dp),
) {
    items(tab.rows) { ChoiceRow(it) }
    tab.note?.let {
        item {
            Words(
                it,
                13,
                if (tab.failed) Ink.warning else Ink.muted,
                modifier = Modifier.padding(4.dp, 6.dp),
            )
        }
    }
    if (tab.id != "sound") {
        item { QuietButton("Add a file from this phone", addFile) }
    }
}

@Composable
private fun ChoiceRow(row: SubtitleRow) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 48.dp)
        .clip(Corner)
        .background(if (row.on) Ink.pink else Ink.waiting)
        .clickable(role = Role.RadioButton) { Subtitles.pick(row) }
        .semantics { selected = row.on }
        .padding(14.dp, 8.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    val (strong, soft) = if (row.on) Ink.page to Ink.accent else Ink.text to Ink.muted
    Column(Modifier.weight(1f)) {
        // The end of a file's name tells one from another, so it may take two lines.
        Words(row.name, 14, strong, if (row.on) 700 else 500)
        if (row.about.isNotEmpty()) Words(row.about, 12, soft)
    }
    when {
        row.loading -> Words("Loading…", 12, soft)
        row.on -> Drawing(Icon.CHECK, 18.dp, strong)
    }
}

@Composable
private fun Settings(menu: SubtitleLists) = Column(
    Modifier.verticalScroll(rememberScrollState()),
    Arrangement.spacedBy(8.dp),
) {
    Setting("Timing") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            StepButton(Icon.MINUS, "Show subtitles earlier") { Subtitles.shift(-1) }
            Box(
                Modifier
                    .width(112.dp)
                    .height(48.dp)
                    .clip(Corner)
                    .clickable(
                        enabled = !menu.onTime,
                        onClickLabel = "Back to on time",
                        role = Role.Button,
                        onClick = Subtitles::onTime,
                    ),
                contentAlignment = Alignment.Center,
            ) { Words(menu.offset, 14, Ink.text, 500) }
            StepButton(Icon.PLUS, "Show subtitles later") { Subtitles.shift(1) }
        }
    }
    Setting("Match the movie") {
        Choices(
            listOf("on" to "On", "off" to "Off"),
            if (menu.matches) "on" else "off",
            modifier = Modifier.width(130.dp),
        ) { Subtitles.match(it == "on") }
    }
    menu.timed?.let { Words(it, 13) }
    val look = menu.look
    LookSetting("Size", look.size, "small" to "Small", "medium" to "Medium", "large" to "Large") {
        Subtitles.look(look.copy(size = it))
    }
    LookSetting(
        "Position",
        look.position,
        "bottom" to "Bottom",
        "picture" to "On picture",
        "high" to "Higher",
    ) { Subtitles.look(look.copy(position = it)) }
    LookSetting("Background", look.background, "none" to "Outline", "box" to "Box") {
        Subtitles.look(look.copy(background = it))
    }
}

@Composable
private fun LookSetting(
    name: String,
    now: String,
    vararg all: Pair<String, String>,
    pick: (String) -> Unit,
) = Setting(name) { Choices(all.toList(), now, modifier = Modifier.width(250.dp), pick = pick) }

@Composable
private fun Setting(name: String, choice: @Composable () -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Words(name, 14, weight = 500, modifier = Modifier.weight(1f))
    choice()
}

/** A few that exclude each other, by their ids. */
@Composable
private fun Choices(
    all: List<Pair<String, String>>,
    now: String,
    height: Int = 40,
    modifier: Modifier = Modifier.fillMaxWidth(),
    pick: (String) -> Unit,
) = Row(
    modifier
        .height(height.dp)
        .clip(Corner)
        .background(Ink.raised)
        .padding(2.dp),
) {
    for ((id, name) in all) {
        val on = id == now
        Box(
            Modifier
                .weight(1f)
                .fillMaxHeight()
                .clip(RoundedCornerShape(6.dp))
                .background(if (on) Ink.accent else Color.Transparent)
                .clickable(role = Role.RadioButton) { pick(id) }
                .semantics { selected = on },
            contentAlignment = Alignment.Center,
        ) { Words(name, 13, if (on) Ink.text else Ink.muted, 500, oneLine = true) }
    }
}

@Composable
private fun QuietButton(label: String, press: () -> Unit) = Box(
    Modifier
        .heightIn(min = 44.dp)
        .clip(Corner)
        .clickable(role = Role.Button, onClick = press)
        .padding(horizontal = 10.dp),
    contentAlignment = Alignment.Center,
) { Words(label, 14, Ink.pink, 500) }

/** One step for a touch, and more of them while it's held. */
@Composable
private fun StepButton(path: String, label: String, step: () -> Unit) {
    val touches = remember { MutableInteractionSource() }
    val held by touches.collectIsPressedAsState()
    val go by rememberUpdatedState(step)
    LaunchedEffect(held) {
        if (!held) return@LaunchedEffect
        delay(450)
        while (true) {
            go()
            delay(70)
        }
    }
    Box(
        Modifier
            .size(48.dp)
            .clip(Corner)
            .clickable(touches, null, role = Role.Button, onClick = step)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Drawing(path, 20.dp, Ink.text) }
}

/** Something that shows for a moment, such as the host's pick. */
@Composable
fun BoxScope.FlashLine() {
    val latest by Subtitles.flash.collectAsState()
    // One from before this screen opened is old news.
    val old = remember { latest?.number }
    val flash = latest ?: return
    var over by remember(flash.number) { mutableStateOf(flash.number == old) }
    LaunchedEffect(flash.number) {
        delay(FLASH_SHOWS_MS)
        over = true
    }
    if (over) return
    Words(
        flash.text,
        14,
        Ink.text,
        500,
        Modifier
            .align(Alignment.TopCenter)
            .safeDrawingPadding()
            .padding(top = 76.dp)
            .widthIn(max = 560.dp)
            .clip(Corner)
            .background(Ink.page.copy(alpha = 0.88f))
            .padding(16.dp, 8.dp),
        oneLine = true,
    )
}
