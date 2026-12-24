package app.backrow.compose

import android.content.res.AssetManager
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

/** What's told of the app's parts, and then the licenses it names. */
private val Texts = listOf(
    "THIRD-PARTY.md",
    "rust-libraries.txt",
    "LGPL-2.1.txt",
    "LGPL-3.txt",
    "GPL-3.txt",
    "Apache-2.0.txt",
    "SchibstedGrotesk-OFL.txt",
    "Anton-OFL.txt",
    "Lalezar-OFL.txt",
)

/** Them all, in paragraphs. */
private fun paragraphs(assets: AssetManager) = Texts.flatMap { name ->
    val text = assets.open(name).bufferedReader().use { it.readText() }
    text.split(Regex("\\R\\s*\\R")).map { it.trim('\n', '\r') }.filter { it.isNotBlank() }
}

/** In settings: the licenses of what BackRow is made with. */
@Composable
fun LicensesSetting() {
    var open by rememberSaveable { mutableStateOf(false) }
    Block {
        Words("Licenses", 17, Ink.text, 700)
        Words("BackRow is open source, and made with the work of many others.", 14)
        Pill("See what's in it") { open = true }
    }
    if (open) {
        Dialog({ open = false }, DialogProperties(usePlatformDefaultWidth = false)) {
            val assets = LocalContext.current.assets
            val all = remember { paragraphs(assets) }
            Column(
                Modifier
                    .fillMaxSize()
                    .background(Ink.page)
                    .safeDrawingPadding()
                    .padding(Side, 16.dp),
            ) {
                Pill("Back") { open = false }
                LazyColumn(Modifier.weight(1f)) {
                    items(all) { paragraph ->
                        val heading = paragraph.takeIf { it.startsWith("#") }?.trimStart('#', ' ')
                        if (heading != null) {
                            Words(heading, 17, Ink.text, 700, Modifier.padding(top = 18.dp))
                        } else {
                            Words(paragraph, 13, modifier = Modifier.padding(vertical = 5.dp))
                        }
                    }
                }
            }
        }
    }
}
