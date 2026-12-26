package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.backrow.phone.Stage
import kotlinx.coroutines.delay

/** Where a title can be watched from, as `view/sources.rs` has it. */
data class SourceSheet(
    val title: String,
    /** Another source of what's playing. */
    val isPlaying: Boolean,
    /** It's to have it on the phone, not to watch it now. */
    val isDownload: Boolean,
    /** Nothing until it's known which addons to ask. */
    val addons: List<SourceAddon>?,
    val rights: Boolean,
    val isShow: Boolean,
    /** Finding people who share a torrent can take a while. */
    val isSlow: Boolean,
    /** A link was asked for, and hasn't answered yet. */
    val isAsking: Boolean,
    val problem: String?,
    val button: String,
    val ready: Boolean,
)

data class SourceAddon(val name: String, val streams: List<Source>, val note: String?)

data class Source(
    val name: String,
    val about: String?,
    val sharp: String?,
    /** "2.3 GB" */
    val size: String?,
    /** "BluRay" */
    val madeFrom: String?,
    val seeders: Int?,
    /** Where the addon found it. */
    val site: String?,
    val isTorrent: Boolean,
    val on: Boolean,
    val mark: String?,
)

object Sources {
    private val area = Area("sources") { json ->
        json?.let {
            SourceSheet(
                title = it.getString("title"),
                isPlaying = it.getBoolean("is_playing"),
                isDownload = it.getBoolean("is_download"),
                addons = it.optJSONArray("addons")?.map { addon ->
                    SourceAddon(
                        addon.getString("name"),
                        addon.list("streams") { stream ->
                            Source(
                                name = stream.getString("name"),
                                about = stream.text("about"),
                                sharp = stream.text("sharp"),
                                size = stream.text("size"),
                                madeFrom = stream.text("made_from"),
                                seeders = stream.int("seeders"),
                                site = stream.text("site"),
                                isTorrent = stream.getBoolean("is_torrent"),
                                on = stream.getBoolean("on"),
                                mark = stream.text("mark"),
                            )
                        },
                        addon.text("note"),
                    )
                },
                rights = it.getBoolean("rights"),
                isShow = it.getBoolean("is_show"),
                isSlow = it.getBoolean("is_slow"),
                isAsking = it.getBoolean("is_asking"),
                problem = it.text("problem"),
                button = it.getString("button"),
                ready = it.getBoolean("ready"),
            )
        }
    }

    /** Nothing unless one is being chosen. */
    val now = area.now

    fun choose(addon: Int, stream: Int) = area.send("choose", "addon" to addon, "stream" to stream)
    fun toggleRights() = area.send("toggleRights")
    fun play() = area.send("play")
    fun close() = area.send("close")
}

/** Over a title's page or the player. */
@Composable
fun SourcesOver(sheet: SourceSheet, stage: Stage, openAddons: () -> Unit) = SidePanel(Sources::close) {
    Head(sheet.title, "Close sources", Sources::close)
    Words(
        when {
            sheet.isPlaying -> "Another source carries on from where you are, for everyone."
            sheet.isDownload -> "Choose where to download it from."
            else -> "Choose where to watch it from."
        },
        14,
        modifier = Modifier.padding(horizontal = Edge),
    )
    val addons = sheet.addons
    // The list, and what's in its place, each fade in.
    key(addons?.isEmpty()) { SourceList(addons, sheet, stage, openAddons) }
    if (addons?.isEmpty() != true) Foot(sheet)
}

/** What a source in the list is called, unlike the headings and notes between them. */
private fun place(addon: Int, stream: Int) = "source $addon $stream"

@Composable
private fun ColumnScope.SourceList(
    addons: List<SourceAddon>?,
    sheet: SourceSheet,
    stage: Stage,
    openAddons: () -> Unit,
) {
    val list = rememberLazyListState()
    val chosen = addons.orEmpty().withIndex().firstNotNullOfOrNull { (at, addon) ->
        addon.streams.indexOfFirst { it.on }.takeIf { it >= 0 }?.let { place(at, it) }
    }
    LazyColumn(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .rising(0.dp)
            .clipToBounds()
            .marks(list, chosen, Ink.waiting, Ink.accent, Orientation.Vertical, Edge) {
                it.toString().startsWith("source")
            },
        list,
        contentPadding = PaddingValues(Edge, 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        when {
            addons == null -> item { Words("Looking for sources…", 15) }
            addons.isEmpty() -> item { NoSources(sheet, stage, openAddons) }
            else -> addons.forEachIndexed { at, addon ->
                item { Words(addon.name, 16, Ink.text, 700, Modifier.padding(top = 8.dp)) }
                itemsIndexed(addon.streams, { i, _ -> place(at, i) }) { i, source ->
                    SourceLine(source) { Sources.choose(at, i) }
                }
                addon.note?.let { item { Words(it, 14, Ink.faint) } }
            }
        }
    }
}

@Composable
private fun NoSources(sheet: SourceSheet, stage: Stage, openAddons: () -> Unit) = Block {
    Words(
        "None of your addons supplies video for this. " + if (sheet.isDownload) {
            "You can add an addon that has it."
        } else {
            "You can play a file from your phone, or add an addon that has it."
        },
        15,
        Ink.text,
    )
    // The addons open over the browsing screens only.
    if (!sheet.isPlaying) {
        if (!sheet.isDownload) {
            WideButton("Use a file on your phone", Paint.Pink) {
                Sources.close()
                stage.pick { Movies.open(it, forTitle = true) }
            }
        }
        WideButton("Open addons", Paint.Dark) {
            Sources.close()
            openAddons()
        }
    }
}

@Composable
private fun SourceLine(source: Source, press: () -> Unit) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .selectable(source.on, role = Role.RadioButton, onClick = press)
        .padding(16.dp, 12.dp),
    Arrangement.spacedBy(6.dp),
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        source.mark?.let { Tag(it, Ink.pink, Ink.page) }
        source.sharp?.let { Tag(it) }
        source.size?.let { Tag(it) }
        source.madeFrom?.let { Tag(it) }
        source.seeders?.let { Tag(if (it == 1) "1 seeder" else "$it seeders") }
        source.site?.let { Tag(it) }
        Tag(if (source.isTorrent) "Torrent" else "Direct")
    }
    Words(source.name, 15, Ink.text, 600, most = 3)
    source.about?.let { Words(it, 13, changing(if (source.on) Ink.text else Ink.muted), most = 4) }
}

