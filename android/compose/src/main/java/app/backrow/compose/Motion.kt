package app.backrow.compose

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.BoundsTransform
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.toMutableStateList
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.addOutline
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/*
 * How things move, as in the Windows app: springs that arrive and stop, without a bounce. They take
 * about as many seconds as they're named with, and leaving is a little quicker than coming.
 */

const val COMES = 0.3f
const val GOES = 0.24f

/** For what the eye follows further: the panels at the side, and messages. */
const val GENTLY = 0.45f
const val GOES_GENTLY = 0.4f

/** For a poster on its way between its row and the title's page. */
const val TRAVELS = 0.4f

fun <T> settles(seconds: Float, closeEnough: T? = null): FiniteAnimationSpec<T> {
    val pace = 2 * PI.toFloat() / seconds
    return spring(dampingRatio = 1f, stiffness = pace * pace, visibilityThreshold = closeEnough)
}

private fun moves(seconds: Float) = settles(seconds, IntOffset.VisibilityThreshold)

private fun fades(seconds: Float) = settles(seconds, 0.01f)

fun appears(seconds: Float = COMES): EnterTransition = fadeIn(fades(seconds))

fun fadesAway(seconds: Float = GOES): ExitTransition = fadeOut(fades(seconds))

/** Comes up from this far below as it fades in. */
@Composable
fun rises(far: Dp, seconds: Float = COMES): EnterTransition {
    val px = with(LocalDensity.current) { far.roundToPx() }
    return slideInVertically(moves(seconds)) { px } + appears(seconds)
}

/** Leaves the way [rises] came. */
@Composable
fun sinks(far: Dp, seconds: Float = GOES): ExitTransition {
    val px = with(LocalDensity.current) { far.roundToPx() }
    return slideOutVertically(moves(seconds)) { px } + fadesAway(seconds)
}

/** Slides in from the side of the screen, and is solid all the way. */
val FromTheSide = slideInHorizontally(moves(GENTLY)) { it }
val ToTheSide = slideOutHorizontally(moves(GOES_GENTLY)) { it }

/** The next page of a panel comes from its side as this one goes to the other, and back again. */
fun turns(ahead: Boolean): ContentTransform {
    val way = if (ahead) 1 else -1
    val comes = slideInHorizontally(moves(COMES)) { way * it / 4 } + appears()
    val goes = slideOutHorizontally(moves(COMES)) { -way * it / 4 } + fadesAway()
    return ContentTransform(comes, goes, sizeTransform = null)
}

/** Makes room for itself as it fades in, and gives it back. */
fun opens(): EnterTransition =
    expandVertically(settles(TRAVELS, IntSize.VisibilityThreshold), Alignment.Top) + appears()

fun closes(): ExitTransition =
    shrinkVertically(settles(GOES, IntSize.VisibilityThreshold), Alignment.Top) + fadesAway()

/** [opens], for something in a row. */
fun widens(): EnterTransition = expandHorizontally(settles(TRAVELS, IntSize.VisibilityThreshold)) + appears()

fun narrows(): ExitTransition = shrinkHorizontally(settles(GOES, IntSize.VisibilityThreshold)) + fadesAway()

/** What's coming or going around here, so that its parts can each do that their own way. */
private val LocalComing = compositionLocalOf<AnimatedVisibilityScope?> { null }

/** What was there last, for as long as something shows it. */
class Last<T>(var what: T? = null)

/**
 * Shows [content] while there's something to show. On its way out it still has what was there last.
 * Without an [enter] and [exit] its parts move by themselves, with [comes].
 */
@Composable
fun <T : Any> Comes(
    what: T?,
    modifier: Modifier = Modifier,
    enter: EnterTransition = EnterTransition.None,
    exit: ExitTransition = ExitTransition.None,
    content: @Composable AnimatedVisibilityScope.(T) -> Unit,
) {
    val last = remember { Last(what) }
    if (what != null) last.what = what
    AnimatedVisibility(what != null, modifier, enter, exit) {
        CompositionLocalProvider(LocalComing provides this) {
            last.what?.let { content(it) }
        }
    }
}

