package dev.nyx.android.terminal

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import kotlin.math.floor
import kotlin.math.roundToInt

/** Draws [CellShape]s sharply: on whole pixels, so that neighbours meet without a seam. */
class CellShapePainter(private val grid: Grid, private val thin: Float) {
    private val fill = Paint()
    private val curve = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = thin
    }
    private val path = Path()

    fun draw(canvas: Canvas, shape: CellShape, x: Float, y: Float, color: Int) {
        val left = x.roundToInt().toFloat()
        val right = (x + grid.cellWidth).roundToInt().toFloat()
        val bottom = y + grid.cellHeight
        fill.color = color
        curve.color = color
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
        }
    }

    private fun drawArms(canvas: Canvas, arms: CellShape.Arms, left: Float, top: Float, right: Float, bottom: Float) {
        // The middle line starts on a whole pixel and is [thin] wide.
        val x = floor((left + right - thin) / 2)
        val y = floor((top + bottom - thin) / 2)
        for (shift in shifts(arms.up)) canvas.drawRect(x + shift, top, x + shift + thin, y + thin + shift.coerceAtLeast(0f), fill)
        for (shift in shifts(arms.down)) canvas.drawRect(x + shift, y + shift.coerceAtMost(0f), x + shift + thin, bottom, fill)
        for (shift in shifts(arms.left)) canvas.drawRect(left, y + shift, x + thin + shift.coerceAtLeast(0f), y + shift + thin, fill)
        for (shift in shifts(arms.right)) canvas.drawRect(x + shift.coerceAtMost(0f), y + shift, right, y + shift + thin, fill)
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
