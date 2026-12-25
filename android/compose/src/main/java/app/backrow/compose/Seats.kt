package app.backrow.compose

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp

/** Cinema seats from behind, with people in them: the Windows app's `seats.rs`. */
private object Shapes {
    /** On a square 200 wide with the neck at about 80. */
    val heads = listOf(
        // Short hair.
        "M100 6a32 34 0 0 1 32 34q0 24-14 40h-36q-14-16-14-40a32 34 0 0 1 32-34z",
        // A bun.
        "M100 16a30 32 0 0 1 30 32q0 18-12 32h-36q-12-14-12-32a30 32 0 0 1 30-32z" +
            "M83 13a17 13 0 1 1 34 0a17 13 0 1 1-34 0z",
        // A scarf.
        "M100 4a36 38 0 0 1 36 40q2 24 14 42h-100q12-18 14-42a36 38 0 0 1 36-40z",
        // Headphones.
        "M100 14a30 32 0 0 1 30 32q0 20-12 34h-36q-12-14-12-34a30 32 0 0 1 30-32z" +
            "M61 46a39 40 0 0 1 78 0h-9a30 32 0 0 0-60 0z" +
            "M56 40q0-6 6-6h10v32h-10q-6 0-6-6z" +
            "M128 34h10q6 0 6 6v20q0 6-6 6h-10z",
        // A ponytail.
        "M100 8a31 33 0 0 1 31 33q0 22-13 39h-36q-13-17-13-39a31 33 0 0 1 31-33z" +
            "M120 14q34-10 42 24q4 24-10 44q-2-26-24-38z",
    ).map(::shape)
    val back = shape("M28 168V104q0-44 44-44h56q44 0 44 44V168z")
    val pad = shape("M46 168V108q0-30 30-30h48q30 0 30 30V168z")
    val arms = shape(
        "M4 168v-18q0-14 14-14h6q14 0 14 14v18z" +
            "M162 168v-18q0-14 14-14h6q14 0 14 14v18z",
    )

    private fun shape(path: String): Path = PathParser().parsePathString(path).toPath()
}

/** How tall a seat is, for its width. */
const val SEAT_TALL = 0.84f

/**
 * The head of everyone in a row, in order. It's always the same one for the same person, on a PC
 * too, unless someone before them has it.
 */
fun heads(ids: List<String>): List<Int> {
    val all = Shapes.heads.size
    val taken = mutableListOf<Int>()
    for (id in ids) {
        val hash = id.encodeToByteArray().fold(7) { hash, b -> hash * 31 + (b.toInt() and 0xff) }
        val first = (hash.toUInt() % all.toUInt()).toInt()
        taken += (0 until all).map { (first + it) % all }.find { it !in taken } ?: first
    }
    return taken
}

/** How far down behind the seat a head goes. */
private const val DOWN = 96f

/**
 * A seat, with a head over it when it's taken. A pink one stands out from the row. Whoever comes
 * while it's on screen sits up in it, and whoever goes ducks behind it.
 */
@Composable
fun Seat(head: Int?, pink: Boolean, width: Dp, modifier: Modifier = Modifier) {
    val comes = LocalArriving.current
    val up = remember { Animatable(if (head != null && !comes) 1f else 0f) }
    LaunchedEffect(head != null) {
        if (head != null) up.animateTo(1f, spring(0.65f, 190f)) else up.animateTo(0f, settles(GENTLY))
    }
    var last by remember { mutableStateOf(head) }
    if (head != null) last = head
    val (back, pad, arms) = remember(pink) {
        val middle = Color(0xFFE0444B)
        if (pink) {
            listOf(Ink.pink, Color(0xFFFFB3A8), middle)
        } else {
            listOf(Ink.accent, middle, Color(0xFF7D0F17))
        }
    }
    Canvas(modifier.size(width, width * SEAT_TALL)) {
        scale(size.width / 200f, pivot = Offset.Zero) {
            val shown = last
            if (shown != null && up.value > 0.02f) {
                clipRect(top = -40f, right = 200f, bottom = 200f * SEAT_TALL) {
                    translate(top = (1f - up.value) * DOWN) {
                        drawPath(Shapes.heads[shown], Ink.pink)
                    }
                }
            }
            drawPath(Shapes.back, back)
            drawPath(Shapes.pad, pad)
            drawPath(Shapes.arms, arms)
        }
    }
}
