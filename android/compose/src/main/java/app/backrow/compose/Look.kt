package app.backrow.compose

import android.content.res.AssetManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The Windows app's colours, from `ink` in its `widgets.rs`. */
object Ink {
    val text = Color(0xFFFFFFFF)
    val muted = Color(0xFFFFD3CD)
    val faint = Color(0xFFD9A09B)
    val page = Color(0xFF2A070B)
    val accent = Color(0xFFC81E27)
    val pink = Color(0xFFFFD3CD)
    val warning = Color(0xFFF2B84B)
    val raised = Color(0xFF4A1117)
    val waiting = Color(0xFF3B0C12)
    val night = Color(0xFF180306)
}

/** The drawings on buttons, from `icon` there. */
object Icon {
    const val PLAY = "M8 5.5v13a1 1 0 0 0 1.5.86l11-6.5a1 1 0 0 0 0-1.72l-11-6.5A1 1 0 0 0 8 5.5z"
    const val PAUSE = "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z"
    const val BACK = "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5"
    const val FORWARD = "M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5"
    const val LEFT = "M14.5 5.5L8 12l6.5 6.5"
    const val MINUS = "M6 12h12"
    const val PLUS = "M6 12h12M12 6v12"
    const val CHAT =
        "M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z"
    const val CHECK = "M5 12.5l4.5 4.5L19 7"
    const val CLOSE = "M6 6l12 12M18 6L6 18"
    const val SEARCH = "M4.5 11a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0-13 0M16 16l4.5 4.5"
    const val HOME = "M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z"
    const val LIST = "M7 4h10a1 1 0 0 1 1 1v15l-6-4.5L6 20V5a1 1 0 0 1 1-1z"
    const val PEOPLE =
        "M5.5 8a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0M2.5 20a6.5 6.5 0 0 1 13 0M16 4.7a3.5 3.5 0 0 1 0 6.6M18 14a6.5 6.5 0 0 1 3.5 6"
    const val ADDONS = "M4 4h7v7H4zM4 13h7v7H4zM13 13h7v7h-7zM16.5 4v7M13 7.5h7"
    const val SETTINGS =
        "M4 7h9M19 7h1M4 17h1M11 17h9M13 7a3 3 0 1 0 6 0a3 3 0 1 0-6 0M5 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0"
    const val SWAP = "M4 8h14M14.5 4.5L18 8l-3.5 3.5M20 16H6M9.5 12.5L6 16l3.5 3.5"
    const val EPISODES = "M4 6h16M4 12h9M4 18h9M16.5 12.5v7l5-3.5z"
    const val PREVIOUS = "M18 6.5v11l-9-5.5zM5.5 6v12"
    const val NEXT = "M6 6.5v11l9-5.5zM18.5 6v12"
    const val DOWNLOAD = "M12 4v11M7.5 11l4.5 4.5L16.5 11M5 20h14"
    const val TRACKS =
        "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7 12.5h4M13.5 12.5H17M7 15.5h7"
}

val CORNER = 8.dp
val Corner = RoundedCornerShape(CORNER)

class Letters(assets: AssetManager) {
    @OptIn(ExperimentalTextApi::class)
    val plain = FontFamily(
        listOf(400, 500, 600, 700).map {
            Font(
                "SchibstedGrotesk.ttf",
                assets,
                FontWeight(it),
                variationSettings = FontVariation.Settings(FontVariation.weight(it)),
            )
        },
    )
    val loud = FontFamily(Font("Anton.ttf", assets))
}

val LocalLetters = staticCompositionLocalOf<Letters> { error("No letters yet") }

@Composable
fun Words(
    line: String,
    size: Int,
    color: Color = Ink.muted,
    weight: Int = 400,
    modifier: Modifier = Modifier,
    oneLine: Boolean = false,
    clock: Boolean = false,
    /** The most lines it may take. */
    most: Int = if (oneLine) 1 else Int.MAX_VALUE,
    align: TextAlign = TextAlign.Unspecified,
) = Text(
    line,
    modifier,
    color = color,
    style = TextStyle(
        fontFamily = LocalLetters.current.plain,
        fontWeight = FontWeight(weight),
        fontSize = size.sp,
        lineHeight = (size * 1.43f).sp,
        textDirection = TextDirection.Content,
        textAlign = align,
        // Digits of one width, so that a running time doesn't shake.
        fontFeatureSettings = if (clock) "tnum" else null,
    ),
    maxLines = most,
    overflow = TextOverflow.Ellipsis,
)

/** [size], or as much smaller as the longest of these [words] needs to have [room] in one piece. */
@Composable
fun fitting(words: List<String>, size: Int, room: Dp, family: FontFamily, weight: Int = 400): Int {
    val measure = rememberTextMeasurer()
    val px = with(LocalDensity.current) { room.toPx() }
    return remember(words, size, px, measure) {
        val style = TextStyle(
            fontFamily = family,
            fontWeight = FontWeight(weight),
            fontSize = size.sp,
        )
        val longest = words.maxOf { measure.measure(it, style, softWrap = false).size.width }
        // Its letters get narrower a little less than their size does.
        if (longest <= px) size else (size * px / longest * 0.98f).toInt().coerceAtLeast(8)
    }
}