@Composable
fun Tag(label: String, fill: Color = Ink.raised, words: Color = Ink.text) = Words(
    label,
    12,
    words,
    600,
    Modifier
        .clip(RoundedCornerShape(5.dp))
        .background(fill)
        .padding(8.dp, 2.dp),
)

/** How long a link may take to answer before there's a word about it. */
private const val SLOW_MS = 6000L

/** The rights, what's happening, and the button that starts it. */
@Composable
private fun Foot(sheet: SourceSheet) = Column(
    Modifier
        .fillMaxWidth()
        .background(Ink.waiting)
        .padding(Edge, 12.dp),
) {
    var isLate by remember { mutableStateOf(false) }
    LaunchedEffect(sheet.isAsking) {
        isLate = false
        if (!sheet.isAsking) return@LaunchedEffect
        delay(SLOW_MS)
        isLate = true
    }
    val rights = @Composable { modifier: Modifier ->
        val what = if (sheet.isShow) "this show" else "this"
        Box(modifier) {
            CheckLine("I have the rights to share and watch $what", sheet.rights, Sources::toggleRights)
        }
    }
    val button = @Composable { modifier: Modifier ->
        WideButton(sheet.button, if (sheet.ready) Paint.Red else Paint.Dark, modifier, Sources::play)
    }
    val news = @Composable {
        val wait = when {
            sheet.isSlow -> "This can take a minute or more when few people share it. You can choose " +
                "another source meanwhile."
            isLate -> "This source is slow to answer. You can choose another one meanwhile."
            else -> null
        }
        Comes(wait, enter = opens(), exit = closes()) {
            Words(it, 14, modifier = Modifier.padding(bottom = 10.dp))
        }
        Comes(sheet.problem, enter = opens(), exit = closes()) {
            Words(it, 15, Ink.warning, 500, Modifier.padding(bottom = 10.dp))
        }
    }
    if (LocalConfiguration.current.screenHeightDp.dp < SHORT) {
        // Side by side, so that the list above keeps its room.
        news()
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            rights(Modifier.weight(1f))
            button(Modifier.width(206.dp))
        }
    } else {
        rights(Modifier.padding(bottom = 10.dp))
        news()
        button(Modifier.fillMaxWidth())
    }
}

/** The heading of a panel, and the button that closes it. */
@Composable
fun Head(title: String, label: String, close: () -> Unit) = Row(
    Modifier.padding(Edge, 14.dp, 12.dp, 8.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Named(title, if (title.length > 24) 24 else 30, Modifier.weight(1f), most = 2)
    RoundButton(Icon.CLOSE, label, 48.dp, 22.dp, Ink.raised, press = close)
}

/** Fills an upright phone, and stands at the side of a movie. In [Comes] it slides in and out. */
@Composable
fun SidePanel(
    close: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize()) {
    BackHandler(onBack = close)
    val beside = maxWidth > 600.dp
    val wide = if (maxHeight < SHORT) 480.dp else 400.dp
    if (beside) {
        Box(
            Modifier
                .fillMaxSize()
                .comes(appears(GENTLY), fadesAway(GOES_GENTLY))
                .background(Color.Black.copy(alpha = 0.5f))
                .solid(close),
        )
    }
    Column(
        Modifier
            .align(Alignment.CenterEnd)
            .let { if (beside) it.width(wide) else it.fillMaxWidth() }
            .fillMaxHeight()
            .comes(FromTheSide, ToTheSide)
            .background(Ink.page)
            .solid()
            .displayCutoutPadding()
            .statusBarsPadding()
            .navigationBarsPadding(),
        content = content,
    )
}
