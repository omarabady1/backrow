package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ripple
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
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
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
    /** Its lines can be pressed as they're heard. */
    val canPress: Boolean = false,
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
    fun pick(row: SubtitleRow) = area.sendBack(row.pick)
    fun turnOff() = area.send("pick", "choice" to JSONObject().put("kind", "off"))
    fun add(path: String) = area.send("add", "path" to path)
    fun shift(steps: Int) = area.send("shift", "steps" to steps)
    fun onTime() = area.send("onTime")

    /** Whether the lines to press are on screen. */
    fun list(open: Boolean) = area.send("list", "open" to open)

    /** This is said right now. */
    fun hear(line: SubtitleLine) = area.send("hear", "line" to line.own)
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
            canPress = getBoolean("can_press"),
            look = getJSONObject("look").run {
                SubtitleLook(getString("size"), getString("position"), getString("background"))
            },
        )
    }

    private fun readTab(tab: JSONObject) = SubtitleTab(
        id = tab.getString("id"),
        name = tab.getString("name"),
        count = tab.int("count"),
        rows = tab.list("rows", SubtitleRow::pick) {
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

/** The pages of the menu, each a step further than the one before it. */
private enum class Page { LISTS, SETTINGS, LINES }

/** What the movie has, what's online, their timing and look, beside the movie. */
@Composable
fun SubtitleMenu(addFile: () -> Unit, close: () -> Unit) {
    val menu by Subtitles.now.collectAsState()
    var tab by remember { mutableStateOf(menu.first) }
    var page by remember { mutableStateOf(Page.LISTS) }
    LaunchedEffect(Unit) { Subtitles.find() }
    val back = { page = Page.entries[page.ordinal - 1] }
    BackHandler { if (page == Page.LISTS) close() else back() }
    Column(
        Modifier
            .safeDrawingPadding()
            .padding(12.dp)
            .width(400.dp)
            .fillMaxHeight()
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.page)
            // A touch between two rows isn't one on the movie.
            .solid()
            .padding(12.dp),
    ) {
        AnimatedContent(page, transitionSpec = { turns(targetState > initialState) }, label = "page") {
            Column(Modifier.fillMaxSize()) {
                when (it) {
                    Page.LISTS -> {
                        MenuHead("Subtitles", close) { small ->
                            Comes(Unit.takeIf { menu.on }, enter = appears(), exit = fadesAway()) {
                                QuietButton("Turn off", Subtitles::turnOff)
                            }
                            val look = { page = Page.SETTINGS }
                            if (small) {
                                RoundButton(Icon.SETTINGS, "Timing and look", 44.dp, 20.dp, press = look)
                            } else {
                                QuietButton("Timing and look", look)
                            }
                        }
                        Problem(menu)
                        Lists(menu, tab, { tab = it }, addFile)
                    }
                    Page.SETTINGS -> {
                        MenuHead("Timing and look", close, back)
                        Problem(menu)
                        Settings(menu) { page = Page.LINES }
                    }
                    Page.LINES -> {
                        MenuHead("Press the line you hear", close, back) { PauseButton() }
                        LinesPage(menu)
                    }
                }
            }
        }
    }
}

/** The player's own is behind the menu, and a line is easier to find while the movie waits. */
@Composable
private fun PauseButton() {
    val movie by Movies.now.collectAsState()
    val (label, icon) = if (movie.playing) "Pause" to Icon.PAUSE else "Play" to Icon.PLAY
    RoundButton(icon, label, 44.dp, 20.dp, filled = true, press = Movies::togglePlay)
}

/** Narrower than this, at the usual size of letters, the head has no room for all its words. */
private const val SMALL_HEAD = 330

@Composable
private fun MenuHead(
    name: String,
    close: () -> Unit,
    back: (() -> Unit)? = null,
    buttons: @Composable (small: Boolean) -> Unit = {},
) = BoxWithConstraints(Modifier.padding(bottom = 8.dp)) {
    val small = maxWidth < (SMALL_HEAD * LocalDensity.current.fontScale).dp
    Row(verticalAlignment = Alignment.CenterVertically) {
        back?.let { RoundButton(Icon.LEFT, "Back to the list", 44.dp, 20.dp, press = it) }
        Named(name, 22, Modifier.weight(1f).padding(start = if (back == null) 4.dp else 0.dp))
        buttons(small)
        RoundButton(Icon.CLOSE, "Close", 44.dp, 20.dp, press = close)
    }
}

@Composable
private fun Problem(menu: SubtitleLists) = Comes(menu.problem, enter = opens(), exit = closes()) {
    Words(it, 13, Ink.warning, modifier = Modifier.padding(4.dp, 0.dp, 4.dp, 8.dp))
}

@Composable
private fun Lists(menu: SubtitleLists, tab: String, pick: (String) -> Unit, addFile: () -> Unit) {
    fun place(id: String) = menu.tabs.indexOfFirst { it.id == id }
    Segments(menu.tabs.map { it.id to tabName(it) }, tab, pick = pick)
    AnimatedContent(
        tab,
        Modifier
            .padding(top = 8.dp)
            .fillMaxSize()
            .clipToBounds(),
        transitionSpec = { turns(place(targetState) > place(initialState)) },
        label = "tab",
    ) { id ->
        Box(Modifier.fillMaxSize()) { menu.tabs.find { it.id == id }?.let { Rows(it, addFile) } }
    }
}

private fun tabName(tab: SubtitleTab) =
    if (tab.count == null) tab.name else "${tab.name}  ${tab.count}"

/** How long after they came rows still come up one after another, and how far apart. */
private const val ROWS_COME_MS = 400L
private const val NEXT_ROW_MS = 25L

@Composable
private fun Rows(tab: SubtitleTab, addFile: () -> Unit) {
    val chosen = tab.rows.find { it.on }
    // Begins at the chosen one, with the one before it in sight.
    val list = rememberLazyListState((tab.rows.indexOf(chosen) - 1).coerceAtLeast(0))
    val none = tab.rows.isEmpty()
    // Ones that are scrolled to later are there already.
    var coming by remember { mutableStateOf(true) }
    LaunchedEffect(none) {
        if (none) return@LaunchedEffect
        delay(ROWS_COME_MS)
        coming = false
    }
    val there by animateFloatAsState(if (none) 0f else 1f, settles(COMES), label = "rows")
    val fill = Ink.waiting.copy(alpha = there)
    LazyColumn(
        Modifier
            .fillMaxSize()
            .marks(list, chosen?.pick, fill, Ink.pink, Orientation.Vertical) { it in tab },
        list,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        itemsIndexed(tab.rows, { _, row -> row.pick }) { i, row ->
            val after = (i - list.firstVisibleItemIndex).coerceAtLeast(0) * NEXT_ROW_MS
            val comes = remember { coming }
            ChoiceRow(row, if (comes) Modifier.rising(14.dp, after) else Modifier)
        }
        under(tab, addFile)
    }
}

private operator fun SubtitleTab.contains(key: Any) = rows.any { it.pick == key }

private fun LazyListScope.under(tab: SubtitleTab, addFile: () -> Unit) {
    tab.note?.let {
        // Another line is another item, so that it fades in.
        item(it) {
            Words(
                it,
                13,
                if (tab.failed) Ink.warning else Ink.muted,
                modifier = softly().padding(4.dp, 6.dp),
            )
        }
    }
    if (tab.id != "sound") {
        item("add") { Box(softly()) { QuietButton("Add a file from this phone", addFile) } }
    }
}

@Composable
private fun ChoiceRow(row: SubtitleRow, modifier: Modifier) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 48.dp)
        .clip(Corner)
        .selectable(row.on, role = Role.RadioButton) { Subtitles.pick(row) }
        .then(modifier)
        .padding(14.dp, 8.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    val strong = changing(if (row.on) Ink.page else Ink.text)
    val soft = changing(if (row.on) Ink.accent else Ink.muted)
    Column(Modifier.weight(1f)) {
        // The end of a file's name tells one from another, so it may take two lines.
        Words(row.name, 14, strong, if (row.on) 700 else 500)
        if (row.about.isNotEmpty()) Words(row.about, 12, soft)
    }
    Box(contentAlignment = Alignment.CenterEnd) {
        Comes(Unit.takeIf { row.loading }, enter = appears(), exit = fadesAway()) {
            Words("Loading…", 12, soft)
        }
        Ticked(row.on && !row.loading) { Drawing(Icon.CHECK, 18.dp, Ink.page) }
    }
}

