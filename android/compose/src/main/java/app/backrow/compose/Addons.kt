package app.backrow.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp

/** The addons, as `view/addons.rs` has them. */
data class AddonPage(
    /** Nothing while they're on their way. */
    val addons: List<Addon>?,
    /** One is being added, or changed. */
    val busy: Boolean,
    val problem: String?,
    /** What's being added. It's emptied once that worked. */
    val link: String,
)

data class Addon(
    val id: String,
    val name: String,
    val host: String,
    val description: String,
    val logo: String?,
    val problem: String?,
    val enabled: Boolean,
    val removable: Boolean,
    val suppliesVideo: Boolean,
)

object Addons {
    private val area = Area("addons") { json ->
        json?.let {
            AddonPage(
                addons = it.optJSONArray("addons")?.map { addon ->
                    Addon(
                        id = addon.getString("id"),
                        name = addon.getString("name"),
                        host = addon.getString("host"),
                        description = addon.getString("description"),
                        logo = addon.text("logo"),
                        problem = addon.text("problem"),
                        enabled = addon.getBoolean("enabled"),
                        removable = addon.getBoolean("removable"),
                        suppliesVideo = addon.getBoolean("supplies_video"),
                    )
                },
                busy = it.getBoolean("busy"),
                problem = it.text("problem"),
                link = it.getString("link"),
            )
        }
    }

    /** Nothing while the page is closed. */
    val now = area.now

    fun open() = area.send("open")
    fun close() = area.send("close")
    fun add(link: String) = area.send("add", "link" to link)
    fun remove(id: String) = area.send("remove", "id" to id)
    fun use(id: String, on: Boolean) = area.send("use", "id" to id, "on" to on)
}

@Composable
fun AddonsScreen(page: AddonPage) = FullPage("Addons", Addons::close) {
    BackHandler(onBack = Addons::close)
    NewAddon(page)
    Column(Modifier.animateContentSize(settles(TRAVELS)), Arrangement.spacedBy(12.dp)) {
        when (val all = page.addons) {
            null -> Words("Loading…", 15)
            else -> for (addon in all) key(addon.id) { AddonBlock(addon) }
        }
    }
    Block {
        Words(
            "Addons supply the lists, search and movie details you browse, and some supply video. " +
                "Each one's server sees your IP address and what you look up there. Only add ones " +
                "you trust, and only watch what you have the rights to.",
            14,
        )
    }
}

/** The pink block that takes an addon's link. */
@Composable
private fun NewAddon(page: AddonPage) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(Ink.pink)
        .padding(20.dp),
    Arrangement.spacedBy(12.dp),
) {
    var link by rememberSaveable { mutableStateOf("") }
    var asked by rememberSaveable { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    val adding = page.busy && page.link.isNotEmpty()
    LaunchedEffect(page.busy, page.link) {
        // It worked, so there's room for the next one.
        if (asked && !page.busy && page.link.isEmpty()) {
            link = ""
            asked = false
        }
    }
    val add = {
        if (link.isNotBlank() && !page.busy) {
            Addons.add(link)
            asked = true
            // The keyboard makes room for what comes of it.
            focus.clearFocus()
        }
    }
    Loud("Add one by its link", 30, color = Ink.page)
    Field(
        "The addon's link",
        link,
        "https://…/manifest.json",
        KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
        done = add,
        label = Ink.page,
    ) { link = it }
    WideButton(if (adding) "Checking…" else "Add", Paint.Red, press = add)
    page.problem?.let { Words(it, 15, Ink.page, 700) }
    Words(
        "For AIOMetadata, finish its setup page first, then paste the link it gives you.",
        13,
        Ink.page,
    )
}

@Composable
private fun AddonBlock(addon: Addon) = Block {
    Row(
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Picture(
            addon.logo,
            Modifier
                .size(48.dp)
                .clip(Corner),
            fill = Ink.raised,
            scale = ContentScale.Fit,
        ) { Loud(addon.name.take(1), 24) }
        Column(Modifier.weight(1f)) {
            Words(addon.name, 17, Ink.text, 700)
            Words(addon.host, 13, Ink.faint, oneLine = true)
        }
        OnOff(
            addon.enabled,
            { Addons.use(addon.id, it) },
            Modifier.semantics { contentDescription = "Use ${addon.name}" },
        )
    }
    if (addon.description.isNotEmpty()) Words(addon.description, 14, most = 3)
    addon.problem?.let { Words(it, 14, Ink.warning, 500) }
    if (addon.suppliesVideo || addon.removable) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (addon.suppliesVideo) Tag("Supplies video")
            Box(Modifier.weight(1f))
            if (addon.removable) Pill("Remove") { Addons.remove(addon.id) }
        }
    }
}
