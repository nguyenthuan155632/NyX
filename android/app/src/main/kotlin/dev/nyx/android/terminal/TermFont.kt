package dev.nyx.android.terminal

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.res.ResourcesCompat
import dev.nyx.android.R
import dev.nyx.android.link.TermRun
import dev.nyx.android.settings.TerminalFont
import dev.nyx.android.settings.file
import kotlin.math.roundToInt

/**
 * The font of the cells at one size, and the [grid] that comes of it. What the font lacks is taken from the fonts of
 * the phone, then from JetBrains Mono, which has more signs than most. Icons come from a font of their own.
 */
class TermFont(context: Context, font: TerminalFont, size: Float, density: Density) {
    private val faces = listOfNotNull(
        ResourcesCompat.getFont(context, font.file),
        ResourcesCompat.getFont(context, TerminalFont.JetBrainsMono.file).takeIf { font.file != TerminalFont.JetBrainsMono.file },
        Typeface.MONOSPACE,
        Typeface.SERIF,
        ResourcesCompat.getFont(context, R.font.symbols_nerd_font_mono),
    )

    /** The face whose signs are fitted into their cells, whatever the size of the text. */
    private val icons = faces.lastIndex
    private val plain = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = faces.first()
        textSize = with(density) { size.sp.toPx() }
        // Without these two the letters would be moved to whole pixels, away from their cells.
        isSubpixelText = true
        isLinearText = true
        hinting = Paint.HINTING_OFF
        // No ligatures: every character stays in its own cell.
        fontFeatureSettings = "'calt' 0, 'liga' 0"
        fontVariationSettings = "'wght' 400"
    }
    private val bold = Paint(plain).apply { fontVariationSettings = "'wght' 700" }

    private val asked = Paint()
    private val fallback = Fallback(faces.size, signs = if (font.file == TerminalFont.JetBrainsMono.file) 0 else 1, icons) { face, text ->
        asked.typeface = faces[face]
        asked.hasGlyph(text)
    }

    /** What to draw for one character, with a font that has it. */
    fun drawn(text: String): Drawn = fallback.of(text)

    /** How wide a cell is for each pixel of the size of the text. */
    val advance: Float get() = grid.cellWidth / plain.textSize

    val grid = with(density) {
        Grid(
            cellWidth = plain.measureText("0".repeat(100)) / 100,
            cellHeight = TextSizes.lineHeight(size).sp.toPx().roundToInt().toFloat(),
            sidePadding = 14.dp.toPx(),
            topPadding = 12.dp.toPx(),
        )
    }

    /** The width of the lines the terminal draws itself. */
    val thin: Float = with(density) { 1.dp.toPx() }.roundToInt().coerceAtLeast(1).toFloat()

    /** From the top of a line to the base of its letters. */
    val baseline: Float = plain.fontMetrics.let { (grid.cellHeight - it.descent - it.ascent) / 2 }

    private val icon = IconPainter(faces[icons], grid, tallest = plain.textSize)

    fun isIcon(drawn: Drawn): Boolean = drawn.face == icons

    fun drawIcon(canvas: Canvas, text: String, cells: Int, x: Float, y: Float, color: Color) =
        icon.draw(canvas, text, cells, x, y, color.toArgb())

    /** [face] is that of [drawn]. */
    fun paint(run: TermRun, color: Color, face: Int = 0): Paint {
        val paint = if (run.bold) bold else plain
        if (paint.typeface != faces[face]) paint.typeface = faces[face]
        paint.color = color.toArgb()
        paint.textSkewX = if (run.italic) -0.2f else 0f
        return paint
    }
}

@Composable
fun rememberTermFont(font: TerminalFont, size: Float): TermFont {
    val context = LocalContext.current
    val density = LocalDensity.current
    return remember(context, font, size, density) { TermFont(context, font, size, density) }
}