@Composable
private fun Settings(menu: SubtitleLists, pressLines: () -> Unit) = Column(
    Modifier.verticalScroll(rememberScrollState()),
    Arrangement.spacedBy(8.dp),
) {
    TimingSetting(menu)
    Setting("Match the movie") {
        OnOff(
            menu.matches,
            Subtitles::match,
            Modifier.semantics { contentDescription = "Match the movie" },
        )
    }
    Comes(menu.timed, enter = opens(), exit = closes()) { Words(it, 13) }
    Comes(Unit.takeIf { menu.canPress }, enter = opens(), exit = closes()) {
        Setting("Still off?") { QuietButton("Press the line you hear", pressLines) }
    }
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
fun TimingSetting(menu: SubtitleLists) = Setting("Timing") {
    Row(verticalAlignment = Alignment.CenterVertically) {
        StepButton(Icon.MINUS, "Show subtitles earlier") { Subtitles.shift(-1) }
        Box(
            Modifier
                .width((112 * LocalDensity.current.fontScale).dp)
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

@Composable
private fun LookSetting(
    name: String,
    now: String,
    vararg all: Pair<String, String>,
    pick: (String) -> Unit,
) = Setting(name) { Segments(all.toList(), now, Modifier.width(228.dp), pick) }

@Composable
private fun Setting(name: String, choice: @Composable () -> Unit) = FlowRow(
    Modifier.fillMaxWidth().heightIn(min = 48.dp),
    // Below its name where there isn't room beside it.
    Arrangement.SpaceBetween,
    itemVerticalAlignment = Alignment.CenterVertically,
) {
    Words(name, 14, weight = 500)
    choice()
}

/** A few that exclude each other, by their ids. */
@Composable
private fun Segments(
    all: List<Pair<String, String>>,
    now: String,
    modifier: Modifier = Modifier.fillMaxWidth(),
    pick: (String) -> Unit,
) {
    val at = all.indexOfFirst { it.first == now }.coerceAtLeast(0)
    val mark by animateFloatAsState(at.toFloat(), settles(COMES), label = "mark")
    BoxWithConstraints(
        modifier
            .height(40.dp)
            .clip(Corner)
            .background(Ink.raised)
            .padding(2.dp)
            // The mark slides over to the one that's chosen.
            .drawBehind {
                val wide = size.width / all.size
                val round = CornerRadius(6.dp.toPx())
                drawRoundRect(Ink.accent, Offset(mark * wide, 0f), Size(wide, size.height), round)
            },
    ) {
        val room = maxWidth / all.size - 6.dp
        val size = fitting(all.map { it.second }, 13, room, LocalLetters.current.plain, 500)
        Row { Parts(all, now, size, pick) }
    }
}

@Composable
private fun RowScope.Parts(
    all: List<Pair<String, String>>,
    now: String,
    size: Int,
    pick: (String) -> Unit,
) {
    for ((id, name) in all) {
        val on = id == now
        Box(
            Modifier
                .weight(1f)
                .fillMaxHeight()
                .clip(RoundedCornerShape(6.dp))
                .selectable(on, role = Role.RadioButton) { pick(id) },
            contentAlignment = Alignment.Center,
        ) { Words(name, size, changing(if (on) Ink.text else Ink.muted), 500, oneLine = true) }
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
    // Letting go after that isn't one step more.
    var went by remember { mutableStateOf(false) }
    LaunchedEffect(held) {
        if (!held) return@LaunchedEffect
        went = false
        delay(450)
        went = true
        while (true) {
            go()
            delay(70)
        }
    }
    Box(
        Modifier
            .size(48.dp)
            .clip(Corner)
            .clickable(touches, ripple(), role = Role.Button) { if (went) went = false else step() }
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Drawing(path, 20.dp, Ink.text) }
}

/** Something that shows for a moment, such as the host's pick. */
@Composable
fun BoxScope.FlashLine(shows: Boolean) {
    val latest by Subtitles.flash.collectAsState()
    // One from before this screen opened is old news.
    var over by remember { mutableStateOf(latest?.number) }
    LaunchedEffect(latest?.number) {
        delay(FLASH_SHOWS_MS)
        over = latest?.number
    }
    Comes(
        latest?.takeIf { shows && it.number != over },
        Modifier
            .align(Alignment.TopCenter)
            .safeDrawingPadding()
            .padding(top = 76.dp),
        rises((-16).dp),
        sinks((-16).dp),
    ) {
        Words(
            it.text,
            14,
            Ink.text,
            500,
            Modifier
                .widthIn(max = 560.dp)
                .clip(Corner)
                .background(Ink.page.copy(alpha = 0.88f))
                .padding(16.dp, 8.dp),
            oneLine = true,
        )
    }
}
