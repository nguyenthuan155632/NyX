package dev.nyx.android.link.fake

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withTranslation
import dev.nyx.android.link.PictureData
import java.io.ByteArrayOutputStream

internal const val PAPER = 0xFFFAFAF7.toInt()
internal const val INK = 0xFF31404F.toInt()
internal const val SOFT = 0xFFD9DEE2.toInt()

/** Draws the pictures of the sample. */
internal class Pen(private val canvas: Canvas) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    fun box(x: Float, y: Float, width: Float, height: Float, color: Int, radius: Float = 0f) {
        paint.style = Paint.Style.FILL
        paint.color = color
        canvas.drawRoundRect(x, y, x + width, y + height, radius, radius, paint)
    }

    fun ring(x: Float, y: Float, radius: Float, color: Int) {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = radius / 4
        paint.color = color
        canvas.drawCircle(x, y, radius, paint)
    }

    fun words(text: String, x: Float, y: Float, size: Float, color: Int = INK) {
        paint.style = Paint.Style.FILL
        paint.color = color
        paint.textSize = size
        canvas.drawText(text, x, y, paint)
    }

    /** Lines of text, too small to read. */
    fun lines(x: Float, y: Float, width: Float, count: Int, height: Float, color: Int = SOFT) = repeat(count) { line ->
        box(x, y + line * height * 2.2f, width * if (line == count - 1) 0.6f else 1f, height, color, height / 2)
    }

    /** What is drawn in [inside] is moved by [x] and [y], made smaller by [scale], and cut at its size. */
    fun within(x: Float, y: Float, width: Float, height: Float, scale: Float = 1f, inside: Pen.() -> Unit) {
        canvas.withTranslation(x, y) {
            scale(scale, scale)
            clipRect(0f, 0f, width, height)
            inside()
        }
    }
}

/** A picture of [width] by [height], made smaller so that no side is longer than [maxSide]. */
internal fun drawn(width: Int, height: Int, maxSide: Int, draw: Pen.() -> Unit): Bitmap {
    val scale = minOf(1f, maxSide.toFloat() / maxOf(width, height))
    val bitmap = createBitmap((width * scale).toInt().coerceAtLeast(1), (height * scale).toInt().coerceAtLeast(1))
    val canvas = Canvas(bitmap)
    canvas.scale(scale, scale)
    Pen(canvas).draw()
    return bitmap
}

internal fun Bitmap.encoded(): PictureData {
    val out = ByteArrayOutputStream()
    compress(Bitmap.CompressFormat.PNG, 100, out)
    return PictureData(out.toByteArray(), "image/png")
}