/** [Comes] for a whole page. On its way out, touches already go to what's under it. */
@Composable
fun <T : Any> ComesOver(
    what: T?,
    enter: EnterTransition = EnterTransition.None,
    exit: ExitTransition = ExitTransition.None,
    content: @Composable (T) -> Unit,
) {
    val leaves = what == null
    Comes(what, Modifier.then(LetsThrough(leaves)), enter, exit) {
        content(it)
        // In front of the page's own buttons, which are done.
        if (leaves) Box(Modifier.fillMaxSize().pointerInput(Unit) {})
    }
}

private data class LetsThrough(val on: Boolean) : ModifierNodeElement<LetsThrough.Node>() {
    override fun create() = Node(on)

    override fun update(node: Node) {
        node.on = on
    }

    class Node(var on: Boolean) : Modifier.Node(), PointerInputModifierNode {
        override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) = Unit

        override fun onCancelPointerInput() = Unit

        override fun sharePointerInputWithSiblings() = on
    }
}

/** Whether what's drawn here just joined the others in [Arrivals]. */
val LocalArriving = compositionLocalOf { false }

private class Arrival<T>(val key: Any, what: T, val isNew: Boolean) {
    var what by mutableStateOf(what)
    val shown = MutableTransitionState(!isNew).apply { targetState = true }
}

/** A few things in a row or column that come and go one by one, and the others make room. */
@Composable
fun <T> Arrivals(
    all: List<T>,
    key: (T) -> Any,
    enter: EnterTransition,
    exit: ExitTransition,
    content: @Composable (T) -> Unit,
) {
    val here = remember { all.map { Arrival(key(it), it, false) }.toMutableStateList() }
    LaunchedEffect(all) {
        val keys = all.map(key)
        for ((at, one) in all.withIndex()) {
            val known = here.find { it.key == keys[at] }
            if (known != null) {
                known.what = one
                known.shown.targetState = true
            } else {
                // After whoever is before them, wherever those who are leaving still are.
                val before = here.indexOfLast { it.key in keys.take(at) }
                here.add(before + 1, Arrival(keys[at], one, true))
            }
        }
        for (gone in here) if (gone.key !in keys) gone.shown.targetState = false
    }
    for (one in here) key(one.key) {
        AnimatedVisibility(one.shown, enter = enter, exit = exit) {
            CompositionLocalProvider(LocalArriving provides one.isNew) { content(one.what) }
        }
        if (one.shown.isIdle && !one.shown.currentState) SideEffect { here.remove(one) }
    }
}

/** A part of what [Comes] shows, with a way of its own. */
@Composable
fun Modifier.comes(enter: EnterTransition, exit: ExitTransition): Modifier =
    LocalComing.current?.run { this@comes.animateEnterExit(enter, exit) } ?: this

