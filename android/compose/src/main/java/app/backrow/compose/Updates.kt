package app.backrow.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.backrow.phone.Update
import app.backrow.phone.Updates

private const val CLOSES = "BackRow closes to update. Open it again after a few seconds."
private const val ASKS = "Android first asks you to allow installs from BackRow. Turn that on and come back."

private fun megabytes(size: Long) = "${(size + 999_999) / 1_000_000} MB"

private fun aboutReady(now: Update.Ready) = when {
    now.problem != null -> "It wasn't installed. ${now.problem}"
    now.asks -> "$ASKS $CLOSES"
    else -> CLOSES
}

/** On Home, when there's a newer version to install, or to download on mobile data. */
@Composable
fun UpdateLine(modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val update by Updates.update.collectAsState()
    // What was asked for here is followed here.
    var asked by rememberSaveable { mutableStateOf(false) }
    when (val now = update) {
        is Update.Found -> Line(
            modifier,
            "BackRow ${now.version} is out",
            "You're on mobile data, and it's ${megabytes(now.size)}.",
            "Download",
        ) {
            asked = true
            Updates.downloadNow()
        }
        is Update.Downloading -> if (asked) {
            Line(modifier, "Downloading BackRow ${now.version}", "${now.percent}%")
        }
        is Update.Failed -> if (asked) {
            Line(modifier, "The update didn't download", now.why, "Try again") { Updates.checkNow() }
        }
        is Update.Ready -> Line(modifier, "BackRow ${now.version} is ready", aboutReady(now), "Update now") {
            Updates.install(context)
        }
        is Update.Installing -> Line(modifier, "Installing BackRow ${now.version}", CLOSES)
        else -> {}
    }
}

@Composable
private fun Line(
    modifier: Modifier,
    title: String,
    about: String,
    button: String? = null,
    press: () -> Unit = {},
) = Column(
    modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(Ink.accent)
        .padding(20.dp),
    Arrangement.spacedBy(12.dp),
) {
    Column {
        Words(title, 17, Ink.text, 700)
        Words(about, 15, Ink.text)
    }
    if (button != null) WideButton(button, Paint.Pink, press = press)
}

/** In settings: which version this is, whether there's a newer one, and looking for it now. */
@Composable
fun UpdateSetting() {
    val context = LocalContext.current
    val update by Updates.update.collectAsState()
    var asked by rememberSaveable { mutableStateOf(false) }
    val now = update
    val news = when (now) {
        Update.Off -> "It's a test version, which doesn't update itself."
        Update.Checking -> "Looking for a newer one…"
        Update.Newest -> if (asked) "It's the newest version, checked just now." else "It's the newest version."
        is Update.Found -> "Version ${now.version} is out. You're on mobile data, and it's ${megabytes(now.size)}."
        is Update.Downloading -> "Downloading version ${now.version}, ${now.percent}%."
        is Update.Ready -> "Version ${now.version} is ready. ${aboutReady(now)}"
        is Update.Installing -> "Installing version ${now.version}. $CLOSES"
        is Update.Failed -> "Couldn't get the newest version. ${now.why}"
    }
    Block {
        Words("Updates", 17, Ink.text, 700)
        Words("This is BackRow ${Updates.version}. $news", 14)
        when (now) {
            Update.Newest, is Update.Failed -> Pill("Check for updates") {
                asked = true
                Updates.checkNow()
            }
            is Update.Found -> Pill("Download", Paint.Pink) { Updates.downloadNow() }
            is Update.Ready -> Pill("Update now", Paint.Pink) { Updates.install(context) }
            else -> {}
        }
    }
}
