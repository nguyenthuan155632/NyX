package dev.nyx.android.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.Dp

/**
 * A small line drawing on a square of [viewport] units, with round caps and joins.
 * It has one colour, and a second one for what lies on top of a filled part.
 */
@Immutable
class Glyph(val viewport: Float, val stroke: Float, build: Builder.() -> Unit) {
    class Part(val path: Path, val filled: Boolean, val onTop: Boolean)

    val parts: List<Part> = Builder().apply(build).parts

    class Builder {
        val parts = mutableListOf<Part>()

        fun line(path: String, onTop: Boolean = false) {
            parts += Part(PathParser().parsePathString(path).toPath(), filled = false, onTop = onTop)
        }

        fun circle(x: Float, y: Float, radius: Float, filled: Boolean = false) {
            val path = Path().apply { addOval(Rect(Offset(x, y), radius)) }
            parts += Part(path, filled, onTop = false)
        }

        fun box(x: Float, y: Float, width: Float, height: Float, radius: Float) {
            val rect = RoundRect(Rect(x, y, x + width, y + height), CornerRadius(radius))
            parts += Part(Path().apply { addRoundRect(rect) }, filled = false, onTop = false)
        }
    }
}

/** Draws [glyph]. Without a [description] it is decoration, and a screen reader skips it. */
@Composable
fun GlyphIcon(
    glyph: Glyph,
    size: Dp,
    color: Color,
    modifier: Modifier = Modifier,
    onTop: Color = Color.Unspecified,
    description: String? = null,
) {
    Canvas(
        modifier
            .size(size)
            .clearAndSetSemantics {
                if (description != null) {
                    contentDescription = description
                    role = Role.Image
                }
            },
    ) { drawGlyph(glyph, color, onTop) }
}

fun DrawScope.drawGlyph(glyph: Glyph, color: Color, onTop: Color = color) {
    val line = Stroke(glyph.stroke, cap = StrokeCap.Round, join = StrokeJoin.Round)
    scale(size.width / glyph.viewport, pivot = Offset.Zero) {
        for (part in glyph.parts) {
            drawPath(part.path, if (part.onTop) onTop else color, style = if (part.filled) Fill else line)
        }
    }
}
