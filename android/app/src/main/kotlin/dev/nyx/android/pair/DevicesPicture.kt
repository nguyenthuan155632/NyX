package dev.nyx.android.pair

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx

enum class Meeting { Searching, Met, Apart }

/** The phone and the Mac, with what happens between them. Decoration: the headline below says the same. */
@Composable
fun DevicesPicture(meeting: Meeting) {
    val colors = Nyx.colors
    Row(
        Modifier
            .background(colors.sunken, RoundedCornerShape(32.dp))
            .padding(horizontal = 26.dp, vertical = 44.dp),
        horizontalArrangement = Arrangement.spacedBy(18.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Canvas(Modifier.size(54.dp, 84.dp)) {
            device(Offset(3f, 2f), Size(48f, 80f), 11f, colors.card, colors.ink)
            drawRoundRect(colors.muted, dp(21f, 73f), dpSize(12f, 2.5f), CornerRadius(1.2.dp.toPx()))
        }
        when (meeting) {
            Meeting.Searching -> TravellingDots()
            Meeting.Met -> Between(Glyphs.Tick, 40, colors.good)
            Meeting.Apart -> Between(Glyphs.Cross, 36, colors.bad)
        }
        Canvas(Modifier.size(122.dp, 84.dp)) {
            device(Offset(15f, 6f), Size(92f, 62f), 8f, colors.card, colors.ink)
            drawLine(colors.ink, dp(4f, 76f), dp(118f, 76f), 5.dp.toPx(), StrokeCap.Round)
        }
    }
}

@Composable
private fun Between(glyph: Glyph, size: Int, color: Color) = GlyphIcon(glyph, size.dp, color)

/** Four dots; the bright one runs from the phone to the Mac. */
@Composable
private fun TravellingDots() {
    val transition = rememberInfiniteTransition(label = "dots")
    val head by transition.animateFloat(
        initialValue = 0f,
        targetValue = DOTS.toFloat(),
        animationSpec = infiniteRepeatable(tween(durationMillis = 1_400, easing = LinearEasing)),
        label = "head",
    )
    val color = Nyx.colors.busy
    Canvas(Modifier.size(49.dp, 7.dp)) {
        repeat(DOTS) { dot ->
            drawCircle(color, 3.5.dp.toPx(), dp(3.5f + dot * 14f, 3.5f), alpha = dotAlpha(dot, head))
        }
    }
}

private const val DOTS = 4
private val Fade = floatArrayOf(1f, 0.7f, 0.45f, 0.25f, 1f)

/** Full strength at [head], weaker the further a dot is ahead of it. */
internal fun dotAlpha(dot: Int, head: Float): Float {
    val ahead = (dot - head).mod(DOTS.toFloat())
    val step = ahead.toInt().coerceAtMost(DOTS - 1)
    return Fade[step] + (Fade[step + 1] - Fade[step]) * (ahead - step)
}

private fun DrawScope.device(at: Offset, size: Size, radius: Float, fill: Color, line: Color) {
    val corner = CornerRadius(radius.dp.toPx())
    drawRoundRect(fill, dp(at.x, at.y), dpSize(size.width, size.height), corner)
    drawRoundRect(line, dp(at.x, at.y), dpSize(size.width, size.height), corner, Stroke(2.5.dp.toPx()))
}

private fun DrawScope.dp(x: Float, y: Float) = Offset(x.dp.toPx(), y.dp.toPx())

private fun DrawScope.dpSize(width: Float, height: Float) = Size(width.dp.toPx(), height.dp.toPx())
