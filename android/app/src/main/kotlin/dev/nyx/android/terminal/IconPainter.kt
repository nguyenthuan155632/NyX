package dev.nyx.android.terminal

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface

/**
 * Draws icons as large as their cells allow, but not higher than [tallest], in the middle of them. The font of the
 * icons knows nothing of the size of the cells.
 */
class IconPainter(face: Typeface, private val grid: Grid, private val tallest: Float) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = face
        isSubpixelText = true
        isLinearText = true
        hinting = Paint.HINTING_OFF
    }

    /** The size of the text, and where it begins from the upper left corner of its cells. */
    private class Place(val size: Float, val x: Float, val y: Float)

    private val places = HashMap<Pair<String, Int>, Place>()

    fun draw(canvas: Canvas, text: String, cells: Int, x: Float, y: Float, color: Int) {
        val place = places.getOrPut(text to cells) { place(text, cells * grid.cellWidth) }
        paint.textSize = place.size
        paint.color = color
        canvas.drawText(text, x + place.x, y + place.y, paint)
    }

    private fun place(text: String, room: Float): Place {
        paint.textSize = MEASURED
        val ink = Rect().also { paint.getTextBounds(text, 0, text.length, it) }
        if (ink.isEmpty) return Place(tallest, 0f, 0f)
        val scale = minOf(room / ink.width(), tallest / ink.height())
        return Place(
            size = MEASURED * scale,
            x = room / 2 - ink.exactCenterX() * scale,
            y = grid.cellHeight / 2 - ink.exactCenterY() * scale,
        )
    }

    private companion object {
        /** Large, as the measures are whole pixels. */
        const val MEASURED = 200f
    }
}
