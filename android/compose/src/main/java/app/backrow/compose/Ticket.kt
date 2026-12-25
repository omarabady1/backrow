package app.backrow.compose

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What's printed on the ticket for a friend's code, and its paper: the Windows app's `ticket.rs`. */

/** Problems written on the pink paper. */
val InkDeep = Color(0xFF7D0F17)

/** How round the holes along the punched ends are, and about how far apart. */
private val Hole = 6.dp
private val HoleEvery = 22.dp

/** How round the notches at the ends of the tear are. */
private val Notch = 16.dp

/** How far under the paper its shadow lies. */
private val Shadow = 12.dp

private const val CODE = 8

/** The two parts of the ticket. They meet at the tear, and each has its other end punched. */
enum class Part { Main, Stub }

/**
 * How the ticket comes: it slides in as if from the box office's slot, its stub folds out along the
 * tear, the barcode is printed, and it comes to rest a little askew.
 */
class Opening {
    private val slide = Animatable(0f)
    private val fold = Animatable(0f)
    private val print = Animatable(0f)
    private val rest = Animatable(0f)
    private val dim = Animatable(0f)
    private val rip = Animatable(0f)
    private val fall = Animatable(0f)
    val printed get() = print.value

    /** How much of the page under it is dimmed, from 0 to 1. */
    val dimmed get() = dim.value

    /** How far down the screen the ticket's place is. */
    var top by mutableFloatStateOf(0f)

    suspend fun play() = coroutineScope {
        // Android's own switch for no animations makes this 0, and then the waiting goes too.
        val pace = coroutineContext[MotionDurationScale]?.scaleFactor ?: 1f
        suspend fun wait(millis: Int) = delay((millis * pace).toLong())
        launch { dim.animateTo(1f, settles(COMES)) }
        launch { slide.animateTo(1f, spring(0.86f, 190f)) }
        launch {
            wait(240)
            fold.animateTo(1f, spring(0.7f, 150f))
        }
        launch {
            wait(420)
            rest.animateTo(1f, spring(0.45f, 160f))
        }
        launch {
            wait(620)
            print.animateTo(1f, tween(480, easing = FastOutSlowInEasing))
        }
    }

    /** The way back: the stub folds up, and the ticket goes into the slot again. */
    suspend fun leave() = coroutineScope {
        val pace = coroutineContext[MotionDurationScale]?.scaleFactor ?: 1f
        launch { rest.animateTo(0f, settles(0.25f)) }
        launch { fold.animateTo(0f, tween(210, easing = FastOutSlowInEasing)) }
        launch {
            delay((130 * pace).toLong())
            launch { dim.animateTo(0f, tween(300, easing = LinearEasing)) }
            slide.animateTo(0f, tween(290, easing = FastOutLinearInEasing))
        }
    }

    /** They're in: the stub is torn off and drops, and the rest goes back up. */
    suspend fun tear() = coroutineScope {
        // Whatever it was still doing. The stub hangs down by now.
        launch { fold.snapTo(1f) }
        rip.animateTo(1f, tween(170, easing = FastOutSlowInEasing))
        launch { dim.animateTo(0f, tween(380, easing = LinearEasing)) }
        launch { fall.animateTo(1f, tween(560, easing = LinearEasing)) }
        slide.animateTo(0f, tween(430, delayMillis = 90, easing = FastOutLinearInEasing))
    }

    /** The whole ticket, which ends up turned by this many degrees. */
    fun whole(beside: Boolean, askew: Float) = Modifier.graphicsLayer {
        // Folded, it's only as tall as its main part.
        val tall = if (beside) size.height else size.height * 0.45f
        translationY = (slide.value - 1f) * (tall + top)
        rotationZ = askew * rest.value
    }

    /** The stub, hanging on the main part by the tear. */
    fun stub(beside: Boolean) = Modifier
        .graphicsLayer {
            val folded = (1f - fold.value) * 90f
            cameraDistance = 14f
            if (rip.value > 0f) {
                // From one end of the tear to the other, and then as things fall.
                transformOrigin = TransformOrigin(0f, if (beside) 1f else 0f)
                rotationZ = 7f * rip.value + 22f * fall.value
                translationY = 12.dp.toPx() * rip.value + 2200.dp.toPx() * fall.value * fall.value
                translationX = 60.dp.toPx() * fall.value
            } else if (beside) {
                transformOrigin = TransformOrigin(0f, 0.5f)
                rotationY = folded
            } else {
                transformOrigin = TransformOrigin(0.5f, 0f)
                rotationX = -folded
            }
            // Turned away from the light.
            val light = (1f - folded / 90f * 0.4f).coerceAtMost(1f)
            colorFilter = ColorFilter.lighting(Color(light, light, light), Color.Black)
            // Edge on there's nothing to see of it.
            alpha = if (fold.value < 0.01f) 0f else 1f
        }
}

