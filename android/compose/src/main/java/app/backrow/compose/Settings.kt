package app.backrow.compose

import android.os.Environment
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.backrow.phone.MovieFolder

/** Downloads and settings, as `view/settings.rs` has them. */
data class SettingsPage(
    val name: String = "",
    val downloads: List<Kept> = emptyList(),
    /** How much room they take together. */
    val total: String = "",
    val alwaysKeep: Boolean = false,
    /** Where new downloads go, in words: "Downloads/BackRow". */
    val folder: String = "",
    val folderPicked: Boolean = false,
    val limits: List<Limit> = emptyList(),
    /** In KB/s. */
    val uploadLimit: Int = 50,
    val problem: String? = null,
    /** The one that has just been watched, and waits for an answer. */
    val ended: Kept? = null,
)

/** A movie that was downloaded, or part of one. */
data class Kept(
    val id: String,
    val name: String,
    val line: String,
    val inUse: Boolean,
    /** It's deleted unless the person says to keep it. */
    val asks: Boolean,
)

/** The folder as the phone's own file list has it. */
private fun inWords(path: String): String {
    @Suppress("DEPRECATION")
    val phone = Environment.getExternalStorageDirectory().path
    val card = Regex("/storage/[^/]+")
    return when {
        "/Android/data/" in path -> "BackRow's own folder"
        path == phone -> "This phone"
        path.startsWith("$phone/") -> path.removePrefix("$phone/").replaceFirst(Regex("^Download(?=/|$)"), "Downloads")
        else -> path.replaceFirst(card, "SD card")
    }
}

private fun org.json.JSONObject.kept() = Kept(
    id = getString("id"),
    name = getString("name"),
    line = getString("line"),
    inUse = getBoolean("in_use"),
    asks = getBoolean("asks"),
)

object Settings {
    private val area = Area("settings") { json ->
        if (json == null) return@Area SettingsPage()
        SettingsPage(
            name = json.getString("name"),
            downloads = json.list("downloads") { it.kept() },
            total = json.getString("total"),
            alwaysKeep = json.getBoolean("always_keep"),
            folder = inWords(json.getString("folder")),
            folderPicked = json.getBoolean("folder_picked"),
            limits = json.limits(),
            uploadLimit = json.getInt("upload_limit"),
            problem = json.text("problem"),
            ended = json.optJSONObject("ended")?.kept(),
        )
    }
    val now = area.now

    fun name(name: String) = area.send("name", "name" to name)
    fun alwaysKeep(on: Boolean) = area.send("alwaysKeep", "on" to on)
    fun downloadLimit(kilobytes: Int) = area.send("downloadLimit", "kilobytes" to kilobytes)
    fun uploadLimit(kilobytes: Int) = area.send("uploadLimit", "kilobytes" to kilobytes)
    fun keep(id: String) = area.send("keep", "id" to id)
    fun delete(id: String) = area.send("delete", "id" to id)

    /** The question about the movie that ended was closed. It can be answered later. */
    fun forgetEnded() = area.send("forgetEnded")
}

/** In KB/s. */
private val UploadLimits = listOf(16, 50, 100, 250, 500, 1000)

@Composable
fun SettingsScreen(folder: MovieFolder, askToDelete: (Kept) -> Unit) = Box(
    Modifier
        .fillMaxSize()
        .background(Ink.page)
        .safeDrawingPadding(),
    contentAlignment = Alignment.TopCenter,
) {
    val s by Settings.now.collectAsState()
    Column(
        Modifier
            .verticalScroll(rememberScrollState())
            .padding(Edge, 16.dp)
            .widthIn(max = 640.dp)
            .fillMaxWidth(),
        Arrangement.spacedBy(10.dp),
    ) {
        Loud("Downloads", 40)
        s.problem?.let { Words(it, 15, Ink.warning, 500) }
        if (s.downloads.isEmpty()) {
            Block { Words("Nothing downloaded yet. Movies from your parties show up here.", 15) }
        } else {
            Words("${s.total} on this phone", 15)
            for (movie in s.downloads) DownloadBlock(movie, askToDelete)
        }
        Block {
            SwitchLine(
                "Always keep",
                "When a party ends you choose to keep or delete your copy. Without an answer it's " +
                    "deleted after 7 days. Turn this on to keep every movie without being asked.",
                s.alwaysKeep,
                Settings::alwaysKeep,
            )
        }
        Block {
            Words("New movies go in", 17, Ink.text, 700)
            Words(s.folder, 15, Ink.text)
            Words("Movies that are already here stay where they are.", 14)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Pill("Change folder") { folder.pick() }
                if (s.folderPicked) Pill("Use Downloads") { folder.reset() }
            }
        }
        Loud("Settings", 40, Modifier.padding(top = 18.dp))
        Block {
            var name by rememberSaveable(s.name) { mutableStateOf(s.name) }
            val focus = LocalFocusManager.current
            Field(
                "Your name, for friends in a party",
                name,
                "What friends call you",
                KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Done),
                done = {
                    Settings.name(name)
                    focus.clearFocus()
                },
                button = {
                    if (name.trim() != s.name) {
                        Pill("Save", Paint.Pink) {
                            Settings.name(name)
                            focus.clearFocus()
                        }
                    }
                },
            ) { name = it }
        }
        Block {
            Words("Download speed", 17, Ink.text, 700)
            Words("The most a torrent may take of your internet.", 14)
            Choices(s.limits, { it.name }, { it.on }) { Settings.downloadLimit(it.kilobytes) }
        }
        Block {
            Words("Upload limit", 17, Ink.text, 700)
            Words("How much of a torrent you pass on to others, in KB/s.", 14)
            val all = (UploadLimits + s.uploadLimit).distinct().sorted()
            Choices(all, { "$it KB/s" }, { it == s.uploadLimit }) { Settings.uploadLimit(it) }
        }
        UpdateSetting()
        LicensesSetting()
    }
}

/** One that waits for an answer is pink. */
@Composable
private fun DownloadBlock(movie: Kept, askToDelete: (Kept) -> Unit) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(if (movie.asks) Ink.pink else Ink.waiting)
        .padding(20.dp),
    Arrangement.spacedBy(12.dp),
) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Words(movie.name, 16, if (movie.asks) Ink.page else Ink.text, 700)
        Words(movie.line, 14, if (movie.asks) Ink.page else Ink.muted)
    }
    if (movie.inUse) return@Column
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (movie.asks) Pill("Keep it", Paint.Red) { Settings.keep(movie.id) }
        Pill("Delete") { askToDelete(movie) }
    }
}