/** The name of a movie or show. Its words stay in one piece, in smaller letters where needed. */
@Composable
fun Named(name: String, size: Int, modifier: Modifier = Modifier, most: Int = Int.MAX_VALUE) =
    BoxWithConstraints(modifier) {
        val words = remember(name) { name.uppercase().split(' ') }
        Loud(name, fitting(words, size, maxWidth, LocalLetters.current.loud), most = most)
    }

/** A heading in the website's tall poster letters. */
@Composable
fun Loud(
    line: String,
    size: Int,
    modifier: Modifier = Modifier,
    color: Color = Ink.text,
    most: Int = Int.MAX_VALUE,
    align: TextAlign = TextAlign.Unspecified,
) = Text(
    line.uppercase(),
    modifier,
    color = color,
    style = TextStyle(
        fontFamily = LocalLetters.current.loud,
        fontSize = size.sp,
        lineHeight = (size * 1.08f).sp,
        textDirection = TextDirection.Content,
        textAlign = align,
    ),
    maxLines = most,
    overflow = TextOverflow.Ellipsis,
)

@Composable
fun Drawing(path: String, size: Dp, color: Color, filled: Boolean = false) {
    val shape = remember(path) { PathParser().parsePathString(path).toPath() }
    Canvas(Modifier.size(size)) {
        scale(this.size.width / 24f, pivot = Offset.Zero) {
            if (filled) {
                drawPath(shape, color)
            } else {
                drawPath(shape, color, style = Stroke(1.6f, cap = StrokeCap.Round))
            }
        }
    }
}

/** The two rows of seats before a screen. */
@Composable
fun Mark(screen: Color = Ink.pink, back: Color = Ink.accent, front: Color = Ink.accent) {
    val drawings = remember(screen, back, front) {
        fun seats(y: Int) = listOf("3", "9.5", "16").joinToString("") { "M$it ${y}h5v4h-5z" }
        listOf(
            "M4 2h16a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" to screen,
            seats(12) to back,
            seats(18) to front,
        ).map { (path, color) -> PathParser().parsePathString(path).toPath() to color }
    }
    Canvas(Modifier.size(30.dp)) {
        scale(size.width / 24f, pivot = Offset.Zero) {
            for ((shape, color) in drawings) drawPath(shape, color)
        }
    }
}

enum class Paint(val fill: Color, val words: Color) {
    Red(Ink.accent, Ink.text),
    Pink(Ink.pink, Ink.page),
    Dark(Ink.raised, Ink.text),
}

@Composable
fun WideButton(
    label: String,
    paint: Paint,
    modifier: Modifier = Modifier.fillMaxWidth(),
    press: () -> Unit,
) = Box(
    modifier
        .height(52.dp)
        .clip(Corner)
        .background(paint.fill)
        .clickable(role = Role.Button, onClick = press)
        .padding(horizontal = 16.dp),
    contentAlignment = Alignment.Center,
) { Words(label, 15, paint.words, 700, align = TextAlign.Center) }

/** A flat dark block, as the website's pages are laid out in. */
@Composable
fun Block(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Corner)
        .background(Ink.waiting)
        .padding(24.dp),
    Arrangement.spacedBy(14.dp),
    content = content,
)

/** A box to write in. `name` is what a screen reader calls it. */
@Composable
fun Entry(
    name: String,
    value: String,
    hint: String,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
    done: () -> Unit = {},
    button: (@Composable () -> Unit)? = null,
    modifier: Modifier = Modifier,
    change: (String) -> Unit,
) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 48.dp)
        .clip(Corner)
        .background(Ink.raised),
    verticalAlignment = Alignment.CenterVertically,
) {
    BasicTextField(
        value,
        change,
        modifier
            .weight(1f)
            .padding(16.dp, 12.dp)
            .semantics { contentDescription = name },
        singleLine = true,
        textStyle = TextStyle(
            color = Ink.text,
            fontFamily = LocalLetters.current.plain,
            fontSize = 16.sp,
            textDirection = TextDirection.Content,
        ),
        cursorBrush = SolidColor(Ink.pink),
        keyboardOptions = keyboard,
        keyboardActions = KeyboardActions { done() },
        decorationBox = { field ->
            if (value.isEmpty()) Words(hint, 16, Ink.faint, oneLine = true)
            field()
        },
    )
    button?.invoke()
}

@Composable
fun Field(
    name: String,
    value: String,
    hint: String,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
    done: () -> Unit = {},
    button: (@Composable () -> Unit)? = null,
    modifier: Modifier = Modifier,
    label: Color = Ink.muted,
    change: (String) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    // The field itself says its name to a screen reader.
    Words(name, 13, label, 500, Modifier.clearAndSetSemantics {})
    Entry(name, value, hint, keyboard, done, button, modifier, change)
}
