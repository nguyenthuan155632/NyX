package dev.nyx.android.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

/** How two agents stand to one point. Each is another shape, so that colour is never the only sign. */
enum class Thread(val sign: String) {
    /** One line. */
    Agreed("="),

    /** One line with a notch: agreed, with a concern. */
    Concern("=!"),

    /** Close together, with ties. */
    Nearly("~"),

    /** A lens. */
    Disputed("<>"),
    OnlyFirst("<"),
    OnlySecond(">"),

    /** A gap in both. */
    Open("?"),

    /** A line from the edge: the person decided. */
    Yours("+"),
    Later("-"),

    /** A crack: what it rests on changed. */
    Shaken("!"),
    Rejected("x");

    companion object {
        /** A sign of a newer Mac is drawn as an open point. */
        fun of(sign: String): Thread = entries.find { it.sign == sign } ?: Open
    }
}

/** What [ThreadRail] draws beside one row. Above the [first] and below the [last] there is nothing. */
@Immutable
data class ThreadKnot(val thread: Thread, val first: Boolean = false, val last: Boolean = false)

/**
 * Two threads, one of each agent, and how they meet at a row. Put it at the left of every row of a list, with no space
 * between them, so that the pieces make one figure from the top to the bottom. It is decoration: the row says the same.
 */
@Composable
fun ThreadRail(knot: ThreadKnot, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Canvas(modifier.width(RailThreads).fillMaxHeight()) { knot(knot, colors.seatA, colors.seatB, colors.ink, colors.accent) }
}

val RailThreads = 28.dp

private fun DrawScope.knot(knot: ThreadKnot, a: Color, b: Color, both: Color, person: Color) {
    val middle = size.height / 2
    val half = minOf(13.dp.toPx(), middle)
    val (left, centre, right) = listOf(8.dp.toPx(), 14.dp.toPx(), 20.dp.toPx())
    val top = middle - half
    val bottom = middle + half
    if (!knot.first) {
        line(a, left, 0f, left, top)
        line(b, right, 0f, right, top)
    }
    if (!knot.last) {
        line(a, left, bottom, left, size.height)
        line(b, right, bottom, right, size.height)
    }
    fun meet(at: Float = half * 0.55f) {
        bend(a, left, top, centre, middle - at)
        bend(b, right, top, centre, middle - at)
        line(both, centre, middle - at, centre, middle + at, 3f)
        bend(a, centre, middle + at, left, bottom)
        bend(b, centre, middle + at, right, bottom)
    }
    fun apart(by: Float) {
        bow(a, left, left - by, top, bottom)
        bow(b, right, right + by, top, bottom)
    }
    when (knot.thread) {
        Thread.Agreed -> meet()
        Thread.Concern -> {
            meet()
            line(both, centre, middle, centre + 5.dp.toPx(), middle - 3.dp.toPx())
        }
        Thread.Nearly -> {
            apart(-4.dp.toPx())
            for (y in listOf(-3.dp.toPx(), 3.dp.toPx())) line(both, left + 2.dp.toPx(), middle + y, right - 2.dp.toPx(), middle + y, 1.5f)
        }
        Thread.Disputed -> apart(9.dp.toPx())
        Thread.OnlyFirst -> {
            line(a, left, top, left, bottom, 3f)
            dashed(b, right, top, bottom)
        }
        Thread.OnlySecond -> {
            dashed(a, left, top, bottom)
            line(b, right, top, right, bottom, 3f)
        }
        Thread.Open -> for ((color, x) in listOf(a to left, b to right)) {
            line(color, x, top, x, middle - half * 0.5f)
            line(color, x, middle + half * 0.5f, x, bottom)
        }
        Thread.Yours -> {
            meet()
            line(person, centre, middle, size.width, middle, 3f)
            drawCircle(person, 3.5.dp.toPx(), Offset(centre, middle))
        }
        Thread.Later -> {
            dashed(a, left, top, bottom)
            dashed(b, right, top, bottom)
        }
        Thread.Shaken -> {
            bend(a, left, top, centre, middle - half * 0.55f)
            bend(b, right, top, centre, middle - half * 0.55f)
            val step = half * 0.55f / 2
            val zigzag = listOf(-2 * step to 0f, -step to 4.dp.toPx(), 0f to -4.dp.toPx(), step to 4.dp.toPx(), 2 * step to 0f)
            zigzag.zipWithNext { (y, x), (nextY, nextX) -> line(both, centre + x, middle + y, centre + nextX, middle + nextY) }
            bend(a, centre, middle + half * 0.55f, left, bottom)
            bend(b, centre, middle + half * 0.55f, right, bottom)
        }
        Thread.Rejected -> {
            line(a, left, top, left, bottom)
            line(b, right, top, right, bottom)
            for (y in listOf(-5.dp.toPx(), 0f, 5.dp.toPx())) line(both, left - 3.dp.toPx(), middle + y + 3.dp.toPx(), right + 3.dp.toPx(), middle + y - 3.dp.toPx(), 1.5f)
        }
    }
}

private fun DrawScope.line(color: Color, fromX: Float, fromY: Float, toX: Float, toY: Float, width: Float = 2f) =
    drawLine(color, Offset(fromX, fromY), Offset(toX, toY), width.dp.toPx(), StrokeCap.Round)

private fun DrawScope.dashed(color: Color, x: Float, top: Float, bottom: Float) =
    drawLine(color, Offset(x, top), Offset(x, bottom), 2.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 3.dp.toPx())))

private fun DrawScope.bend(color: Color, fromX: Float, fromY: Float, toX: Float, toY: Float) = drawPath(
    Path().apply {
        moveTo(fromX, fromY)
        val halfway = (fromY + toY) / 2
        cubicTo(fromX, halfway, toX, halfway, toX, toY)
    },
    color,
    style = Stroke(2.dp.toPx(), cap = StrokeCap.Round),
)

/** From [top] to [bottom] at [x], by way of [out] in the middle. */
private fun DrawScope.bow(color: Color, x: Float, out: Float, top: Float, bottom: Float) {
    val middle = (top + bottom) / 2
    bend(color, x, top, out, middle)
    bend(color, out, middle, x, bottom)
}