@Composable
fun rememberOpening(): Opening {
    val opening = remember { Opening() }
    LaunchedEffect(Unit) { opening.play() }
    return opening
}

/** The paper under a part. `beside`: the stub is on the right of the main part, not under it. */
fun Modifier.paper(part: Part, beside: Boolean) = drawWithCache {
    val shape = outline(part, beside, size, Hole.toPx(), HoleEvery.toPx(), Notch.toPx())
    val notch = Notch.toPx()
    val one = 1.dp.toPx()
    onDrawBehind {
        translate(top = Shadow.toPx()) { drawPath(shape, Color.Black, 0.4f) }
        drawPath(shape, Ink.pink)
        if (part == Part.Main) return@onDrawBehind
        val along = if (beside) size.height else size.width
        fun across(at: Float, long: Float, thick: Float, color: Color) = if (beside) {
            drawRect(color, Offset(-thick / 2, at), Size(thick, long))
        } else {
            drawRect(color, Offset(at, -thick / 2), Size(long, thick))
        }
        // Over the main part's edge a little, or a thin line shows where the two meet.
        across(notch + one, along - 2 * (notch + one), 2 * one, Ink.pink)
        val from = 24.dp.toPx()
        val dash = 7.dp.toPx()
        val dashes = ((along - 2 * from) / (2 * dash)).toInt().coerceAtLeast(1)
        val every = (along - 2 * from) / dashes
        for (i in 0 until dashes) across(from + every * i, dash, 3 * one, Ink.page)
    }
}

/** The edge of a part: a rectangle, less the holes at one end and the notches at the other. */
private fun outline(
    part: Part,
    beside: Boolean,
    size: Size,
    hole: Float,
    holeEvery: Float,
    notch: Float,
): Path {
    // `x` goes from the punched end to the tear, and `y` along them.
    val long = if (beside) size.width else size.height
    val wide = if (beside) size.height else size.width
    val out = Path()
    fun cut(x: Float, y: Float, radius: Float) {
        val far = if (part == Part.Stub) long - x else x
        val middle = if (beside) Offset(far, y) else Offset(y, far)
        out.addOval(Rect(middle, radius))
    }
    val holes = (wide / holeEvery).roundToInt().coerceAtLeast(1)
    val every = wide / holes
    for (i in 0 until holes) cut(0f, every * (i + 0.5f), hole)
    cut(long, 0f, notch)
    cut(long, wide, notch)
    val all = Path().apply { addRect(Rect(Offset.Zero, size)) }
    return Path.combine(PathOperation.Difference, all, out)
}

/** Print stays in its place on the paper, however large the phone's letters are. */
@Composable
private fun Printed(content: @Composable () -> Unit) = CompositionLocalProvider(
    LocalDensity provides Density(LocalDensity.current.density, 1f),
    content = content,
)

/** "Admit one", up the side. */
@Composable
fun AdmitOne() = Printed {
    Row(
        Modifier
            .fillMaxHeight()
            .clearAndSetSemantics {},
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Text(
            "ADMIT ONE",
            // Turned to read upwards. That doesn't change the room it takes, so it's told what to.
            Modifier
                .size(30.dp, 150.dp)
                .requiredSize(150.dp, 30.dp)
                .rotate(-90f),
            Ink.accent,
            style = TextStyle(
                fontFamily = LocalLetters.current.loud,
                fontSize = 27.sp,
                lineHeight = 30.sp,
                letterSpacing = 1.6.sp,
            ),
            softWrap = false,
            textAlign = TextAlign.Center,
        )
        Rule(Modifier.width(2.dp).fillMaxHeight())
    }
}

@Composable
private fun Rule(modifier: Modifier) = Box(modifier.background(Ink.page))

/** The top line: whose ticket it is, and its number, which is the code. */
@Composable
fun TicketTop(typed: String) = Printed {
    Row(
        Modifier.clearAndSetSemantics {},
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Mark(Ink.accent, InkDeep, Ink.page)
        Words("BackRow", 16, Ink.page, 700, Modifier.weight(1f), oneLine = true)
        val number = spaced(ticketDigits(typed))
        Words("No. $number", 16, Color(0xFFA8151E), 700, oneLine = true)
    }
}

private val Details =
    listOf("Screen" to "Yours", "Row" to "Back", "Seat" to "Comfiest", "Price" to "Free")

/** Where to sit, between two lines. `tight`: there's little room for it. */
@Composable
fun TicketDetails(tight: Boolean) = Printed {
    Column(Modifier.clearAndSetSemantics {}) {
        val line = Modifier
            .fillMaxWidth()
            .height(2.dp)
        Rule(line)
        Row(
            Modifier
                .fillMaxWidth()
                .height(IntrinsicSize.Min),
            Arrangement.SpaceBetween,
        ) {
            for ((name, value) in Details) {
                Row {
                    val first = name == Details[0].first
                    if (!first) Rule(Modifier.width(2.dp).fillMaxHeight())
                    val before = if (tight) 7.dp else 10.dp
                    Column(Modifier.padding(if (first) 0.dp else before, 7.dp, before - 4.dp, 7.dp)) {
                        Words(name, if (tight) 11 else 13, Ink.page, oneLine = true)
                        Loud(value, if (tight) 18 else 21, color = Ink.page, most = 1)
                    }
                }
            }
        }
        Rule(line)
    }
}