/** Comes up from this far below as it fades in, once, [after] so many milliseconds. */
@Composable
fun Modifier.rising(far: Dp, after: Long = 0): Modifier {
    // In a list it can be scrolled away and back.
    var came by rememberSaveable { mutableStateOf(false) }
    val there = remember { Animatable(if (came) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (came) return@LaunchedEffect
        delay(after)
        came = true
        there.animateTo(1f, settles(COMES))
    }
    return graphicsLayer {
        alpha = there.value
        translationY = (1 - there.value) * far.toPx()
    }
}

/** A list's item that fades in and out, while the others make room. */
fun LazyItemScope.softly(): Modifier =
    Modifier.animateItem(settles(COMES), settles(TRAVELS), settles(GOES))

@Composable
fun changing(color: Color): Color {
    val now by animateColorAsState(color, settles(COMES), label = "color")
    return now
}

@Composable
fun changing(amount: Float): Float {
    val now by animateFloatAsState(amount, settles(COMES), label = "amount")
    return now
}

/**
 * How a poster goes up into its title's page, and back into its row. Only the one that was pressed
 * is matched with the page's cover, so another one can't be left in front of a page.
 */
@Stable
class Flight(private val scope: SharedTransitionScope, private val later: CoroutineScope) {
    /** Which poster was pressed. Nothing when the page was opened another way. */
    private var from by mutableStateOf<String?>(null)
    var isOpen by mutableStateOf(false)
    private var pressed = false

    /** Where the page ends and the tabs begin. A poster that's half behind them stays behind them. */
    var floor by mutableFloatStateOf(Float.POSITIVE_INFINITY)

    private val way = BoundsTransform { _, _ -> settles(TRAVELS, Rect.VisibilityThreshold) }

    private val shape = object : SharedTransitionScope.OverlayClip {
        private val path = Path()

        override fun getClipPath(
            sharedContentState: SharedTransitionScope.SharedContentState,
            bounds: Rect,
            layoutDirection: LayoutDirection,
            density: Density,
        ): Path {
            path.rewind()
            path.addOutline(Corner.createOutline(bounds.size, layoutDirection, density))
            path.translate(bounds.topLeft)
            if (bounds.bottom > floor) {
                val page = Path().apply { addRect(bounds.copy(bottom = maxOf(floor, bounds.top))) }
                path.op(path, page, PathOperation.Intersect)
            }
            return path
        }
    }

    fun open(card: Card, place: String? = null) {
        from = place
        pressed = true
        later.launch {
            // The poster has to be measured as the one that goes, before the page is there.
            repeat(2) { withFrameNanos {} }
            Browse.open(card)
        }
    }

    /** The poster in its row. */
    @Composable
    fun leaves(modifier: Modifier, place: String): Modifier = if (from != place) modifier else with(scope) {
        modifier.sharedElementWithCallerManagedVisibility(
            rememberSharedContentState(place),
            !isOpen,
            way,
            clipInOverlayDuringTransition = shape,
        )
    }

    /** The cover on the page. */
    @Composable
    fun arrives(modifier: Modifier): Modifier {
        // For as long as the page is there: another poster can be pressed while it's leaving.
        val place = remember { from }
        val page = LocalComing.current
        // A page that was open already, as after leaving the movie.
        if (!remember { pressed }) return modifier
        if (place == null || page == null) return modifier.rising(120.dp)
        return with(scope) {
            modifier.sharedElement(
                rememberSharedContentState(place),
                page,
                way,
                clipInOverlayDuringTransition = shape,
            )
        }
    }
}

val LocalFlight = staticCompositionLocalOf<Flight> { error("Not on a browsing screen") }

/** The mark's way from the place it had, as a part of that way that goes to nothing. */
private class Slide(val from: Float, val longer: Float, val isFirst: Boolean = false) {
    val left = Animatable(1f)
    val shown get() = if (isFirst) 1 - left.value else 1f
    val place get() = from * left.value
    val length get() = longer * left.value
}

private class Marked(var key: Any?, var slide: Slide)

/**
 * The fill of a list's items, and the mark of the chosen one, which slides over when another is
 * chosen. [isOne]: whether the item with this key is one to choose. The items have no fill of their
 * own then, and their keys tell them apart.
 */
@Composable
fun Modifier.marks(
    list: LazyListState,
    chosen: Any?,
    fill: Color,
    mark: Color,
    way: Orientation,
    beside: Dp = 0.dp,
    isOne: (Any) -> Boolean = { true },
): Modifier {
    fun find(key: Any?): LazyListItemInfo? =
        list.layoutInfo.visibleItemsInfo.find { it.key == key }
    val marked = remember { Marked(chosen, Slide(0f, 0f)) }
    if (marked.key != chosen) {
        // Where the list is scrolled to now is enough: it's drawn again when that changes.
        Snapshot.withoutReadObservation {
            val (old, new) = find(marked.key) to find(chosen)
            val before = marked.slide
            // There's no other for it to come from, so it fades in.
            val isFirst = marked.key == null
            marked.key = chosen
            marked.slide = if (old == null || new == null) {
                Slide(0f, 0f, isFirst)
            } else {
                Slide(old.offset + before.place - new.offset, old.size + before.length - new.size)
            }
        }
    }
    val slide = marked.slide
    LaunchedEffect(slide) { slide.left.animateTo(0f, settles(COMES)) }
    return drawBehind {
        val round = CornerRadius(CORNER.toPx())
        val aside = beside.toPx()
        fun block(from: Float, long: Float, color: Color) {
            val at = from - list.layoutInfo.viewportStartOffset
            if (way == Orientation.Horizontal) {
                drawRoundRect(color, Offset(at, aside), Size(long, size.height - 2 * aside), round)
            } else {
                drawRoundRect(color, Offset(aside, at), Size(size.width - 2 * aside, long), round)
            }
        }
        for (item in list.layoutInfo.visibleItemsInfo) {
            if (isOne(item.key)) block(item.offset.toFloat(), item.size.toFloat(), fill)
        }
        find(chosen)?.let { block(it.offset + slide.place, it.size + slide.length, mark.copy(alpha = slide.shown)) }
    }
}
