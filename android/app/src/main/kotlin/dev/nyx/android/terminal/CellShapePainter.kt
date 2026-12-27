package dev.nyx.android.terminal

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import androidx.core.graphics.withClip
import kotlin.math.floor
import kotlin.math.roundToInt

/** Draws [CellShape]s sharply: on whole pixels, so that neighbours meet without a seam. */
class CellShapePainter(private val grid: Grid, private val thin: Float) {
    private val fill = Paint()
    private val curve = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = thin
    }
    private val area = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()

    fun draw(canvas: Canvas, shape: CellShape, x: Float, y: Float, color: Int) {
        val left = x.roundToInt().toFloat()
        val right = (x + grid.cellWidth).roundToInt().toFloat()
        val bottom = y + grid.cellHeight
        fill.color = color
        curve.color = color
        area.color = color
        when (shape) {
            is CellShape.Blocks -> {
                fill.alpha = (fill.alpha * shape.alpha).roundToInt()
                for (part in shape.parts) {
                    canvas.drawRect(
                        (left + part.left * (right - left)).roundToInt().toFloat(),
                        y + (part.top * grid.cellHeight).roundToInt(),
                        (left + part.right * (right - left)).roundToInt().toFloat(),
                        y + (part.bottom * grid.cellHeight).roundToInt(),
                        fill,
                    )
                }
            }
            is CellShape.Arms -> if (shape.round) {
                drawCorner(canvas, shape, left, y, right, bottom)
            } else {
                drawArms(canvas, shape, left, y, right, bottom)
            }
            is CellShape.Dashes -> drawDashes(canvas, shape, left, y, right, bottom)
            is CellShape.Outline -> {
                path.rewind()
                for (line in shape.lines) line.forEachIndexed { index, corner ->
                    val toX = left + corner.x * (right - left)
                    val toY = y + corner.y * grid.cellHeight
                    if (index == 0) path.moveTo(toX, toY) else path.lineTo(toX, toY)
                }
                drawInside(canvas, shape.filled, left, y, right, bottom)
            }
            is CellShape.HalfDisc -> {
                val inset = if (shape.filled) 0f else thin / 2
                val width = right - left - inset
                val from = if (shape.right) left - width else left + inset
                path.rewind()
                path.addArc(from, y + inset, from + 2 * width, bottom - inset, if (shape.right) -90f else 90f, 180f)
                drawInside(canvas, shape.filled, left, y, right, bottom)
            }
        }
    }

    /** The [path], cut at the edges of the cell. */
    private fun drawInside(canvas: Canvas, filled: Boolean, left: Float, top: Float, right: Float, bottom: Float) {
        canvas.withClip(left, top, right, bottom) { drawPath(path, if (filled) area else curve) }
    }

    private fun drawDashes(canvas: Canvas, dashes: CellShape.Dashes, left: Float, top: Float, right: Float, bottom: Float) {
        val from = if (dashes.upright) top else left
        val step = (if (dashes.upright) bottom - top else right - left) / dashes.count
        val across = floor((if (dashes.upright) left + right - thin else top + bottom - thin) / 2)
        for (index in 0 until dashes.count) {
            val start = (from + (index + 0.2f) * step).roundToInt().toFloat()
            val end = maxOf((from + (index + 0.8f) * step).roundToInt().toFloat(), start + 1)
            for (shift in shifts(dashes.weight)) {
                val side = across + shift
                if (dashes.upright) canvas.drawRect(side, start, side + thin, end, fill) else canvas.drawRect(start, side, end, side + thin, fill)
            }
        }
    }

    private fun drawArms(canvas: Canvas, arms: CellShape.Arms, left: Float, top: Float, right: Float, bottom: Float) {
        // The middle line starts on a whole pixel and is [thin] wide.
        val x = floor((left + right - thin) / 2)
        val y = floor((top + bottom - thin) / 2)
        fun up(shift: Float) = reach(arms.up, shift, arms.down, arms.left, arms.right)
        fun down(shift: Float) = reach(arms.down, -shift, arms.up, arms.left, arms.right)
        fun left(shift: Float) = reach(arms.left, shift, arms.right, arms.up, arms.down)
        fun right(shift: Float) = reach(arms.right, -shift, arms.left, arms.up, arms.down)
        for (shift in shifts(arms.up)) canvas.drawRect(x + shift, top, x + shift + thin, y + thin + up(shift), fill)
        for (shift in shifts(arms.down)) canvas.drawRect(x + shift, y - down(shift), x + shift + thin, bottom, fill)
        for (shift in shifts(arms.left)) canvas.drawRect(left, y + shift, x + thin + left(shift), y + shift + thin, fill)
        for (shift in shifts(arms.right)) canvas.drawRect(x - right(shift), y + shift, right, y + shift + thin, fill)
    }

    /**
     * How far past the middle a stroke of an arm of this [weight] goes to meet the lines across it, which have the
     * weights [across] and [other]. [shift] is where the stroke lies, and [opposite] the arm on the other side.
     */
    private fun reach(weight: Int, shift: Float, opposite: Int, across: Int, other: Int): Float = when (maxOf(across, other)) {
        2 -> thin
        3 -> when {
            weight == 3 -> shift.coerceAtLeast(0f)
            // It hangs on the nearer of two lines that go on to both sides.
            opposite == 0 && across == 3 && other == 3 -> -1.5f * thin
            else -> 1.5f * thin
        }
        else -> 0f
    }

    /** Where the parallel strokes of a line lie: a heavy one is three that touch, a double one is two apart. */
    private fun shifts(weight: Int): List<Float> = when (weight) {
        1 -> listOf(0f)
        2 -> listOf(-thin, 0f, thin)
        3 -> listOf(-1.5f * thin, 1.5f * thin)
        else -> emptyList()
    }

    private fun drawCorner(canvas: Canvas, arms: CellShape.Arms, left: Float, top: Float, right: Float, bottom: Float) {
        val x = floor((left + right - thin) / 2) + thin / 2
        val y = floor((top + bottom - thin) / 2) + thin / 2
        val radius = (right - left) / 2
        val side = if (arms.right > 0) right else left
        val end = if (arms.down > 0) bottom else top
        path.rewind()
        path.moveTo(side, y)
        path.quadTo(x, y, x, if (arms.down > 0) y + radius else y - radius)
        path.lineTo(x, end)
        canvas.drawPath(path, curve)
    }
}
