package dev.nyx.android.terminal.pictures

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import androidx.compose.ui.graphics.toArgb
import dev.nyx.android.link.TermRun
import dev.nyx.android.terminal.TermFont
import dev.nyx.android.terminal.TermPalette
import dev.nyx.android.terminal.Viewport
import kotlin.math.roundToInt

/** Draws the pictures of a terminal into their cells. It makes nothing new while it does. */
class PicturePainter(palette: TermPalette, private val font: TermFont, private val more: (Int) -> String) {
    private val area = PictureArea()
    private val place = RectF()
    private val paint = Paint()

    /** Of one that is not there yet. One that cannot be had leaves its room empty. */
    private val ground = Paint().apply { color = palette.placeholder.copy(alpha = WAITING).toArgb() }

    /** Those [behind] the text, or those over it. */
    fun draw(canvas: Canvas, near: List<Inlaid>, shots: PaneShots?, view: Viewport, width: Int, cols: Int, behind: Boolean) {
        for (index in near.indices) {
            val one = near[index]
            if (one.placed.z < 0 != behind || !area.find(one, view, width, cols)) continue
            val bitmap = shots?.bitmap(one.placed.id)
            val cut = area.isCut
            if (cut) {
                canvas.save()
                canvas.clipRect(area.fromX, area.fromY, area.toX, area.toY)
            }
            if (bitmap != null) draw(canvas, bitmap) else if (shots?.failed(one.placed.id) != true) canvas.drawRect(area.left, area.top, area.right, area.bottom, ground)
            if (cut) canvas.restore()
        }
    }

    private fun draw(canvas: Canvas, bitmap: Bitmap) {
        place.set(area.left, area.top, area.right, area.bottom)
        paint.isFilterBitmap = place.width() != bitmap.width.toFloat() || place.height() != bitmap.height.toFloat()
        canvas.drawBitmap(bitmap, null, place, paint)
    }

    private val hintGround = Paint().apply { color = palette.placeholder.toArgb() }
    private val hintColor = palette.text
    private val plain = TermRun("")
    private val hints = HashMap<Int, String>()

    /** Says at its cell how many pictures more there are than the Mac told of. */
    fun drawHint(canvas: Canvas, hint: LeftOut, view: Viewport, width: Int) {
        val y = view.y(hint.line).roundToInt().toFloat()
        if (y >= view.height || y + view.grid.cellHeight <= 0) return
        val text = hints.getOrPut(hint.count) { more(hint.count) }
        val paint = font.paint(plain, hintColor)
        // Beside the view it would say nothing to anybody.
        val wide = (text.length + 2) * view.grid.cellWidth
        val x = view.grid.x(hint.col).coerceAtMost(view.pan + width - wide).coerceAtLeast(view.pan)
        canvas.drawRect(x, y, x + wide, y + view.grid.cellHeight, hintGround)
        canvas.drawText(text, x + view.grid.cellWidth, y + font.baseline, paint)
    }

    private companion object {
        const val WAITING = 0.6f
    }
}

/** Whether any of these is behind the text. */
fun List<Inlaid>.anyBehind(): Boolean {
    for (index in indices) if (this[index].placed.z < 0) return true
    return false
}
