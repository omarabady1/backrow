package app.backrow.compose

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** What the browsing screens are made of. */

/** The space beside everything on a page. */
val Edge = 20.dp

/** Lower than this, the screen is a phone's on its side. */
val SHORT = 480.dp

/** A small button as wide as its words. */
@Composable
fun Pill(
    label: String,
    paint: Paint = Paint.Dark,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    press: () -> Unit,
) = Box(
    modifier
        .heightIn(min = 44.dp)
        .clip(Corner)
        .background(if (enabled) paint.fill else paint.fill.copy(alpha = 0.5f))
        .clickable(enabled, role = Role.Button, onClick = press)
        .padding(horizontal = 18.dp, vertical = 10.dp),
    contentAlignment = Alignment.Center,
) { Words(label, 15, if (enabled) paint.words else paint.words.copy(alpha = 0.6f), 600) }

/** A row to pick one from, such as a show's seasons. The picked one is in sight. */
@Composable
fun <T> Choices(
    all: List<T>,
    label: (T) -> String,
    isOn: (T) -> Boolean,
    edge: PaddingValues = PaddingValues(0.dp),
    /** On each side of the words, and between one and the next. */
    beside: Dp = 16.dp,
    between: Dp = 8.dp,
    pick: (T) -> Unit,
) {
    val at = all.indexOfFirst(isOn)
    val list = rememberLazyListState((at - 1).coerceAtLeast(0))
    LaunchedEffect(at) {
        val inSight = list.layoutInfo.visibleItemsInfo.any { it.index == at }
        if (at >= 0 && !inSight) list.animateScrollToItem(at)
    }
    LazyRow(
        state = list,
        contentPadding = edge,
        horizontalArrangement = Arrangement.spacedBy(between),
        modifier = Modifier.marks(list, at, Ink.raised, Ink.pink, Orientation.Horizontal),
    ) {
        itemsIndexed(all, { i, _ -> i }) { _, one ->
            val on = isOn(one)
            Box(
                Modifier
                    .height(44.dp)
                    .clip(Corner)
                    .selectable(on, role = Role.Tab) { pick(one) }
                    .padding(horizontal = beside),
                contentAlignment = Alignment.Center,
            ) { Words(label(one), 15, changing(if (on) Ink.page else Ink.text), 600) }
        }
    }
}

@Composable
fun SwitchLine(name: String, what: String, on: Boolean, change: (Boolean) -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .toggleable(on, role = Role.Switch, onValueChange = change),
    Arrangement.spacedBy(16.dp),
) {
    Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
        Words(name, 17, Ink.text, 700)
        Words(what, 14)
    }
    OnOff(on)
}

@Composable
fun OnOff(on: Boolean, change: ((Boolean) -> Unit)? = null, modifier: Modifier = Modifier) = Switch(
    on,
    change,
    modifier,
    colors = SwitchDefaults.colors(
        checkedTrackColor = Ink.accent,
        checkedThumbColor = Ink.text,
        checkedBorderColor = Ink.accent,
        uncheckedTrackColor = Ink.raised,
        uncheckedThumbColor = Ink.muted,
        uncheckedBorderColor = Ink.raised,
    ),
)

@Composable
fun CheckLine(label: String, on: Boolean, change: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 48.dp)
        .toggleable(on, role = Role.Checkbox) { change() },
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    Box(
        Modifier
            .size(26.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(changing(if (on) Ink.accent else Ink.raised)),
        contentAlignment = Alignment.Center,
    ) { Ticked(on) { Drawing(Icon.CHECK, 20.dp, Ink.text) } }
    Words(label, 15, Ink.text, 500)
}

/** A tick that grows into its place, and shrinks out of it. */
@Composable
fun Ticked(on: Boolean, modifier: Modifier = Modifier, tick: @Composable () -> Unit) = AnimatedVisibility(
    on,
    modifier,
    scaleIn(settles(COMES), 0.4f) + appears(),
    scaleOut(settles(GOES), 0.4f) + fadesAway(),
) { tick() }

/** Takes the touches that would otherwise reach what's under it. */
@Composable
fun Modifier.solid(press: () -> Unit = {}): Modifier = clickable(
    remember { MutableInteractionSource() },
    indication = null,
    onClick = press,
)

/** A page of its own over the lists, with a way back. In [Comes] it moves by itself. */
@Composable
fun FullPage(name: String, close: () -> Unit, content: @Composable ColumnScope.() -> Unit) = Box(
    Modifier
        .fillMaxSize()
        .comes(rises(48.dp), sinks(48.dp))
        .background(Ink.page)
        .solid()
        .safeDrawingPadding(),
    contentAlignment = Alignment.TopCenter,
) {
    Column(
        Modifier
            .verticalScroll(rememberScrollState())
            .padding(Edge, 16.dp)
            .widthIn(max = 640.dp)
            .fillMaxWidth(),
        Arrangement.spacedBy(12.dp),
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RoundButton(Icon.LEFT, "Back", 48.dp, 24.dp, Ink.raised, press = close)
            Loud(name, 40)
        }
        content()
    }
}

/** Something to be sure about first, over everything else. */
@Composable
fun Ask(
    title: String,
    what: String,
    yes: String,
    no: String,
    cancel: () -> Unit,
    /** Another answer, between the two. */
    other: Pair<String, () -> Unit>? = null,
    accept: () -> Unit,
) = Over(cancel) {
    Loud(title, 28)
    Words(what, 16)
    WideButton(yes, Paint.Red, press = accept)
    other?.let { (words, press) -> WideButton(words, Paint.Dark, press = press) }
    WideButton(no, Paint.Dark, press = cancel)
}

/** A card over everything, which is dimmed behind it. In [Comes] both move by themselves. */
@Composable
fun Over(cancel: () -> Unit, content: @Composable ColumnScope.() -> Unit) = Box(
    Modifier
        .fillMaxSize()
        .comes(appears(), fadesAway())
        .background(Color.Black.copy(alpha = 0.6f))
        .solid(cancel)
        .safeDrawingPadding()
        .padding(Edge),
    contentAlignment = Alignment.Center,
) {
    Column(
        Modifier
            .comes(rises(48.dp), sinks(48.dp))
            .widthIn(max = 440.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.waiting)
            .solid()
            .animateContentSize(settles(TRAVELS))
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
        Arrangement.spacedBy(12.dp),
        content = content,
    )
}