/** The code as a barcode, as far as it's `printed`. It's as wide for every code. */
@Composable
fun Barcode(typed: String, opening: Opening) {
    val digits = ticketDigits(typed)
    val (bars, all) = remember(digits) { bars(digits) }
    Canvas(
        Modifier
            .fillMaxWidth()
            .height(54.dp)
            .clearAndSetSemantics {},
    ) {
        val unit = size.width / all
        clipRect(right = size.width * opening.printed) {
            for ((at, wide) in bars) {
                drawRect(Ink.page, Offset(at * unit, 0f), Size(wide * unit, size.height))
            }
        }
    }
}

/** A white box with an ink edge, for writing on the ticket. */
@Composable
fun OnTicket(
    name: String,
    value: TextFieldValue,
    hint: String,
    size: Int,
    tall: Int,
    modifier: Modifier = Modifier,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
    done: () -> Unit = {},
    change: (TextFieldValue) -> Unit,
) = BasicTextField(
    value,
    change,
    modifier
        .height(tall.dp)
        .clip(Corner)
        .background(Color.White)
        .border(3.dp, Ink.page, Corner)
        .semantics { contentDescription = name },
    singleLine = true,
    textStyle = TextStyle(
        color = Ink.page,
        fontFamily = LocalLetters.current.plain,
        fontWeight = FontWeight(700),
        fontSize = size.sp,
        textDirection = TextDirection.Content,
    ),
    cursorBrush = SolidColor(Ink.accent),
    keyboardOptions = keyboard,
    keyboardActions = KeyboardActions { done() },
    decorationBox = { field ->
        Box(Modifier.padding(horizontal = 14.dp), Alignment.CenterStart) {
            if (value.text.isEmpty()) {
                Words(hint, size, Color(0xFF8C6361), 700, oneLine = true)
            }
            field()
        }
    },
)

// ---- the code: `code_digits`, `typed_code` and `spaced` in the Windows app's `protocol.rs` ----

/** The digits of a code, however it's written. Null when there's anything else in it. */
fun codeDigits(typed: String): String? {
    val digits = StringBuilder()
    for (c in typed) {
        val filler = c.isWhitespace() || c.isISOControl() || c in "-–—" ||
            Character.getType(c) == Character.FORMAT.toInt()
        if (!filler) digits.append(c.digitToIntOrNull() ?: return null)
    }
    return digits.toString()
}

fun spaced(code: String) =
    if (code.length > CODE / 2) "${code.take(CODE / 2)} ${code.drop(CODE / 2)}" else code

/** A code that's being typed, as the field should show it, and where the caret goes. */
fun typedCode(typed: String, caret: Int): Pair<String, Int>? {
    val digits = codeDigits(typed) ?: return null
    val before = codeDigits(typed.take(caret))?.length ?: return null
    return spaced(digits) to before + if (before > CODE / 2) 1 else 0
}

/** A link that's typed by hand isn't whole before its secret has its 22 letters. */
private val InviteLink = Regex("""/r/([0-9A-Z]{6})/?#t=([\w-]{22,})""")

/** The invite link in what was pasted, which may have a friend's words around it. */
fun inviteLink(pasted: String): String? =
    InviteLink.find(pasted)?.destructured?.let { (room, token) -> "backrow://r/$room#t=$token" }

/** The digits typed so far, with zeros for the rest. */
private fun ticketDigits(typed: String) =
    codeDigits(typed).orEmpty().take(CODE).padEnd(CODE, '0')

/** Which of a digit's five bars are wide, in the Interleaved 2 of 5 code that tickets use. */
private val Wide = listOf(
    "00110", "10001", "01001", "11000", "00101", "10100", "01100", "00011", "10010", "01010",
)

/** A real barcode: where its bars start and how wide they are, and how wide it is in total. */
private fun bars(digits: String): Pair<List<Pair<Float, Float>>, Float> {
    fun width(c: Char) = if (c == '1') 3f else 1f
    // Bars and the gaps between them take turns. The first digit of a pair is in the bars, the
    // second in the gaps.
    val widths = mutableListOf(1f, 1f, 1f, 1f)
    for (pair in digits.chunked(2)) {
        for ((bar, gap) in Wide[pair[0] - '0'].zip(Wide[pair[1] - '0'])) {
            widths += width(bar)
            widths += width(gap)
        }
    }
    widths += listOf(3f, 1f, 1f)
    var at = 0f
    val bars = widths.chunked(2).map { pair -> (at to pair[0]).also { at += pair.sum() } }
    return bars to at
}
