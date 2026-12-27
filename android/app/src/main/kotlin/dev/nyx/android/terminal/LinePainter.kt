package dev.nyx.android.terminal

import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import dev.nyx.android.link.TermCursor
import dev.nyx.android.link.TermRun
import kotlin.math.roundToInt

/** Draws lines of cells. It is made once for a font size and a palette. */
class LinePainter(private val font: TermFont, private val palette: TermPalette) {
    private val grid = font.grid
    private val shapes = CellShapePainter(grid, font.thin)
    private val fill = Paint()

    /** One line with its top edge at [y]. [selected] are the columns of it that are selected. */
    fun drawLine(canvas: Canvas, pieces: List<Piece>, y: Float, selected: IntRange?) {
        drawBehind(canvas, pieces, y, selected)
        drawText(canvas, pieces, y)
    }

    /** What is behind the text of a line. */
    fun drawBehind(canvas: Canvas, pieces: List<Piece>, y: Float, selected: IntRange?) {
        drawGrounds(canvas, pieces, y)
        if (selected != null) fillCells(canvas, selected.first, selected.last + 1, y, palette.selection)
    }

    fun drawText(canvas: Canvas, pieces: List<Piece>, y: Float) {
        for (piece in pieces) drawPiece(canvas, piece, y, piece.run.textColor())
    }

    /** Neighbours of the same colour are one area. */
    private fun drawGrounds(canvas: Canvas, pieces: List<Piece>, y: Float) {
        var from = 0
        var to = 0
        var ground: Color? = null
        for (piece in pieces) {
            val color = piece.run.background()
            if (color != ground || piece.col != to) {
                ground?.let { fillCells(canvas, from, to, y, it) }
                from = piece.col
                ground = color
            }
            to = piece.end
        }
        ground?.let { fillCells(canvas, from, to, y, it) }
    }

    fun drawCursor(canvas: Canvas, cursor: TermCursor, pieces: List<Piece>, y: Float) {
        val under = pieces.find { cursor.col in it.col until it.end }
        val from = if (under?.single == true) under.col else cursor.col
        val to = if (under?.single == true) under.end else cursor.col + 1
        val left = grid.x(from)
        val right = grid.x(to)
        // A little lower than the line, as high as the letters need.
        val top = y + grid.cellHeight * 2 / 19
        val bottom = y + grid.cellHeight * 18 / 19
        fill.color = palette.cursor.toArgb()
        when (cursor.shape) {
            TermCursor.Shape.Bar -> canvas.drawRect(left, top, left + 2 * font.thin, bottom, fill)
            TermCursor.Shape.Underline -> canvas.drawRect(left, bottom - 2 * font.thin, right, bottom, fill)
            TermCursor.Shape.Block -> {
                canvas.drawRect(left, top, right, bottom, fill)
                if (under == null) return
                val covered = if (under.single) under else Piece(under.text.substring(from - under.col, to - under.col), from, 1, under.run, false)
                drawPiece(canvas, covered, y, palette.background)
            }
        }
    }

    private fun drawPiece(canvas: Canvas, piece: Piece, y: Float, color: Color) {
        val x = grid.x(piece.col)
        val shape = if (piece.single) cellShape(piece.text) else null
        if (shape != null) {
            shapes.draw(canvas, shape, x, y, color.toArgb())
        } else if (piece.text.isNotBlank()) {
            if (piece.single) {
                drawSingle(canvas, piece.text, piece.cells, piece.run, x, y, color)
            } else if (font.hasAll(piece.text)) {
                canvas.drawText(piece.text, x, y + font.baseline, font.paint(piece.run, color))
            } else {
                piece.text.forEachIndexed { index, char ->
                    if (!char.isWhitespace()) drawSingle(canvas, char.toString(), 1, piece.run, grid.x(piece.col + index), y, color)
                }
            }
        }
        if (piece.run.underline) line(canvas, piece, y + font.baseline + 2 * font.thin, color)
        if (piece.run.strike) line(canvas, piece, y + grid.cellHeight / 2, color)
    }

    /** One character, with the font that has it. */
    private fun drawSingle(canvas: Canvas, text: String, cells: Int, run: TermRun, x: Float, y: Float, color: Color) {
        val drawn = font.drawn(text)
        if (font.isIcon(drawn)) font.drawIcon(canvas, drawn.text, cells, x, y, color)
        else drawFitted(canvas, drawn.text, cells, x, y, font.paint(run, color, drawn.face))
    }

    /** In the middle of its cells, and made narrower when another font draws it wider than they are. */
    private fun drawFitted(canvas: Canvas, text: String, cells: Int, x: Float, y: Float, paint: Paint) {
        val room = cells * grid.cellWidth
        val width = paint.measureText(text)
        if (width > room * 1.02f) {
            paint.textScaleX = room / width
            canvas.drawText(text, x, y + font.baseline, paint)
            paint.textScaleX = 1f
        } else {
            canvas.drawText(text, x + (room - width) / 2, y + font.baseline, paint)
        }
    }

    private fun line(canvas: Canvas, piece: Piece, y: Float, color: Color) {
        fill.color = color.toArgb()
        canvas.drawRect(grid.x(piece.col), y, grid.x(piece.end), y + font.thin, fill)
    }

    /** On whole pixels, where the [shapes] of the cells beside them begin. */
    private fun fillCells(canvas: Canvas, from: Int, to: Int, y: Float, color: Color) {
        fill.color = color.toArgb()
        canvas.drawRect(grid.x(from).roundToInt().toFloat(), y, grid.x(to).roundToInt().toFloat(), y + grid.cellHeight, fill)
    }

    private fun TermRun.background(): Color? = if (inverse) palette.foreground(fg) else palette.fill(bg)

    private fun TermRun.textColor(): Color {
        val color = if (inverse) palette.fill(bg) ?: palette.background else palette.foreground(fg)
        return if (dim) color.copy(alpha = 0.6f) else color
    }
}
